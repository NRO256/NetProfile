//! 共通モーダルダイアログ基盤（クラス登録・`catch_unwind` プロシージャ・§8 終了順序・生成ヘルパー）。

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

use super::super::ffi::{
    AdjustWindowRectExForDpi, CB_ADDSTRING, CB_GETCURSEL, CB_GETDROPPEDSTATE, CB_SETCURSEL,
    COLOR_BTNFACE, COLOR_WINDOWTEXT, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DC_HASDEFID,
    DM_GETDEFID, DefWindowProcW, DestroyWindow, DispatchMessageW, EM_SETSEL, EnableWindow,
    GWLP_USERDATA, GetClassNameW, GetFocus, GetKeyState, GetMessageW, GetModuleHandleW,
    GetMonitorInfoW, GetWindowLongPtrW, GetWindowRect, HFONT, HWND, IDC_ARROW, IDCANCEL, IDOK,
    IsDialogMessageW, IsWindow, LPARAM, LRESULT, LoadCursorW, MB_ICONWARNING,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MSG, MonitorFromWindow, PostQuitMessage, RECT,
    RegisterClassExW, SW_SHOW, SendMessageW, SetBkMode, SetFocus, SetForegroundWindow,
    SetTextColor, SetWindowLongPtrW, ShowWindow, TRANSPARENT, TranslateMessage, UINT, VK_CONTROL,
    VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_KEYDOWN,
    WM_SETFONT, WNDCLASSEXW, WPARAM, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE,
};
use super::super::helpers::{ask_confirm_default_no, scale_dpi, show_message_box, to_wide};

const MODAL_CLASS_NAME: &str = "NetProfileModalDialogClass";

static MODAL_CLASS_REG: OnceLock<()> = OnceLock::new();

fn ensure_modal_class_registered() {
    MODAL_CLASS_REG.get_or_init(|| {
        let cls = to_wide(MODAL_CLASS_NAME);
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
                h_icon: 0,
                h_cursor: LoadCursorW(0, IDC_ARROW as *const u16),
                hbr_background: (COLOR_BTNFACE + 1) as isize,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: cls.as_ptr(),
                h_icon_sm: 0,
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
    fn focus_field_by_name(&mut self, _field: &'static str) {}
    fn on_confirm_accepted(&mut self) {}
    fn is_done(&self) -> bool;
    fn mark_cancel(&mut self);
}

pub(super) const fn default_button_def_id(id: i32) -> LRESULT {
    ((DC_HASDEFID << 16) | ((id as usize) & 0xFFFF)) as LRESULT
}

struct ModalBox<'a> {
    handler: &'a mut dyn ModalHandler,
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
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as isize;
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, super::super::ffi::GetSysColor(COLOR_WINDOWTEXT));
                return super::super::ffi::GetSysColorBrush(COLOR_BTNFACE);
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                if !ptr.is_null() {
                    (*ptr).handler.mark_cancel();
                }
                return 0;
            }
            WM_COMMAND => {
                let ctrl_id = (wparam & 0xFFFF) as u16;
                let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
                let cmd_res = {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ModalBox<'_>;
                    if ptr.is_null() {
                        ModalCommandResult::Unhandled
                    } else if ctrl_id == IDCANCEL as u16 {
                        (*ptr).handler.mark_cancel();
                        ModalCommandResult::Handled
                    } else {
                        (*ptr).handler.on_command(hwnd, ctrl_id, notify_code)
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
                            (*ptr).handler.focus_field_by_name(focus_field);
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
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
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
        let win_w = rc.right - rc.left;
        let win_h = rc.bottom - rc.top;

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
            x = x.clamp(work.left, (work.right - win_w).max(work.left));
            y = y.clamp(work.top, (work.bottom - win_h).max(work.top));
        }

        let cls = to_wide(MODAL_CLASS_NAME);
        let ttl = to_wide(title);
        let hinst = GetModuleHandleW(std::ptr::null());
        CreateWindowExW(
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
        )
    }
}

/// 共通モーダルループと §8 Z オーダー保護破棄シーケンス。
pub(super) fn run_modal_loop<H: ModalHandler>(
    parent: HWND,
    dlg: HWND,
    initial_focus: HWND,
    handler: &mut H,
) {
    let mut mbox = ModalBox { handler };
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
        while !mbox.handler.is_done() {
            let ret = GetMessageW(&raw mut msg, 0, 0, 0);
            if ret == 0 {
                quit_code = Some(msg.wparam as i32);
                break;
            }
            if ret < 0 {
                break;
            }
            if msg.message == WM_KEYDOWN {
                let focus = GetFocus();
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
    // SAFETY: 親モーダル上に子コントロールを生成してフォントを設定する。
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            spec.ex_style,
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
        if hwnd != 0 && spec.font != 0 {
            SendMessageW(hwnd, WM_SETFONT, spec.font as usize, 0);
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
}
