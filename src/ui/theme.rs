//! OS 標準メッセージフォント・ハイコントラスト判定・Windows 11 ダークモード動的追従・アイコン読込。

use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::ffi::{
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_NOTIFYITEMDRAW, COLOR_BTNFACE,
    COLOR_GRAYTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, COLORREF, CreateFontIndirectW,
    CreateSolidBrush, DWMWA_USE_IMMERSIVE_DARK_MODE, DefSubclassProc, DeleteObject,
    DwmSetWindowAttribute, FillRect, GetClientRect, GetModuleHandleW, GetSysColor,
    GetSysColorBrush, GetSystemMetrics, HBRUSH, HCF_HIGHCONTRASTON, HFONT, HICON, HIGHCONTRASTW,
    HKEY_CURRENT_USER, HWND, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON, LOGFONTW, LPARAM,
    LR_DEFAULTCOLOR, LRESULT, LVM_GETHEADER, LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR,
    LoadIconW, LoadImageW, NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR, NONCLIENTMETRICSW, RECT,
    RRF_RT_REG_DWORD, RegGetValueW, RemoveWindowSubclass, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON, SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS, SendMessageW, SetBkColor, SetBkMode,
    SetTextColor, SetWindowSubclass, SetWindowTheme, SystemParametersInfoW, TRANSPARENT, UINT,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_NCDESTROY,
    WM_NOTIFY, WM_SETICON, WPARAM,
};
use super::helpers::{scale_dpi, to_wide};

// WCAG 2.2 AA 準拠のダークモード配色（BGR 形式 COLORREF）
const CLR_DARK_BG: COLORREF = 0x0020_2020; // #202020
const CLR_DARK_INPUT_BG: COLORREF = 0x002B_2B2B; // #2B2B2B
const CLR_DARK_TEXT: COLORREF = 0x00F3_F3F3; // #F3F3F3 (コントラスト比 > 13:1)
const CLR_DARK_MUTED: COLORREF = 0x00B8_B8B8; // #B8B8B8 (コントラスト比 > 7.5:1)

/// `WM_ERASEBKGND` / `WM_CTLCOLOR*` / サブクラス描画から借用競合なしで参照する不変スナップショット。
#[derive(Clone, Copy, Default)]
pub struct PaintThemeSnapshot {
    pub dark: bool,
    pub high_contrast: bool,
    pub bg_color: COLORREF,
    pub input_bg_color: COLORREF,
    pub text_color: COLORREF,
    pub muted_text_color: COLORREF,
    pub bg_brush: HBRUSH,
    pub input_bg_brush: HBRUSH,
}

thread_local! {
    static THEME_SNAPSHOT: Cell<PaintThemeSnapshot> = Cell::new(PaintThemeSnapshot::default());
}

/// 現在の描画テーマスナップショットを取得する。
pub fn current_theme_snapshot() -> PaintThemeSnapshot {
    THEME_SNAPSHOT.get()
}

/// OS 標準メッセージフォント（取得失敗時は `BIZ UDPゴシック`）を指定 DPI で生成する。
pub fn create_ui_font(dpi: u32) -> HFONT {
    let mut ncm = NONCLIENTMETRICSW::default();
    // SAFETY: cb_size 初期化済み構造体を渡す。
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cb_size,
            (&raw mut ncm).cast::<c_void>(),
            0,
        )
    };
    let mut lf = if ok != 0 && ncm.lf_message_font.lf_face_name[0] != 0 {
        ncm.lf_message_font
    } else {
        let mut fallback = LOGFONTW::default();
        let name: Vec<u16> = "BIZ UDPゴシック".encode_utf16().collect();
        for (dst, src) in fallback.lf_face_name.iter_mut().zip(name.iter()) {
            *dst = *src;
        }
        fallback
    };
    lf.lf_height = -scale_dpi(14, dpi);
    lf.lf_quality = 5; // CLEARTYPE_QUALITY
    // SAFETY: 有効な LOGFONTW 構造体からフォントを生成。
    unsafe { CreateFontIndirectW(&raw const lf) }
}

