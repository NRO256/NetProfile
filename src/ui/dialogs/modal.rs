//! 共通モーダルダイアログ基盤（クラス登録・`catch_unwind` プロシージャ・§8 終了順序・生成ヘルパー）。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

use super::super::ffi::{
    AdjustWindowRectExForDpi, BOOL, BS_GROUPBOX, CB_ADDSTRING, CB_GETCURSEL, CB_GETDROPPEDSTATE,
    CB_GETDROPPEDWIDTH, CB_SETCURSEL, CB_SETDROPPEDWIDTH, COLOR_BTNFACE, CS_HREDRAW, CS_VREDRAW,
    CreateWindowExW, DC_HASDEFID, DM_GETDEFID, DefWindowProcW, DeleteObject, DestroyWindow,
    DispatchMessageW, EM_SETSEL, EnableWindow, EnumChildWindows, GCS_COMPSTR, GWL_STYLE,
    GWLP_USERDATA, GetClassNameW, GetFocus, GetKeyState, GetMessageW, GetModuleHandleW,
    GetMonitorInfoW, GetParent, GetWindowLongPtrW, GetWindowRect, HFONT, HWND, IDC_ARROW, IDCANCEL,
    IDOK, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, InvalidateRect,
    IsDialogMessageW, IsWindow, IsWindowEnabled, LPARAM, LRESULT, LoadCursorW, MB_ICONWARNING,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MSG, MonitorFromWindow, MoveWindow, POINT,
    PostQuitMessage, RECT, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, ScreenToClient,
    SendMessageW, SetFocus, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, UINT, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_PROCESSKEY, VK_RETURN, VK_SHIFT,
    WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_ERASEBKGND, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN,
    WM_NOTIFY, WM_SETFONT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_SYSKEYDOWN, WNDCLASSEXW, WPARAM,
    WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_DLGMODALFRAME, WS_EX_TRANSPARENT, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE,
};
use super::super::helpers::{
    ask_confirm_default_no, get_window_dpi, scale_dpi, show_message_box, to_wide,
};
use super::super::theme::{
    apply_control_theme, apply_groupbox_theme, apply_window_dark_titlebar, create_ui_font,
    handle_theme_ctlcolor_ex, handle_theme_erase_bkgnd, is_relevant_setting_change, load_app_icons,
    refresh_theme_snapshot,
};

const MODAL_CLASS_NAME: &str = "NetProfileModalDialogClass";

static MODAL_CLASS_REG: OnceLock<()> = OnceLock::new();

fn ensure_modal_class_registered() {
    MODAL_CLASS_REG.get_or_init(|| {
        let cls = to_wide(MODAL_CLASS_NAME);
        let (big, small) = load_app_icons();
        // SAFETY: 共通モーダルクラスを 1 回のみ登録する。
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSEXW {
                cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfn_wnd_proc: Some(modal_wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: big,
                h_cursor: LoadCursorW(0, IDC_ARROW as *const u16),
                hbr_background: (COLOR_BTNFACE + 1) as isize,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: cls.as_ptr(),
                h_icon_sm: small,
            };
            RegisterClassExW(&raw const wc);
        }
    });
}

pub(super) enum ModalCommandResult {
    Unhandled,
    Handled,
    ShowValidationError {
        title: &'static str,
        message: String,
        focus_field: &'static str,
    },
    ConfirmThenCommit {
        title: &'static str,
        message: String,
    },
}

pub(super) trait ModalHandler {
    fn on_command(&mut self, dlg: HWND, ctrl_id: u16, notify_code: u16) -> ModalCommandResult;
    fn on_notify(&mut self, _dlg: HWND, _lparam: LPARAM) -> Option<LRESULT> {
        None
    }
    fn on_keydown(&mut self, _dlg: HWND, _wparam: WPARAM) -> bool {
        false
    }
    fn on_syskeydown(&mut self, _dlg: HWND, _wparam: WPARAM) -> bool {
        false
    }
    fn focus_field_by_name(&mut self, _dlg: HWND, _field: &'static str) {}
    fn on_confirm_accepted(&mut self) {}
    fn is_done(&self) -> bool;
    fn mark_cancel(&mut self);
}

pub(super) const fn default_button_def_id(id: i32) -> LRESULT {
    ((DC_HASDEFID << 16) | ((id as usize) & 0xFFFF)) as LRESULT
}

struct ModalBox<'a> {
    handler: &'a mut dyn ModalHandler,
    dpi: u32,
    owned_font: HFONT,
    in_command: bool,
}

