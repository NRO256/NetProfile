//! 独自モーダルダイアログ群（プロファイル作成・編集、バージョン情報、ショートカット一覧）。
//! すべてのモーダル終了時に win32-rust-gui.md §8 の Z オーダー保護順序
//! （EnableWindow(parent, TRUE) -> GWLP_USERDATA=0 -> DestroyWindow -> SetForegroundWindow(parent)）を厳守する。

use std::cell::Cell;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

use netprofile_lib::config::profile_from_adapter;
use netprofile_lib::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkAdapterInfo, NetworkProfile,
};
use netprofile_lib::validation::{ipv4_mask_to_prefix, validate_profile};

use super::ffi::{
    AdjustWindowRectExForDpi, BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CB_ADDSTRING,
    CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CBS_HASSTRINGS, COLOR_BTNFACE,
    COLOR_WINDOWTEXT, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EM_SETLIMITTEXT, EM_SETSEL, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_LEFT,
    ES_MULTILINE, ES_READONLY, EnableWindow, GWLP_USERDATA, GetFocus, GetMessageW,
    GetModuleHandleW, GetMonitorInfoW, GetSysColor, GetSysColorBrush, GetWindowLongPtrW,
    GetWindowRect, HFONT, HWND, IDC_ARROW, IDCANCEL, IDOK, IsDialogMessageW, IsWindow, LPARAM,
    LRESULT, LoadCursorW, MB_ICONWARNING, MONITOR_DEFAULTTONEAREST, MONITORINFO, MSG,
    MonitorFromWindow, PostQuitMessage, RECT, RegisterClassExW, SS_LEFT, SS_NOPREFIX, SW_SHOW,
    SendMessageW, SetBkMode, SetFocus, SetForegroundWindow, SetTextColor, SetWindowLongPtrW,
    ShowWindow, TRANSPARENT, TranslateMessage, UINT, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC,
    WM_SETFONT, WNDCLASSEXW, WPARAM, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE,
    WS_EX_DLGMODALFRAME, WS_GROUP, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use super::helpers::{
    copy_text_to_clipboard, get_window_dpi, get_window_text, open_with_shell, scale_dpi,
    set_window_text, show_message_box, to_wide,
};

const MODAL_CLASS_NAME: &str = "NetProfileModalDialogClass";
const DOWNLOAD_URL: &str = "https://github.com/NRO256/NetProfile/releases";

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

enum ModalCommandResult {
    Unhandled,
    Handled,
    ShowValidationError {
        title: &'static str,
        message: String,
        focus_field: &'static str,
    },
}

trait ModalHandler {
    fn on_command(&mut self, dlg: HWND, ctrl_id: u16, notify_code: u16) -> ModalCommandResult;
    fn focus_field_by_name(&mut self, _field: &'static str) {}
    fn is_done(&self) -> bool;
    fn mark_cancel(&mut self);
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
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as isize;
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
                return GetSysColorBrush(COLOR_BTNFACE);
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
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// 親ウィンドウ中央（負座標モニター対応の `rc_work` クランプ）へモーダルウィンドウを生成する。
fn create_modal_window(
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
fn run_modal_loop<H: ModalHandler>(parent: HWND, dlg: HWND, initial_focus: HWND, handler: &mut H) {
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

#[allow(clippy::too_many_arguments)]
fn make_ctrl(
    parent: HWND,
    font: HFONT,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    id: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let cls = to_wide(class);
    let txt = to_wide(text);
    // SAFETY: 親モーダル上に子コントロールを生成してフォントを設定する。
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let hwnd = CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x,
            y,
            w,
            h,
            parent,
            id as isize,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd != 0 && font != 0 {
            SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
        }
        hwnd
    }
}

fn add_combo_items(hwnd: HWND, items: &[&str], selected: usize) {
    // SAFETY: ComboBox へ文字列を追加し選択位置を設定する。
    unsafe {
        for item in items {
            let w = to_wide(item);
            SendMessageW(hwnd, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        SendMessageW(hwnd, CB_SETCURSEL, selected, 0);
    }
}

fn get_combo_sel(hwnd: HWND) -> usize {
    // SAFETY: ComboBox の現在選択インデックス取得。
    let v = unsafe { SendMessageW(hwnd, CB_GETCURSEL, 0, 0) };
    if v < 0 { 0 } else { v as usize }
}

// =========================================================================
// 1. バージョン情報ダイアログ（MEMORY.md 規約準拠: 名前・作成者・版数・DLリンクのみ）
// =========================================================================

const IDC_ABOUT_OPEN_DL: u16 = 3001;
const IDC_ABOUT_COPY_DL: u16 = 3002;

struct AboutHandler {
    done: Cell<bool>,
}

impl ModalHandler for AboutHandler {
    fn on_command(&mut self, dlg: HWND, ctrl_id: u16, _notify_code: u16) -> ModalCommandResult {
        match ctrl_id {
            IDC_ABOUT_OPEN_DL => {
                open_with_shell(dlg, DOWNLOAD_URL);
                ModalCommandResult::Handled
            }
            IDC_ABOUT_COPY_DL => {
                copy_text_to_clipboard(dlg, DOWNLOAD_URL);
                ModalCommandResult::Handled
            }
            x if x == IDOK as u16 => {
                self.done.set(true);
                ModalCommandResult::Handled
            }
            _ => ModalCommandResult::Unhandled,
        }
    }

    fn is_done(&self) -> bool {
        self.done.get()
    }

    fn mark_cancel(&mut self) {
        self.done.set(true);
    }
}

/// シンプルなバージョン情報ダイアログ（ソフトウェア名・作成者・バージョン番号・ダウンロード先リンクのみ）。
pub fn show_about_dialog(parent: HWND, font: HFONT) {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, "バージョン情報", 440, 178, dpi);
    if dlg == 0 {
        return;
    }

    let info_text = format!(
        "ソフトウェア名: NetProfile\r\n作成者: NRO / Antigravity\r\nバージョン: v{}\r\nダウンロード先: {}",
        env!("CARGO_PKG_VERSION"),
        DOWNLOAD_URL
    );
    let edit = make_ctrl(
        dlg,
        font,
        "EDIT",
        &info_text,
        ES_LEFT | ES_MULTILINE | ES_READONLY | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        3000,
        s(14),
        s(14),
        s(412),
        s(108),
    );
    let _btn_open = make_ctrl(
        dlg,
        font,
        "BUTTON",
        "ダウンロード先を開く(&D)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_ABOUT_OPEN_DL as usize,
        s(14),
        s(134),
        s(176),
        s(30),
    );
    let _btn_copy = make_ctrl(
        dlg,
        font,
        "BUTTON",
        "URLコピー(&C)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_ABOUT_COPY_DL as usize,
        s(198),
        s(134),
        s(110),
        s(30),
    );
    let btn_ok = make_ctrl(
        dlg,
        font,
        "BUTTON",
        "閉じる(&X)",
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        0,
        IDOK as usize,
        s(336),
        s(134),
        s(90),
        s(30),
    );

    let mut handler = AboutHandler {
        done: Cell::new(false),
    };
    let _ = edit;
    run_modal_loop(parent, dlg, btn_ok, &mut handler);
}

// =========================================================================
// 2. キーボードショートカット一覧・情報閲覧ダイアログ
// =========================================================================

struct TextViewHandler {
    done: Cell<bool>,
}

impl ModalHandler for TextViewHandler {
    fn on_command(&mut self, _dlg: HWND, ctrl_id: u16, _notify_code: u16) -> ModalCommandResult {
        if ctrl_id == IDOK as u16 {
            self.done.set(true);
            return ModalCommandResult::Handled;
        }
        ModalCommandResult::Unhandled
    }

    fn is_done(&self) -> bool {
        self.done.get()
    }

    fn mark_cancel(&mut self) {
        self.done.set(true);
    }
}

pub fn show_readonly_text_dialog(parent: HWND, font: HFONT, title: &str, body: &str) {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, title, 540, 360, dpi);
    if dlg == 0 {
        return;
    }

    let edit = make_ctrl(
        dlg,
        font,
        "EDIT",
        body,
        ES_LEFT | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        3100,
        s(12),
        s(12),
        s(516),
        s(298),
    );
    // SAFETY: 32KB 制限を解除。
    unsafe {
        SendMessageW(edit, EM_SETLIMITTEXT, 0x7FFF_FFFE, 0);
    }
    let _btn_close = make_ctrl(
        dlg,
        font,
        "BUTTON",
        "閉じる(&X)",
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        0,
        IDOK as usize,
        s(438),
        s(320),
        s(90),
        s(28),
    );

    let mut handler = TextViewHandler {
        done: Cell::new(false),
    };
    run_modal_loop(parent, dlg, edit, &mut handler);
}

// =========================================================================
// 3. プロファイル作成・編集モーダルダイアログ
// =========================================================================

const IDC_ED_NAME: u16 = 4001;
const IDC_ED_ADAPTER: u16 = 4002;
const IDC_ED_MEMO: u16 = 4003;
const IDC_ED_V4_MODE: u16 = 4010;
const IDC_ED_V4_ADDR: u16 = 4011;
const IDC_ED_V4_MASK: u16 = 4012;
const IDC_ED_V4_GW: u16 = 4013;
const IDC_ED_V4_DNS_MODE: u16 = 4014;
const IDC_ED_V4_DNS1: u16 = 4015;
const IDC_ED_V4_DNS2: u16 = 4016;
const IDC_ED_V6_MODE: u16 = 4020;
const IDC_ED_V6_ADDR: u16 = 4021;
const IDC_ED_V6_PREFIX: u16 = 4022;
const IDC_ED_V6_GW: u16 = 4023;
const IDC_ED_V6_DNS_MODE: u16 = 4024;
const IDC_ED_V6_DNS1: u16 = 4025;
const IDC_ED_V6_DNS2: u16 = 4026;
const IDC_ED_BTN_IMPORT_CUR: u16 = 4030;

struct ProfileEditHandler<'a> {
    profile_id: String,
    adapters: &'a [NetworkAdapterInfo],
    current_adapter: Option<&'a NetworkAdapterInfo>,
    result: Option<NetworkProfile>,
    done: bool,

    h_name: HWND,
    h_adapter: HWND,
    h_memo: HWND,
    h_v4_mode: HWND,
    h_v4_addr: HWND,
    h_v4_mask: HWND,
    h_v4_gw: HWND,
    h_v4_dns_mode: HWND,
    h_v4_dns1: HWND,
    h_v4_dns2: HWND,
    h_v6_mode: HWND,
    h_v6_addr: HWND,
    h_v6_prefix: HWND,
    h_v6_gw: HWND,
    h_v6_dns_mode: HWND,
    h_v6_dns1: HWND,
    h_v6_dns2: HWND,
}

impl ProfileEditHandler<'_> {
    fn sync_enabled_fields(&self) {
        let v4_mode = get_combo_sel(self.h_v4_mode);
        let v4_static = v4_mode == 2;
        let v4_dns_mode = get_combo_sel(self.h_v4_dns_mode);
        // 仕様書 §5.1: IPv4 Static 選択時に DNS Auto(1) が選ばれていたら Manual(2) へ自動補正
        if v4_static && v4_dns_mode == 1 {
            // SAFETY: コンボ選択を Manual(2) へ補正。
            unsafe {
                SendMessageW(self.h_v4_dns_mode, CB_SETCURSEL, 2, 0);
            }
        }
        let v4_dns_manual = get_combo_sel(self.h_v4_dns_mode) == 2;

        let v6_static = get_combo_sel(self.h_v6_mode) == 2;
        let v6_dns_manual = get_combo_sel(self.h_v6_dns_mode) == 2;

        let controls = [
            (self.h_v4_addr, v4_static),
            (self.h_v4_mask, v4_static),
            (self.h_v4_gw, v4_static),
            (self.h_v4_dns1, v4_dns_manual),
            (self.h_v4_dns2, v4_dns_manual),
            (self.h_v6_addr, v6_static),
            (self.h_v6_prefix, v6_static),
            (self.h_v6_gw, v6_static),
            (self.h_v6_dns1, v6_dns_manual),
            (self.h_v6_dns2, v6_dns_manual),
        ];

        // SAFETY: フォーカスが無効化対象にあれば h_name へ退避してから EnableWindow する。
        unsafe {
            let focused = GetFocus();
            for (h, en) in controls {
                if !en && focused == h {
                    SetFocus(self.h_name);
                }
                EnableWindow(h, if en { 1 } else { 0 });
            }
        }
    }

    fn populate_from_profile(&self, p: &NetworkProfile) {
        set_window_text(self.h_name, &p.name);
        set_window_text(self.h_memo, &p.memo);

        let adapter_sel = p
            .preferred_adapter_guid
            .as_deref()
            .and_then(|g| {
                self.adapters
                    .iter()
                    .position(|a| a.adapter_guid.eq_ignore_ascii_case(g))
                    .map(|idx| idx + 1)
            })
            .unwrap_or(0);
        // SAFETY: ComboBox 選択反映。
        unsafe {
            SendMessageW(self.h_adapter, CB_SETCURSEL, adapter_sel, 0);
            SendMessageW(
                self.h_v4_mode,
                CB_SETCURSEL,
                match p.ipv4.ip_mode {
                    Ipv4Mode::Unchanged => 0,
                    Ipv4Mode::Dhcp => 1,
                    Ipv4Mode::Static => 2,
                },
                0,
            );
            SendMessageW(
                self.h_v4_dns_mode,
                CB_SETCURSEL,
                match p.ipv4.dns_mode {
                    DnsMode::Unchanged => 0,
                    DnsMode::Auto => 1,
                    DnsMode::Manual => 2,
                },
                0,
            );
            SendMessageW(
                self.h_v6_mode,
                CB_SETCURSEL,
                match p.ipv6.ip_mode {
                    Ipv6Mode::Unchanged => 0,
                    Ipv6Mode::Auto => 1,
                    Ipv6Mode::Static => 2,
                },
                0,
            );
            SendMessageW(
                self.h_v6_dns_mode,
                CB_SETCURSEL,
                match p.ipv6.dns_mode {
                    DnsMode::Unchanged => 0,
                    DnsMode::Auto => 1,
                    DnsMode::Manual => 2,
                },
                0,
            );
        }

        set_window_text(
            self.h_v4_addr,
            &p.ipv4.address.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_mask,
            &p.ipv4
                .subnet_mask
                .map(|a| a.to_string())
                .unwrap_or_else(|| "255.255.255.0".to_string()),
        );
        set_window_text(
            self.h_v4_gw,
            &p.ipv4.gateway.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_dns1,
            &p.ipv4
                .primary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_dns2,
            &p.ipv4
                .secondary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );

        set_window_text(
            self.h_v6_addr,
            &p.ipv6.address.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_prefix,
            &p.ipv6
                .prefix_length
                .map(|v| v.to_string())
                .unwrap_or_else(|| "64".to_string()),
        );
        set_window_text(
            self.h_v6_gw,
            &p.ipv6.gateway.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_dns1,
            &p.ipv6
                .primary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_dns2,
            &p.ipv6
                .secondary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );

        self.sync_enabled_fields();
    }

    fn focus_field(&self, field: &str) {
        let target = match field {
            "name" => self.h_name,
            "memo" => self.h_memo,
            "v4_addr" => self.h_v4_addr,
            "v4_mask" => self.h_v4_mask,
            "v4_gw" => self.h_v4_gw,
            "v4_dns_mode" => self.h_v4_dns_mode,
            "v4_dns1" => self.h_v4_dns1,
            "v4_dns2" => self.h_v4_dns2,
            "v6_addr" => self.h_v6_addr,
            "v6_prefix" => self.h_v6_prefix,
            "v6_gw" => self.h_v6_gw,
            "v6_dns1" => self.h_v6_dns1,
            "v6_dns2" => self.h_v6_dns2,
            _ => self.h_name,
        };
        // SAFETY: エラー欄へフォーカス移動＋全選択。
        unsafe {
            SetFocus(target);
            SendMessageW(target, EM_SETSEL, 0, -1);
        }
    }

    fn try_collect(&self) -> Result<NetworkProfile, (&'static str, String)> {
        let name = get_window_text(self.h_name).trim().to_string();
        let memo = get_window_text(self.h_memo).trim().to_string();
        let adapter_sel = get_combo_sel(self.h_adapter);
        let preferred_adapter_guid = if adapter_sel > 0 {
            self.adapters
                .get(adapter_sel - 1)
                .map(|a| a.adapter_guid.clone())
        } else {
            None
        };

        let v4_ip_mode = match get_combo_sel(self.h_v4_mode) {
            1 => Ipv4Mode::Dhcp,
            2 => Ipv4Mode::Static,
            _ => Ipv4Mode::Unchanged,
        };
        let v4_dns_mode = match get_combo_sel(self.h_v4_dns_mode) {
            1 => DnsMode::Auto,
            2 => DnsMode::Manual,
            _ => DnsMode::Unchanged,
        };

        let parse_opt_v4 = |hwnd: HWND,
                            field: &'static str,
                            label: &str|
         -> Result<Option<Ipv4Addr>, (&'static str, String)> {
            let s = get_window_text(hwnd).trim().to_string();
            if s.is_empty() {
                Ok(None)
            } else {
                s.parse::<Ipv4Addr>()
                    .map(Some)
                    .map_err(|_| (field, format!("{label} の IPv4 形式が不正です。")))
            }
        };
        let parse_opt_v6 = |hwnd: HWND,
                            field: &'static str,
                            label: &str|
         -> Result<Option<Ipv6Addr>, (&'static str, String)> {
            let s = get_window_text(hwnd).trim().to_string();
            if s.is_empty() {
                Ok(None)
            } else {
                s.parse::<Ipv6Addr>()
                    .map(Some)
                    .map_err(|_| (field, format!("{label} の IPv6 形式が不正です。")))
            }
        };

        let (v4_addr, v4_mask, v4_gw) = if v4_ip_mode == Ipv4Mode::Static {
            (
                parse_opt_v4(self.h_v4_addr, "v4_addr", "IPv4 アドレス")?,
                parse_opt_v4(self.h_v4_mask, "v4_mask", "IPv4 サブネットマスク")?,
                parse_opt_v4(self.h_v4_gw, "v4_gw", "IPv4 デフォルトゲートウェイ")?,
            )
        } else {
            (None, None, None)
        };
        let (v4_dns1, v4_dns2) = if v4_dns_mode == DnsMode::Manual {
            (
                parse_opt_v4(self.h_v4_dns1, "v4_dns1", "IPv4 優先 DNS")?,
                parse_opt_v4(self.h_v4_dns2, "v4_dns2", "IPv4 代替 DNS")?,
            )
        } else {
            (None, None)
        };

        let v6_ip_mode = match get_combo_sel(self.h_v6_mode) {
            1 => Ipv6Mode::Auto,
            2 => Ipv6Mode::Static,
            _ => Ipv6Mode::Unchanged,
        };
        let v6_dns_mode = match get_combo_sel(self.h_v6_dns_mode) {
            1 => DnsMode::Auto,
            2 => DnsMode::Manual,
            _ => DnsMode::Unchanged,
        };

        let (v6_addr, v6_prefix, v6_gw) = if v6_ip_mode == Ipv6Mode::Static {
            let pref_s = get_window_text(self.h_v6_prefix).trim().to_string();
            let pref = if pref_s.is_empty() {
                None
            } else {
                Some(pref_s.parse::<u8>().map_err(|_| {
                    (
                        "v6_prefix",
                        "IPv6 プレフィックス長は 1〜128 の数値で入力してください。".to_string(),
                    )
                })?)
            };
            (
                parse_opt_v6(self.h_v6_addr, "v6_addr", "IPv6 アドレス")?,
                pref,
                parse_opt_v6(self.h_v6_gw, "v6_gw", "IPv6 デフォルトゲートウェイ")?,
            )
        } else {
            (None, None, None)
        };
        let (v6_dns1, v6_dns2) = if v6_dns_mode == DnsMode::Manual {
            (
                parse_opt_v6(self.h_v6_dns1, "v6_dns1", "IPv6 優先 DNS")?,
                parse_opt_v6(self.h_v6_dns2, "v6_dns2", "IPv6 代替 DNS")?,
            )
        } else {
            (None, None)
        };

        let prof = NetworkProfile {
            id: self.profile_id.clone(),
            name,
            preferred_adapter_guid,
            memo,
            ipv4: Ipv4Profile {
                ip_mode: v4_ip_mode,
                address: v4_addr,
                subnet_mask: v4_mask,
                gateway: v4_gw,
                dns_mode: v4_dns_mode,
                primary_dns: v4_dns1,
                secondary_dns: v4_dns2,
            },
            ipv6: Ipv6Profile {
                ip_mode: v6_ip_mode,
                address: v6_addr,
                prefix_length: v6_prefix,
                gateway: v6_gw,
                dns_mode: v6_dns_mode,
                primary_dns: v6_dns1,
                secondary_dns: v6_dns2,
            },
        };

        validate_profile(&prof).map_err(|e| (e.field, e.message))?;
        let _ = ipv4_mask_to_prefix;
        Ok(prof)
    }
}

impl ModalHandler for ProfileEditHandler<'_> {
    fn on_command(&mut self, _dlg: HWND, ctrl_id: u16, notify_code: u16) -> ModalCommandResult {
        if notify_code == CBN_SELCHANGE
            && matches!(
                ctrl_id,
                IDC_ED_V4_MODE | IDC_ED_V4_DNS_MODE | IDC_ED_V6_MODE | IDC_ED_V6_DNS_MODE
            )
        {
            self.sync_enabled_fields();
            return ModalCommandResult::Handled;
        }
        if ctrl_id == IDC_ED_BTN_IMPORT_CUR {
            if let Some(adapter) = self.current_adapter {
                let current_name = get_window_text(self.h_name);
                let name = if current_name.trim().is_empty() {
                    adapter.friendly_name.clone()
                } else {
                    current_name
                };
                let imported = profile_from_adapter(self.profile_id.clone(), name, adapter);
                self.populate_from_profile(&imported);
            }
            return ModalCommandResult::Handled;
        }
        if ctrl_id == IDOK as u16 {
            return match self.try_collect() {
                Ok(profile) => {
                    self.result = Some(profile);
                    self.done = true;
                    ModalCommandResult::Handled
                }
                Err((field, msg)) => ModalCommandResult::ShowValidationError {
                    title: "入力エラー",
                    message: msg,
                    focus_field: field,
                },
            };
        }
        ModalCommandResult::Unhandled
    }

    fn focus_field_by_name(&mut self, field: &'static str) {
        self.focus_field(field);
    }

    fn is_done(&self) -> bool {
        self.done
    }

    fn mark_cancel(&mut self) {
        self.result = None;
        self.done = true;
    }
}

/// プロファイル作成・編集モーダルダイアログを表示し、保存時は検証済みプロファイルを返す。
pub fn prompt_edit_profile(
    parent: HWND,
    font: HFONT,
    title: &str,
    initial: &NetworkProfile,
    adapters: &[NetworkAdapterInfo],
    current_adapter: Option<&NetworkAdapterInfo>,
) -> Option<NetworkProfile> {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, title, 620, 520, dpi);
    if dlg == 0 {
        return None;
    }

    // 基本情報
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "プロファイル名(&N):",
        SS_LEFT,
        0,
        0,
        s(14),
        s(16),
        s(130),
        s(22),
    );
    let h_name = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP | WS_BORDER,
        WS_EX_CLIENTEDGE,
        IDC_ED_NAME as usize,
        s(150),
        s(12),
        s(454),
        s(26),
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "対象アダプタ(&A):",
        SS_LEFT,
        0,
        0,
        s(14),
        s(48),
        s(130),
        s(22),
    );
    let h_adapter = make_ctrl(
        dlg,
        font,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_VSCROLL | WS_TABSTOP,
        0,
        IDC_ED_ADAPTER as usize,
        s(150),
        s(44),
        s(454),
        s(220),
    );
    let mut adapter_labels = vec!["(実行時に画面で選択中のアダプタ)".to_string()];
    for a in adapters {
        adapter_labels.push(a.display_label());
    }
    let label_refs: Vec<&str> = adapter_labels.iter().map(String::as_str).collect();
    add_combo_items(h_adapter, &label_refs, 0);

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "メモ(&M):",
        SS_LEFT,
        0,
        0,
        s(14),
        s(80),
        s(130),
        s(22),
    );
    let h_memo = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP | WS_BORDER,
        WS_EX_CLIENTEDGE,
        IDC_ED_MEMO as usize,
        s(150),
        s(76),
        s(454),
        s(26),
    );

    // IPv4 グループ
    make_ctrl(
        dlg,
        font,
        "BUTTON",
        "IPv4 設定",
        BS_GROUPBOX | WS_GROUP,
        0,
        0,
        s(14),
        s(112),
        s(590),
        s(172),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "IPv4 モード:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(136),
        s(110),
        s(22),
    );
    let h_v4_mode = make_ctrl(
        dlg,
        font,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_TABSTOP,
        0,
        IDC_ED_V4_MODE as usize,
        s(144),
        s(132),
        s(170),
        s(140),
    );
    add_combo_items(h_v4_mode, &["変更しない", "DHCP (自動取得)", "固定 IP"], 0);

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "DNS モード:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(136),
        s(86),
        s(22),
    );
    let h_v4_dns_mode = make_ctrl(
        dlg,
        font,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_TABSTOP,
        0,
        IDC_ED_V4_DNS_MODE as usize,
        s(418),
        s(132),
        s(174),
        s(140),
    );
    add_combo_items(
        h_v4_dns_mode,
        &["変更しない", "自動取得 (DHCP時のみ)", "手動指定"],
        0,
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "IPv4 アドレス:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(168),
        s(110),
        s(22),
    );
    let h_v4_addr = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V4_ADDR as usize,
        s(144),
        s(164),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "優先 DNS:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(168),
        s(86),
        s(22),
    );
    let h_v4_dns1 = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V4_DNS1 as usize,
        s(418),
        s(164),
        s(174),
        s(24),
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "サブネットマスク:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(200),
        s(114),
        s(22),
    );
    let h_v4_mask = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V4_MASK as usize,
        s(144),
        s(196),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "代替 DNS:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(200),
        s(86),
        s(22),
    );
    let h_v4_dns2 = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V4_DNS2 as usize,
        s(418),
        s(196),
        s(174),
        s(24),
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "ゲートウェイ:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(232),
        s(110),
        s(22),
    );
    let h_v4_gw = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V4_GW as usize,
        s(144),
        s(228),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "※固定IP時はDNS自動不可",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(232),
        s(264),
        s(22),
    );

    // IPv6 グループ
    make_ctrl(
        dlg,
        font,
        "BUTTON",
        "IPv6 設定",
        BS_GROUPBOX | WS_GROUP,
        0,
        0,
        s(14),
        s(294),
        s(590),
        s(172),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "IPv6 モード:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(318),
        s(110),
        s(22),
    );
    let h_v6_mode = make_ctrl(
        dlg,
        font,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_TABSTOP,
        0,
        IDC_ED_V6_MODE as usize,
        s(144),
        s(314),
        s(170),
        s(140),
    );
    add_combo_items(
        h_v6_mode,
        &["変更しない", "自動 (SLAAC/DHCPv6)", "固定 IP"],
        0,
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "DNSv6 モード:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(318),
        s(86),
        s(22),
    );
    let h_v6_dns_mode = make_ctrl(
        dlg,
        font,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_TABSTOP,
        0,
        IDC_ED_V6_DNS_MODE as usize,
        s(418),
        s(314),
        s(174),
        s(140),
    );
    add_combo_items(h_v6_dns_mode, &["変更しない", "自動取得", "手動指定"], 0);

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "IPv6 アドレス:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(350),
        s(110),
        s(22),
    );
    let h_v6_addr = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V6_ADDR as usize,
        s(144),
        s(346),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "優先 DNSv6:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(350),
        s(86),
        s(22),
    );
    let h_v6_dns1 = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V6_DNS1 as usize,
        s(418),
        s(346),
        s(174),
        s(24),
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "プレフィックス長:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(382),
        s(114),
        s(22),
    );
    let h_v6_prefix = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V6_PREFIX as usize,
        s(144),
        s(378),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "代替 DNSv6:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(382),
        s(86),
        s(22),
    );
    let h_v6_dns2 = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V6_DNS2 as usize,
        s(418),
        s(378),
        s(174),
        s(24),
    );

    make_ctrl(
        dlg,
        font,
        "STATIC",
        "ゲートウェイ:",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(26),
        s(414),
        s(110),
        s(22),
    );
    let h_v6_gw = make_ctrl(
        dlg,
        font,
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_ED_V6_GW as usize,
        s(144),
        s(410),
        s(170),
        s(24),
    );
    make_ctrl(
        dlg,
        font,
        "STATIC",
        "※固定IPv6時はRA無効化",
        SS_LEFT | SS_NOPREFIX,
        0,
        0,
        s(328),
        s(414),
        s(264),
        s(22),
    );

    // 下部ボタン行
    let btn_imp = make_ctrl(
        dlg,
        font,
        "BUTTON",
        "現在設定を取り込む(&G)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_ED_BTN_IMPORT_CUR as usize,
        s(14),
        s(478),
        s(180),
        s(30),
    );
    if current_adapter.is_none() {
        // SAFETY: アダプタ未選択時は取り込みボタンを無効化。
        unsafe {
            EnableWindow(btn_imp, 0);
        }
    }
    make_ctrl(
        dlg,
        font,
        "BUTTON",
        "保存(&S)",
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        0,
        IDOK as usize,
        s(416),
        s(478),
        s(90),
        s(30),
    );
    make_ctrl(
        dlg,
        font,
        "BUTTON",
        "キャンセル",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDCANCEL as usize,
        s(514),
        s(478),
        s(90),
        s(30),
    );

    let mut handler = ProfileEditHandler {
        profile_id: initial.id.clone(),
        adapters,
        current_adapter,
        result: None,
        done: false,
        h_name,
        h_adapter,
        h_memo,
        h_v4_mode,
        h_v4_addr,
        h_v4_mask,
        h_v4_gw,
        h_v4_dns_mode,
        h_v4_dns1,
        h_v4_dns2,
        h_v6_mode,
        h_v6_addr,
        h_v6_prefix,
        h_v6_gw,
        h_v6_dns_mode,
        h_v6_dns1,
        h_v6_dns2,
    };
    handler.populate_from_profile(initial);
    run_modal_loop(parent, dlg, h_name, &mut handler);
    handler.result
}