/// Windows のハイコントラストモードが有効か判定する。
pub fn is_high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cb_size: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: std::ptr::null_mut(),
    };
    // SAFETY: 有効な HIGHCONTRASTW 構造体を渡す。
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cb_size,
            (&raw mut hc).cast::<c_void>(),
            0,
        )
    };
    ok != 0 && (hc.dw_flags & HCF_HIGHCONTRASTON) != 0
}

/// Windows のアプリダークモード設定（`AppsUseLightTheme == 0`）を判定する（ハイコントラスト時は常に `false`）。
pub fn is_dark_mode_enabled() -> bool {
    if is_high_contrast() {
        return false;
    }
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = to_wide("AppsUseLightTheme");
    let mut data: u32 = 1;
    let mut cb_data: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: レジストリの読み取り専用参照のみ。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast::<c_void>(),
            &raw mut cb_data,
        )
    };
    status == 0 && data == 0
}

/// 現在の OS 設定に合わせて `PaintThemeSnapshot` と GDI ブラシを更新する。
pub fn refresh_theme_snapshot() -> PaintThemeSnapshot {
    let old = THEME_SNAPSHOT.get();
    let hc = is_high_contrast();
    let dark = !hc && is_dark_mode_enabled();
    let snap = if dark {
        // SAFETY: ダークモード用の単色ブラシを生成する。
        unsafe {
            PaintThemeSnapshot {
                dark: true,
                high_contrast: false,
                bg_color: CLR_DARK_BG,
                input_bg_color: CLR_DARK_INPUT_BG,
                text_color: CLR_DARK_TEXT,
                muted_text_color: CLR_DARK_MUTED,
                bg_brush: CreateSolidBrush(CLR_DARK_BG),
                input_bg_brush: CreateSolidBrush(CLR_DARK_INPUT_BG),
            }
        }
    } else {
        // SAFETY: ライト／ハイコントラスト時はシステム色を参照する（ブラシは所有しない）。
        unsafe {
            PaintThemeSnapshot {
                dark: false,
                high_contrast: hc,
                bg_color: GetSysColor(COLOR_BTNFACE),
                input_bg_color: GetSysColor(COLOR_WINDOW),
                text_color: GetSysColor(COLOR_WINDOWTEXT),
                muted_text_color: GetSysColor(COLOR_GRAYTEXT),
                bg_brush: 0,
                input_bg_brush: 0,
            }
        }
    };
    THEME_SNAPSHOT.set(snap);
    // SAFETY: 新スナップショットへ切替後に旧カスタムブラシのみ破棄する。
    unsafe {
        if old.bg_brush != 0 {
            DeleteObject(old.bg_brush);
        }
        if old.input_bg_brush != 0 {
            DeleteObject(old.input_bg_brush);
        }
    }
    snap
}

/// アプリ終了時にキャッシュを初期化してからカスタム GDI ブラシを破棄する。
pub fn cleanup_theme_brushes() {
    let old = THEME_SNAPSHOT.replace(PaintThemeSnapshot::default());
    // SAFETY: 破棄前にキャッシュをゼロ化済み。
    unsafe {
        if old.bg_brush != 0 {
            DeleteObject(old.bg_brush);
        }
        if old.input_bg_brush != 0 {
            DeleteObject(old.input_bg_brush);
        }
    }
}

/// ウィンドウタイトルバーのダークモード属性を反映する。
pub fn apply_window_dark_titlebar(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let snap = current_theme_snapshot();
    let val: i32 = if snap.dark { 1 } else { 0 };
    // SAFETY: Windows 10/11 の DWMWA_USE_IMMERSIVE_DARK_MODE を設定する。
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const val).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// 通常コントロール（ボタン・コンボ・EDIT 等）へ現在のテーマを適用する。
pub fn apply_control_theme(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let snap = current_theme_snapshot();
    if snap.high_contrast {
        let empty = to_wide("");
        // SAFETY: ハイコントラスト時はテーマを明示解除して OS 配色へ完全委譲する。
        unsafe {
            let _ = SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
        }
        return;
    }
    let theme = to_wide(if snap.dark {
        "DarkMode_Explorer"
    } else {
        "Explorer"
    });
    // SAFETY: 有効な HWND へテーマを適用する。
    unsafe {
        let _ = SetWindowTheme(hwnd, theme.as_ptr(), std::ptr::null());
    }
}