/// `on_command` 実行中の同期再入（`SetWindowTextW` 等からの `EN_CHANGE`）を防ぎ、
/// スコープ離脱・パニック時にも確実にフラグを戻す RAII ガード。
struct CommandReentryGuard(*mut bool);

impl Drop for CommandReentryGuard {
    fn drop(&mut self) {
        // SAFETY: `ModalBox` はモーダルループ中スタック上で生存しており、
        // ガードは `handle_modal_message` の単一フレーム内で即座に破棄される。
        unsafe {
            *self.0 = false;
        }
    }
}

struct ChildRescaleCtx {
    parent: HWND,
    old_dpi: u32,
    new_dpi: u32,
    new_font: HFONT,
}

fn rescale_coord(v: i32, old_dpi: u32, new_dpi: u32) -> i32 {
    ((v as i64 * new_dpi as i64 + (old_dpi as i64 / 2)) / old_dpi.max(1) as i64) as i32
}

unsafe extern "system" fn rescale_child_enum_proc(child: HWND, lparam: LPARAM) -> BOOL {
    if lparam == 0 {
        return 0;
    }
    // SAFETY: EnumChildWindows から同期的に呼ばれ、ctx は呼び出し元のスタック上にある。
    unsafe {
        let ctx = &*(lparam as *const ChildRescaleCtx);
        // 孫ウィンドウ（ComboBox 内部等）を親座標系で誤移動しないよう直下の子のみ対象とする。
        if GetParent(child) != ctx.parent {
            return 1;
        }
        let mut rc = RECT::default();
        if GetWindowRect(child, &raw mut rc) != 0 {
            let mut tl = POINT {
                x: rc.left,
                y: rc.top,
            };
            let mut br = POINT {
                x: rc.right,
                y: rc.bottom,
            };
            ScreenToClient(ctx.parent, &raw mut tl);
            ScreenToClient(ctx.parent, &raw mut br);
            let nx = rescale_coord(tl.x, ctx.old_dpi, ctx.new_dpi);
            let ny = rescale_coord(tl.y, ctx.old_dpi, ctx.new_dpi);
            let nw = rescale_coord(br.x - tl.x, ctx.old_dpi, ctx.new_dpi).max(16);
            let nh = rescale_coord(br.y - tl.y, ctx.old_dpi, ctx.new_dpi).max(16);
            MoveWindow(child, nx, ny, nw, nh, 1);
            if get_window_class_name(child).eq_ignore_ascii_case("ComboBox") {
                let cur_drop = SendMessageW(child, CB_GETDROPPEDWIDTH, 0, 0) as i32;
                if cur_drop > 0 {
                    let next_drop = rescale_coord(cur_drop, ctx.old_dpi, ctx.new_dpi).max(nw);
                    SendMessageW(child, CB_SETDROPPEDWIDTH, next_drop as usize, 0);
                }
            }
        }
        if ctx.new_font != 0 {
            SendMessageW(child, WM_SETFONT, ctx.new_font as usize, 1);
        }
    }
    1
}

unsafe extern "system" fn reapply_child_theme_enum_proc(child: HWND, lparam: LPARAM) -> BOOL {
    let parent = lparam as HWND;
    if parent == 0 {
        return 0;
    }
    // SAFETY: 直下の子コントロールのみを対象に現在テーマを再適用する。
    unsafe {
        if GetParent(child) != parent {
            return 1;
        }
        let cls = get_window_class_name(child);
        if cls.eq_ignore_ascii_case("BUTTON")
            && ((GetWindowLongPtrW(child, GWL_STYLE) as u32) & 0x0F) == BS_GROUPBOX
        {
            apply_groupbox_theme(child);
        } else if cls.eq_ignore_ascii_case("SysTabControl32") {
            apply_control_theme(child);
            InvalidateRect(child, std::ptr::null(), 1);
        } else if !cls.eq_ignore_ascii_case("STATIC") {
            apply_control_theme(child);
        }
    }
    1
}

