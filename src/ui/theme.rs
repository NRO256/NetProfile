//! OS 標準メッセージフォント・ハイコントラスト判定・Windows 11 ダークモード動的追従・アイコン読込。

use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::ffi::{
    BeginPaint, CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_NOTIFYITEMDRAW,
    COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, COLORREF, CreateFontIndirectW,
    CreatePen, CreateSolidBrush, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DWMWA_USE_IMMERSIVE_DARK_MODE, DefSubclassProc, DeleteObject, DrawFocusRect,
    DrawTextW, DwmSetWindowAttribute, EndPaint, FillRect, GetClientRect, GetFocus,
    GetModuleHandleW, GetSysColor, GetSysColorBrush, GetSystemMetrics, HBRUSH, HCF_HIGHCONTRASTON,
    HFONT, HICON, HIGHCONTRASTW, HKEY_CURRENT_USER, HWND, IDI_APPLICATION, IMAGE_ICON, LOGFONTW,
    LPARAM, LR_DEFAULTCOLOR, LR_SHARED, LRESULT, LVM_GETHEADER, LVM_SETBKCOLOR,
    LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR, LVS_EX_GRIDLINES, LineTo,
    LoadIconW, LoadImageW, MoveToEx, NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR, NONCLIENTMETRICSW,
    PAINTSTRUCT, PS_SOLID, RECT, RRF_RT_REG_DWORD, RegGetValueW, RemoveWindowSubclass, SB_GETPARTS,
    SB_GETTEXTLENGTHW, SB_GETTEXTW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS, SelectObject, SendMessageW, SetBkColor,
    SetBkMode, SetTextColor, SetWindowSubclass, SetWindowTheme, SystemParametersInfoW, TCIF_TEXT,
    TCITEMW, TCM_GETCURSEL, TCM_GETITEMCOUNT, TCM_GETITEMRECT, TCM_GETITEMW, TRANSPARENT, UINT,
    WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_ERASEBKGND,
    WM_GETFONT, WM_NCDESTROY, WM_NOTIFY, WM_PAINT, WPARAM,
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
            SendMessageW(
                hwnd,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                LVS_EX_GRIDLINES,
                LVS_EX_GRIDLINES as isize,
            );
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
            SendMessageW(hwnd, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_GRIDLINES, 0);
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
            SendMessageW(
                hwnd,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                LVS_EX_GRIDLINES,
                LVS_EX_GRIDLINES as isize,
            );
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

const TAB_DARK_SUBCLASS_ID: usize = 0x4E50_0003;
const CLR_DARK_BORDER: COLORREF = 0x004A_4A4A; // #4A4A4A
const CLR_DARK_TAB_INACTIVE: COLORREF = 0x0026_2626; // #262626

unsafe extern "system" fn tab_dark_subclass_proc(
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
                RemoveWindowSubclass(hwnd, Some(tab_dark_subclass_proc), u_id_subclass);
            }
            WM_ERASEBKGND => {
                let snap = current_theme_snapshot();
                if snap.dark && !snap.high_contrast && snap.bg_brush != 0 {
                    let mut rc = RECT::default();
                    if GetClientRect(hwnd, &raw mut rc) != 0 {
                        FillRect(wparam as isize, &raw const rc, snap.bg_brush);
                        return 1;
                    }
                }
            }
            WM_PAINT => {
                let snap = current_theme_snapshot();
                if snap.dark && !snap.high_contrast && snap.bg_brush != 0 {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &raw mut ps);
                    if hdc != 0 {
                        let mut client = RECT::default();
                        GetClientRect(hwnd, &raw mut client);
                        FillRect(hdc, &raw const client, snap.bg_brush);

                        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
                        let old_font = if font != 0 {
                            SelectObject(hdc, font)
                        } else {
                            0
                        };
                        let border_pen = CreatePen(PS_SOLID, 1, CLR_DARK_BORDER);
                        let old_pen = if border_pen != 0 {
                            SelectObject(hdc, border_pen)
                        } else {
                            0
                        };
                        let inactive_brush = CreateSolidBrush(CLR_DARK_TAB_INACTIVE);
                        let active_brush = snap.input_bg_brush;

                        let count = SendMessageW(hwnd, TCM_GETITEMCOUNT, 0, 0) as i32;
                        let cur = SendMessageW(hwnd, TCM_GETCURSEL, 0, 0) as i32;
                        let focused = GetFocus() == hwnd;

                        // 下端セパレータライン
                        MoveToEx(hdc, client.left, client.bottom - 1, std::ptr::null_mut());
                        LineTo(hdc, client.right, client.bottom - 1);

                        SetBkMode(hdc, TRANSPARENT);
                        for i in 0..count {
                            let mut item_rc = RECT::default();
                            if SendMessageW(
                                hwnd,
                                TCM_GETITEMRECT,
                                i as usize,
                                (&raw mut item_rc) as isize,
                            ) == 0
                            {
                                continue;
                            }
                            let is_sel = i == cur;
                            let fill_rc = RECT {
                                left: item_rc.left,
                                top: item_rc.top + if is_sel { 0 } else { 2 },
                                right: item_rc.right,
                                bottom: client.bottom - if is_sel { 0 } else { 1 },
                            };
                            let brush = if is_sel && active_brush != 0 {
                                active_brush
                            } else if inactive_brush != 0 {
                                inactive_brush
                            } else {
                                snap.bg_brush
                            };
                            FillRect(hdc, &raw const fill_rc, brush);

                            // 上・左・右の境界線（選択タブは下端を開けて一体表示）
                            MoveToEx(hdc, fill_rc.left, fill_rc.bottom - 1, std::ptr::null_mut());
                            LineTo(hdc, fill_rc.left, fill_rc.top);
                            LineTo(hdc, fill_rc.right - 1, fill_rc.top);
                            LineTo(hdc, fill_rc.right - 1, fill_rc.bottom - 1);
                            if !is_sel {
                                LineTo(hdc, fill_rc.left, fill_rc.bottom - 1);
                            }

                            let mut buf = [0u16; 64];
                            let mut tci = TCITEMW {
                                mask: TCIF_TEXT,
                                psz_text: buf.as_mut_ptr(),
                                cch_text_max: buf.len() as i32,
                                ..Default::default()
                            };
                            if SendMessageW(hwnd, TCM_GETITEMW, i as usize, (&raw mut tci) as isize)
                                != 0
                            {
                                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                                SetTextColor(
                                    hdc,
                                    if is_sel {
                                        snap.text_color
                                    } else {
                                        snap.muted_text_color
                                    },
                                );
                                let mut text_rc = fill_rc;
                                DrawTextW(
                                    hdc,
                                    buf.as_ptr(),
                                    len as i32,
                                    &raw mut text_rc,
                                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                                );
                            }
                            if is_sel && focused {
                                let focus_rc = RECT {
                                    left: fill_rc.left + 3,
                                    top: fill_rc.top + 3,
                                    right: fill_rc.right - 3,
                                    bottom: fill_rc.bottom - 3,
                                };
                                DrawFocusRect(hdc, &raw const focus_rc);
                            }
                        }

                        if inactive_brush != 0 {
                            DeleteObject(inactive_brush);
                        }
                        if old_pen != 0 {
                            SelectObject(hdc, old_pen);
                        }
                        if border_pen != 0 {
                            DeleteObject(border_pen);
                        }
                        if old_font != 0 {
                            SelectObject(hdc, old_font);
                        }
                        EndPaint(hwnd, &raw const ps);
                    }
                    return 0;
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

/// ダークモード時の `SysTabControl32` 配色を補正するサブクラスを登録する（ハイコントラスト・ライト時は OS 既定描画へ委譲）。
pub fn install_tab_dark_subclass(hwnd_tab: HWND) {
    if hwnd_tab == 0 {
        return;
    }
    // SAFETY: WM_NCDESTROY で自動解除される。
    unsafe {
        SetWindowSubclass(
            hwnd_tab,
            Some(tab_dark_subclass_proc),
            TAB_DARK_SUBCLASS_ID,
            0,
        );
    }
}

const STATUSBAR_DARK_SUBCLASS_ID: usize = 0x4E50_0004;

unsafe extern "system" fn status_dark_subclass_proc(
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
                RemoveWindowSubclass(hwnd, Some(status_dark_subclass_proc), u_id_subclass);
            }
            WM_ERASEBKGND => {
                let snap = current_theme_snapshot();
                if snap.dark && !snap.high_contrast && snap.bg_brush != 0 {
                    let mut rc = RECT::default();
                    if GetClientRect(hwnd, &raw mut rc) != 0 {
                        FillRect(wparam as isize, &raw const rc, snap.bg_brush);
                        return 1;
                    }
                }
            }
            WM_PAINT => {
                let snap = current_theme_snapshot();
                if snap.dark && !snap.high_contrast && snap.bg_brush != 0 {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &raw mut ps);
                    if hdc != 0 {
                        let mut client = RECT::default();
                        GetClientRect(hwnd, &raw mut client);
                        FillRect(hdc, &raw const client, snap.bg_brush);

                        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
                        let old_font = if font != 0 {
                            SelectObject(hdc, font)
                        } else {
                            0
                        };
                        let border_pen = CreatePen(PS_SOLID, 1, CLR_DARK_BORDER);
                        let old_pen = if border_pen != 0 {
                            SelectObject(hdc, border_pen)
                        } else {
                            0
                        };

                        // 上端境界線
                        MoveToEx(hdc, client.left, client.top, std::ptr::null_mut());
                        LineTo(hdc, client.right, client.top);

                        let mut parts = [-1i32; 4];
                        let part_count = (SendMessageW(
                            hwnd,
                            SB_GETPARTS,
                            parts.len(),
                            parts.as_mut_ptr() as isize,
                        ) as usize)
                            .clamp(1, parts.len());

                        SetBkMode(hdc, TRANSPARENT);
                        SetTextColor(hdc, snap.text_color);

                        let mut left = client.left;
                        for (idx, &raw_right) in parts.iter().take(part_count).enumerate() {
                            let right = if raw_right < 0 || raw_right > client.right {
                                client.right
                            } else {
                                raw_right
                            };
                            if idx > 0 {
                                MoveToEx(hdc, left, client.top + 3, std::ptr::null_mut());
                                LineTo(hdc, left, (client.bottom - 3).max(client.top + 3));
                            }
                            let raw_len =
                                SendMessageW(hwnd, SB_GETTEXTLENGTHW, idx, 0) as usize & 0xFFFF;
                            if raw_len > 0 {
                                let mut buf = vec![0u16; raw_len + 1];
                                let written =
                                    SendMessageW(hwnd, SB_GETTEXTW, idx, buf.as_mut_ptr() as isize)
                                        as usize
                                        & 0xFFFF;
                                let len = written.min(raw_len);
                                if len > 0 {
                                    let mut text_rc = RECT {
                                        left: left + 6,
                                        top: client.top + 1,
                                        right: (right - 6).max(left + 6),
                                        bottom: client.bottom,
                                    };
                                    DrawTextW(
                                        hdc,
                                        buf.as_ptr(),
                                        len as i32,
                                        &raw mut text_rc,
                                        DT_LEFT
                                            | DT_VCENTER
                                            | DT_SINGLELINE
                                            | DT_NOPREFIX
                                            | DT_END_ELLIPSIS,
                                    );
                                }
                            }
                            left = right;
                        }

                        if old_pen != 0 {
                            SelectObject(hdc, old_pen);
                        }
                        if border_pen != 0 {
                            DeleteObject(border_pen);
                        }
                        if old_font != 0 {
                            SelectObject(hdc, old_font);
                        }
                        EndPaint(hwnd, &raw const ps);
                    }
                    return 0;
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

/// ダークモード時の `msctls_statusbar32` 配色を補正するサブクラスを登録する（ライト・ハイコントラスト時は OS 既定委譲）。
pub fn install_statusbar_dark_subclass(hwnd_status: HWND) {
    if hwnd_status == 0 {
        return;
    }
    // SAFETY: WM_NCDESTROY で自動解除される。
    unsafe {
        SetWindowSubclass(
            hwnd_status,
            Some(status_dark_subclass_proc),
            STATUSBAR_DARK_SUBCLASS_ID,
            0,
        );
    }
}

/// `WM_SETTINGCHANGE` の通知対象がテーマ・フォント・ハイコントラストに関連するか判定する。
fn is_relevant_setting_change_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("ImmersiveColorSet")
        || name.eq_ignore_ascii_case("WindowsThemeElement")
        || name.eq_ignore_ascii_case("HighContrast")
        || name.eq_ignore_ascii_case("WindowMetrics")
        || name.eq_ignore_ascii_case("Policy")
}

/// `WM_SETTINGCHANGE` の `lparam` がテーマ・表示設定変更に該当するか判定する。
pub fn is_relevant_setting_change(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return true;
    }
    // SAFETY: WM_SETTINGCHANGE の非 NULL lparam は NUL 終端 UTF-16 設定名ポインタ。
    let ptr = lparam as *const u16;
    let mut len = 0usize;
    while len < 128 {
        // SAFETY: 上限 128 文字以内で NUL 終端を探索する。
        let ch = unsafe { *ptr.add(len) };
        if ch == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: NUL 終端直前までの有効スライス。
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    let name = String::from_utf16_lossy(slice);
    is_relevant_setting_change_name(&name)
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
    handle_theme_ctlcolor_ex(msg, wparam, is_readonly_edit, false)
}

/// `WM_CTLCOLOR*` の配色を現在テーマに合わせて返す（読み取り専用 EDIT と無効化 EDIT を分離）。
pub fn handle_theme_ctlcolor_ex(
    msg: UINT,
    wparam: WPARAM,
    is_readonly_edit: bool,
    is_disabled_edit: bool,
) -> Option<LRESULT> {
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
                WM_CTLCOLORSTATIC if is_disabled_edit => {
                    SetTextColor(hdc, snap.muted_text_color);
                    SetBkColor(hdc, snap.bg_color);
                    return Some(snap.bg_brush);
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
        if msg == WM_CTLCOLORSTATIC && !is_readonly_edit && !is_disabled_edit {
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
            return Some(GetSysColorBrush(COLOR_BTNFACE));
        }
    }
    None
}

/// 埋め込みリソース（ID=1）から大小アプリアイコンを共有ハンドル（`LR_SHARED`）で読み込む。
pub fn load_app_icons() -> (HICON, HICON) {
    // SAFETY: build.rs が netprofile.exe へ埋め込んだ RT_GROUP_ICON ID=1 を LR_SHARED で読み込む。
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let id = std::ptr::without_provenance::<u16>(1);
        let big = LoadImageW(
            hinst,
            id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR | LR_SHARED,
        );
        let small = LoadImageW(
            hinst,
            id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR | LR_SHARED,
        );
        let fallback = LoadIconW(0, IDI_APPLICATION as *const u16);
        (
            if big != 0 { big } else { fallback },
            if small != 0 { small } else { fallback },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_relevant_setting_change_name_filters_unrelated_broadcasts() {
        assert!(is_relevant_setting_change_name("ImmersiveColorSet"));
        assert!(is_relevant_setting_change_name("immersivecolorset"));
        assert!(is_relevant_setting_change_name("WindowsThemeElement"));
        assert!(is_relevant_setting_change_name("HighContrast"));
        assert!(is_relevant_setting_change_name("WindowMetrics"));
        assert!(is_relevant_setting_change_name("Policy"));
        assert!(!is_relevant_setting_change_name("Environment"));
        assert!(!is_relevant_setting_change_name("intl"));
        assert!(!is_relevant_setting_change_name(""));
    }
}