/// グループボックス・チェックボックス向けテーマ適用（ダーク時は強制黒文字解除のため 2 引数空文字を指定）。
pub fn apply_groupbox_theme(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let snap = current_theme_snapshot();
    if snap.high_contrast || snap.dark {
        let empty = to_wide("");
        // SAFETY: win32-rust-gui.md §19 準拠。2 引数とも "" で Visual Style 黒文字を解除。
        unsafe {
            let _ = SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
        }
    } else {
        // SAFETY: ライト時は既定の Visual Style へ戻す。
        unsafe {
            let _ = SetWindowTheme(hwnd, std::ptr::null(), std::ptr::null());
        }
    }
}

/// ListView およびヘッダー（`SysHeader32`）へ現在のテーマと配色を適用する。
pub fn apply_explorer_theme(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let snap = current_theme_snapshot();
    // SAFETY: ListView 本体・ヘッダー・配色を現在テーマへ整合させる。
    unsafe {
        let header = SendMessageW(hwnd, LVM_GETHEADER, 0, 0);
        if snap.high_contrast {
            let empty = to_wide("");
            let _ = SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
            if header != 0 {
                let _ = SetWindowTheme(header, empty.as_ptr(), empty.as_ptr());
            }
            let bg = GetSysColor(COLOR_WINDOW) as isize;
            let fg = GetSysColor(COLOR_WINDOWTEXT) as isize;
            SendMessageW(hwnd, LVM_SETBKCOLOR, 0, bg);
            SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, bg);
            SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, fg);
            return;
        }
        if snap.dark {
            let lv_theme = to_wide("DarkMode_Explorer");
            let _ = SetWindowTheme(hwnd, lv_theme.as_ptr(), std::ptr::null());
            if header != 0 {
                let hdr_theme = to_wide("DarkMode_ItemsView");
                let _ = SetWindowTheme(header, hdr_theme.as_ptr(), std::ptr::null());
            }
            SendMessageW(hwnd, LVM_SETBKCOLOR, 0, snap.input_bg_color as isize);
            SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, snap.input_bg_color as isize);
            SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, snap.text_color as isize);
        } else {
            let lv_theme = to_wide("Explorer");
            let _ = SetWindowTheme(hwnd, lv_theme.as_ptr(), std::ptr::null());
            if header != 0 {
                let hdr_theme = to_wide("ItemsView");
                let _ = SetWindowTheme(header, hdr_theme.as_ptr(), std::ptr::null());
            }
            let bg = GetSysColor(COLOR_WINDOW) as isize;
            let fg = GetSysColor(COLOR_WINDOWTEXT) as isize;
            SendMessageW(hwnd, LVM_SETBKCOLOR, 0, bg);
            SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, bg);
            SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, fg);
        }
    }
}

const LISTVIEW_HEADER_DARK_SUBCLASS_ID: usize = 0x4E50_0002;