unsafe extern "system" fn modal_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = catch_unwind(AssertUnwindSafe(|| {
        handle_modal_message(hwnd, msg, wparam, lparam)
    }));
    match res {
        Ok(r) => r,
        Err(_) => {
            // SAFETY: ABI 境界を越える panic アンワインドを遮断し OS 既定処理へ委譲する。
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_modal_message(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: メッセージループ終了前に GWLP_USERDATA=0 に戻されるため生存期間が保証される。
    unsafe {
        match msg {
            DM_GETDEFID => {
                return default_button_def_id(IDOK);
            }
            WM_ERASEBKGND => {
                if let Some(r) = handle_theme_erase_bkgnd(hwnd, wparam) {
                    return r;
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                let is_edit_ctrl = msg == WM_CTLCOLORSTATIC
                    && get_window_class_name(lparam).eq_ignore_ascii_case("Edit");
                let is_disabled_edit = is_edit_ctrl && IsWindowEnabled(lparam) == 0;
                if let Some(r) = handle_theme_ctlcolor_ex(
                    msg,
                    wparam,
                    is_edit_ctrl && !is_disabled_edit,
                    is_disabled_edit,
                ) {
                    return r;
                }
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam & 0xFFFF) as u32;
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                if !ptr.is_null() && new_dpi > 0 {
                    let old_dpi = (*ptr).dpi.max(96);
                    (*ptr).dpi = new_dpi;
                    let new_font = create_ui_font(new_dpi);
                    let old_owned = (*ptr).owned_font;
                    if new_font != 0 {
                        (*ptr).owned_font = new_font;
                    }
                    if lparam != 0 {
                        let rc = &*(lparam as *const RECT);
                        SetWindowPos(
                            hwnd,
                            0,
                            rc.left,
                            rc.top,
                            rc.right - rc.left,
                            rc.bottom - rc.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    let ctx = ChildRescaleCtx {
                        parent: hwnd,
                        old_dpi,
                        new_dpi,
                        new_font,
                    };
                    EnumChildWindows(
                        hwnd,
                        Some(rescale_child_enum_proc),
                        (&raw const ctx) as isize,
                    );
                    if new_font != 0 && old_owned != 0 {
                        DeleteObject(old_owned);
                    }
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
                return 0;
            }
            WM_SYSCOLORCHANGE => {
                refresh_theme_snapshot();
                apply_window_dark_titlebar(hwnd);
                EnumChildWindows(hwnd, Some(reapply_child_theme_enum_proc), hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 1);
            }
            WM_SETTINGCHANGE => {
                if is_relevant_setting_change(lparam) {
                    refresh_theme_snapshot();
                    apply_window_dark_titlebar(hwnd);
                    EnumChildWindows(hwnd, Some(reapply_child_theme_enum_proc), hwnd);
                    InvalidateRect(hwnd, std::ptr::null(), 1);
                }
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                if !ptr.is_null() {
                    (*ptr).handler.mark_cancel();
                }
                return 0;
            }
            WM_NOTIFY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                if !ptr.is_null() && !(*ptr).in_command {
                    (*ptr).in_command = true;
                    let _reentry_guard = CommandReentryGuard(&raw mut (*ptr).in_command);
                    if let Some(res) = (*ptr).handler.on_notify(hwnd, lparam) {
                        return res;
                    }
                }
            }
            WM_COMMAND => {
                let ctrl_id = (wparam & 0xFFFF) as u16;
                let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
                let cmd_res = {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                    if ptr.is_null() || (*ptr).in_command {
                        ModalCommandResult::Unhandled
                    } else {
                        (*ptr).in_command = true;
                        let _reentry_guard = CommandReentryGuard(&raw mut (*ptr).in_command);
                        if ctrl_id == IDCANCEL as u16 {
                            (*ptr).handler.mark_cancel();
                            ModalCommandResult::Handled
                        } else {
                            (*ptr).handler.on_command(hwnd, ctrl_id, notify_code)
                        }
                    }
                };
                match cmd_res {
                    ModalCommandResult::Unhandled => {}
                    ModalCommandResult::Handled => return 0,
                    ModalCommandResult::ShowValidationError {
                        title,
                        message,
                        focus_field,
                    } => {
                        // handler への &mut 参照解放後に同期 MessageBoxW を呼び再入 UB を防ぐ
                        show_message_box(hwnd, title, &message, MB_ICONWARNING);
                        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                        if !ptr.is_null() {
                            (*ptr).handler.focus_field_by_name(hwnd, focus_field);
                        }
                        return 0;
                    }
                    ModalCommandResult::ConfirmThenCommit { title, message } => {
                        if ask_confirm_default_no(hwnd, title, &message) {
                            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                            if !ptr.is_null() {
                                (*ptr).handler.on_confirm_accepted();
                            }
                        }
                        return 0;
                    }
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// 親ウィンドウ中央（負座標モニター対応の `rc_work` クランプ）へモーダルウィンドウを生成する。
pub(super) fn create_modal_window(
    parent: HWND,
    title: &str,
    client_w_96: i32,
    client_h_96: i32,
    dpi: u32,
) -> HWND {
    ensure_modal_class_registered();
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let ex_style = WS_EX_DLGMODALFRAME;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: scale_dpi(client_w_96, dpi),
        bottom: scale_dpi(client_h_96, dpi),
    };
    // SAFETY: DPI 考慮の外枠サイズ計算とモニター作業領域内クランプ。
    unsafe {
        AdjustWindowRectExForDpi(&raw mut rc, style, 0, ex_style, dpi);
        let mut win_w = rc.right - rc.left;
        let mut win_h = rc.bottom - rc.top;

        let mut prc = RECT::default();
        GetWindowRect(parent, &raw mut prc);
        let mut x = prc.left + ((prc.right - prc.left) - win_w) / 2;
        let mut y = prc.top + ((prc.bottom - prc.top) - win_h) / 2;

        let hmon = MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if hmon != 0 && GetMonitorInfoW(hmon, &raw mut mi) != 0 {
            let work = mi.rc_work;
            let work_w = (work.right - work.left).max(320);
            let work_h = (work.bottom - work.top).max(240);
            win_w = win_w.min(work_w);
            win_h = win_h.min(work_h);
            x = x.clamp(work.left, (work.right - win_w).max(work.left));
            y = y.clamp(work.top, (work.bottom - win_h).max(work.top));
        }

        let cls = to_wide(MODAL_CLASS_NAME);
        let ttl = to_wide(title);
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            ttl.as_ptr(),
            style,
            x,
            y,
            win_w,
            win_h,
            parent,
            0,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd != 0 {
            apply_window_dark_titlebar(hwnd);
        }
        hwnd
    }
}

/// 共通モーダルループと §8 Z オーダー保護破棄シーケンス。
pub(super) fn run_modal_loop<H: ModalHandler>(
    parent: HWND,
    dlg: HWND,
    initial_focus: HWND,
    handler: &mut H,
) {
    let mut mbox = ModalBox {
        handler,
        dpi: get_window_dpi(dlg),
        owned_font: 0,
        in_command: false,
    };
    // SAFETY: モーダルループの間だけスタック上の mbox を GWLP_USERDATA へ設定し、破棄前に必ず 0 クリアする。
    unsafe {
        let prev_focus = GetFocus();
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&raw mut mbox) as isize);
        EnableWindow(parent, 0);
        ShowWindow(dlg, SW_SHOW);
        if initial_focus != 0 {
            SetFocus(initial_focus);
        }

        let mut msg = MSG::default();
        let mut quit_code: Option<i32> = None;
        let mut ime_composing = false;
        while !mbox.handler.is_done() {
            let ret = GetMessageW(&raw mut msg, 0, 0, 0);
            if ret == 0 {
                quit_code = Some(msg.wparam as i32);
                break;
            }
            if ret < 0 {
                break;
            }
            if msg.message == WM_IME_STARTCOMPOSITION {
                ime_composing = true;
            } else if msg.message == WM_IME_ENDCOMPOSITION {
                ime_composing = false;
            }
            if msg.message == WM_KEYDOWN {
                let focus = GetFocus();
                // IME 変換中の VK_PROCESSKEY および確定 Enter が IDOK 保存へ誤爆するのを防ぐ。
                if msg.wparam == VK_PROCESSKEY
                    || (msg.wparam == VK_RETURN && (ime_composing || is_ime_composing(focus)))
                {
                    TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                    continue;
                }
                let cls = get_window_class_name(focus);
                if cls.eq_ignore_ascii_case("ComboBox")
                    && (msg.wparam == VK_ESCAPE || msg.wparam == VK_RETURN)
                    && SendMessageW(focus, CB_GETDROPPEDSTATE, 0, 0) != 0
                {
                    TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                    continue;
                }
                if msg.wparam == 0x41
                    && GetKeyState(VK_CONTROL) < 0
                    && GetKeyState(VK_MENU) >= 0
                    && GetKeyState(VK_SHIFT) >= 0
                    && cls.eq_ignore_ascii_case("Edit")
                {
                    SendMessageW(focus, EM_SETSEL, 0, -1);
                    continue;
                }
                if !mbox.in_command {
                    mbox.in_command = true;
                    let _reentry_guard = CommandReentryGuard(&raw mut mbox.in_command);
                    if mbox.handler.on_keydown(dlg, msg.wparam) {
                        continue;
                    }
                }
            } else if msg.message == WM_SYSKEYDOWN && !mbox.in_command {
                mbox.in_command = true;
                let _reentry_guard = CommandReentryGuard(&raw mut mbox.in_command);
                if mbox.handler.on_syskeydown(dlg, msg.wparam) {
                    continue;
                }
            }
            if IsDialogMessageW(dlg, &raw mut msg) == 0 {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }

        // win32-rust-gui.md §8 必須終了順序
        EnableWindow(parent, 1);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        DestroyWindow(dlg);
        if mbox.owned_font != 0 {
            DeleteObject(mbox.owned_font);
        }
        SetForegroundWindow(parent);
        if prev_focus != 0 && IsWindow(prev_focus) != 0 {
            SetFocus(prev_focus);
        }
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }
    }
}

pub(super) struct ControlSpec<'a> {
    pub parent: HWND,
    pub font: HFONT,
    pub class: &'a str,
    pub text: &'a str,
    pub style: u32,
    pub ex_style: u32,
    pub id: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub(super) fn make_control(spec: &ControlSpec<'_>) -> HWND {
    let cls = to_wide(spec.class);
    let txt = to_wide(spec.text);
    let is_groupbox =
        spec.class.eq_ignore_ascii_case("BUTTON") && (spec.style & 0x0F) == BS_GROUPBOX;
    let ex_style = if is_groupbox {
        spec.ex_style | WS_EX_TRANSPARENT
    } else {
        spec.ex_style
    };
    // SAFETY: 親モーダル上に子コントロールを生成してフォント・テーマを設定する。
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | spec.style,
            spec.x,
            spec.y,
            spec.w,
            spec.h,
            spec.parent,
            spec.id as isize,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd != 0 {
            if spec.font != 0 {
                SendMessageW(hwnd, WM_SETFONT, spec.font as usize, 0);
            }
            if is_groupbox {
                apply_groupbox_theme(hwnd);
            } else if !spec.class.eq_ignore_ascii_case("STATIC") {
                apply_control_theme(hwnd);
            }
        }
        hwnd
    }
}

pub(super) fn add_combo_items(hwnd: HWND, items: &[&str], selected: usize) {
    // SAFETY: ComboBox へ文字列を追加し選択位置を設定する。
    unsafe {
        for item in items {
            let w = to_wide(item);
            SendMessageW(hwnd, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        SendMessageW(hwnd, CB_SETCURSEL, selected, 0);
    }
}

pub(super) fn get_combo_sel(hwnd: HWND) -> usize {
    // SAFETY: ComboBox の現在選択インデックス取得。
    let v = unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0) };
    if v < 0 { 0 } else { v as usize }
}

fn is_ime_composing(hwnd: HWND) -> bool {
    if hwnd == 0 {
        return false;
    }
    // SAFETY: IME コンテキストから変換中文字列長を確認し直ちに解放する。
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc == 0 {
            return false;
        }
        let len = ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0);
        ImmReleaseContext(hwnd, himc);
        len > 0
    }
}

fn get_window_class_name(hwnd: HWND) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut buf = [0u16; 64];
    // SAFETY: NUL 終端済みのクラス名を受け取る。
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_button_def_id() {
        let def_id = default_button_def_id(IDOK);
        assert_eq!(def_id, 0x534B_0001);
        assert_eq!((def_id as usize) >> 16, DC_HASDEFID);
        assert_eq!((def_id as usize) & 0xFFFF, IDOK as usize);
    }

    #[test]
    fn test_rescale_coord_rounds_accurately() {
        assert_eq!(rescale_coord(320, 96, 144), 480);
        assert_eq!(rescale_coord(480, 144, 96), 320);
        assert_eq!(rescale_coord(100, 96, 120), 125);
        assert_eq!(rescale_coord(100, 0, 96), 9600);
    }
}