unsafe extern "system" fn listview_header_dark_subclass_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
    u_id_subclass: usize,
    _dw_ref_data: usize,
) -> LRESULT {
    let res = catch_unwind(AssertUnwindSafe(|| unsafe {
        match msg {
            WM_NCDESTROY => {
                RemoveWindowSubclass(
                    hwnd,
                    Some(listview_header_dark_subclass_proc),
                    u_id_subclass,
                );
            }
            WM_NOTIFY if lparam != 0 => {
                let snap = current_theme_snapshot();
                if snap.dark && !snap.high_contrast {
                    let hdr = &*(lparam as *const NMHDR);
                    if hdr.code == NM_CUSTOMDRAW {
                        let lv_header = SendMessageW(hwnd, LVM_GETHEADER, 0, 0);
                        if lv_header != 0 && hdr.hwnd_from == lv_header {
                            let cd = &*(lparam as *const NMCUSTOMDRAW);
                            if cd.dw_draw_stage == CDDS_PREPAINT {
                                return CDRF_NOTIFYITEMDRAW;
                            }
                            if cd.dw_draw_stage == CDDS_ITEMPREPAINT {
                                SetTextColor(cd.hdc, snap.text_color);
                                return CDRF_DODEFAULT;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }));
    match res {
        Ok(r) => r,
        Err(_) => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

/// ダークモード時の ListView ヘッダー（`SysHeader32`）文字色を白系へ補正するサブクラスを登録する。
pub fn install_listview_header_dark_subclass(hwnd_list: HWND) {
    if hwnd_list == 0 {
        return;
    }
    // SAFETY: WM_NCDESTROY で自動解除される。
    unsafe {
        SetWindowSubclass(
            hwnd_list,
            Some(listview_header_dark_subclass_proc),
            LISTVIEW_HEADER_DARK_SUBCLASS_ID,
            0,
        );
    }
}

/// ダークモード時の `WM_ERASEBKGND` を処理する（ライト・ハイコントラスト時は `None`）。
pub fn handle_theme_erase_bkgnd(hwnd: HWND, wparam: WPARAM) -> Option<LRESULT> {
    let snap = current_theme_snapshot();
    if !snap.dark || snap.high_contrast || snap.bg_brush == 0 {
        return None;
    }
    let hdc = wparam as isize;
    let mut rc = RECT::default();
    // SAFETY: クライアント領域をダーク背景ブラシで塗り潰す（WS_CLIPCHILDREN 併用前提）。
    unsafe {
        if GetClientRect(hwnd, &raw mut rc) != 0 {
            FillRect(hdc, &raw const rc, snap.bg_brush);
            return Some(1);
        }
    }
    None
}

/// `WM_CTLCOLOR*` の配色を現在テーマに合わせて返す。
pub fn handle_theme_ctlcolor(msg: UINT, wparam: WPARAM, is_readonly_edit: bool) -> Option<LRESULT> {
    let snap = current_theme_snapshot();
    let hdc = wparam as isize;
    // SAFETY: 有効な HDC へテキスト色・背景色を設定しブラシを返す。
    unsafe {
        if snap.dark && !snap.high_contrast {
            match msg {
                WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                    SetTextColor(hdc, snap.text_color);
                    SetBkColor(hdc, snap.input_bg_color);
                    return Some(snap.input_bg_brush);
                }
                WM_CTLCOLORSTATIC if is_readonly_edit => {
                    SetTextColor(hdc, snap.text_color);
                    SetBkColor(hdc, snap.input_bg_color);
                    return Some(snap.input_bg_brush);
                }
                WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                    SetTextColor(hdc, snap.text_color);
                    SetBkColor(hdc, snap.bg_color);
                    SetBkMode(hdc, TRANSPARENT);
                    return Some(snap.bg_brush);
                }
                _ => return None,
            }
        }
        if msg == WM_CTLCOLORSTATIC && !is_readonly_edit {
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
            return Some(GetSysColorBrush(COLOR_BTNFACE));
        }
    }
    None
}

/// 埋め込みリソース（ID=1）から大小アプリアイコンを読み込む。
pub fn load_app_icons() -> (HICON, HICON) {
    // SAFETY: build.rs が netprofile.exe へ埋め込んだ RT_GROUP_ICON ID=1 を読み込む。
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let id = std::ptr::without_provenance::<u16>(1);
        let big = LoadImageW(
            hinst,
            id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        );
        let small = LoadImageW(
            hinst,
            id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );
        let fallback = LoadIconW(0, IDI_APPLICATION as *const u16);
        (
            if big != 0 { big } else { fallback },
            if small != 0 { small } else { fallback },
        )
    }
}

/// ウィンドウへ大小アプリアイコンを設定する。
pub fn apply_window_icons(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let (big, small) = load_app_icons();
    // SAFETY: ウィンドウの大小アイコンを設定する。
    unsafe {
        if big != 0 {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, big);
        }
        if small != 0 {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small);
        }
    }
}
