//! Win32 API FFI 宣言・定数・構造体定義（外部クレートゼロ・純粋 Win32）。

#![allow(clippy::upper_case_acronyms)]
#![allow(dead_code)]

use std::ffi::c_void;

pub type HWND = isize;
pub type HINSTANCE = isize;
pub type HMENU = isize;
pub type HICON = isize;
pub type HCURSOR = isize;
pub type HBRUSH = isize;
pub type HFONT = isize;
pub type HDC = isize;
pub type HGDIOBJ = isize;
pub type HGLOBAL = isize;
pub type HANDLE = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type UINT = u32;
pub type DWORD = u32;
pub type BOOL = i32;
pub type ATOM = u16;
pub type COLORREF = u32;

pub type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;

// --- ウィンドウ・コントロールスタイル ---
pub const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
pub const WS_CLIPCHILDREN: DWORD = 0x0200_0000;
pub const WS_VISIBLE: DWORD = 0x1000_0000;
pub const WS_CHILD: DWORD = 0x4000_0000;
pub const WS_POPUP: DWORD = 0x8000_0000;
pub const WS_CAPTION: DWORD = 0x00C0_0000;
pub const WS_SYSMENU: DWORD = 0x0008_0000;
pub const WS_BORDER: DWORD = 0x0080_0000;
pub const WS_VSCROLL: DWORD = 0x0020_0000;
pub const WS_TABSTOP: DWORD = 0x0001_0000;
pub const WS_GROUP: DWORD = 0x0002_0000;

pub const WS_EX_CLIENTEDGE: DWORD = 0x0000_0200;
pub const WS_EX_DLGMODALFRAME: DWORD = 0x0000_0001;

pub const BS_PUSHBUTTON: DWORD = 0x0000_0000;
pub const BS_DEFPUSHBUTTON: DWORD = 0x0000_0001;
pub const BS_GROUPBOX: DWORD = 0x0000_0007;

pub const ES_LEFT: DWORD = 0x0000;
pub const ES_MULTILINE: DWORD = 0x0004;
pub const ES_AUTOVSCROLL: DWORD = 0x0040;
pub const ES_AUTOHSCROLL: DWORD = 0x0080;
pub const ES_READONLY: DWORD = 0x0800;

pub const CBS_DROPDOWNLIST: DWORD = 0x0003;
pub const CBS_HASSTRINGS: DWORD = 0x0200;

pub const SS_LEFT: DWORD = 0x0000;
pub const SS_NOPREFIX: DWORD = 0x0080;

pub const LVS_REPORT: DWORD = 0x0001;
pub const LVS_SINGLESEL: DWORD = 0x0004;
pub const LVS_SHOWSELALWAYS: DWORD = 0x0008;
pub const LVS_EX_FULLROWSELECT: usize = 0x0000_0020;
pub const LVS_EX_GRIDLINES: usize = 0x0000_0001;
pub const LVS_EX_DOUBLEBUFFER: usize = 0x0001_0000;

pub const SBARS_SIZEGRIP: DWORD = 0x0100;

// --- メッセージ ---
pub const WM_CREATE: UINT = 0x0001;
pub const WM_DESTROY: UINT = 0x0002;
pub const WM_SIZE: UINT = 0x0005;
pub const WM_ACTIVATE: UINT = 0x0006;
pub const WM_SETFOCUS: UINT = 0x0007;
pub const WM_CLOSE: UINT = 0x0010;
pub const WM_QUIT: UINT = 0x0012;
pub const WM_GETMINMAXINFO: UINT = 0x0024;
pub const WM_SETFONT: UINT = 0x0030;
pub const WM_NOTIFY: UINT = 0x004E;
pub const WM_CONTEXTMENU: UINT = 0x007B;
pub const WM_KEYDOWN: UINT = 0x0100;
pub const WM_SYSKEYDOWN: UINT = 0x0104;
pub const WM_COMMAND: UINT = 0x0111;
pub const WM_CTLCOLORSTATIC: UINT = 0x0138;
pub const WM_DPICHANGED: UINT = 0x02E0;
pub const WM_APP: UINT = 0x8000;
pub const WM_APP_APPLY_PROGRESS: UINT = WM_APP + 1;
pub const WM_APP_APPLY_DONE: UINT = WM_APP + 2;

pub const SIZE_MINIMIZED: usize = 1;

// --- 通知コード ---
pub const BN_CLICKED: u16 = 0;
pub const CBN_SELCHANGE: u16 = 1;
pub const NM_DBLCLK: i32 = -3;
pub const LVN_ITEMCHANGED: i32 = -101;
pub const LVIF_TEXT: UINT = 0x0001;
pub const LVIF_STATE: UINT = 0x0008;
pub const LVIS_FOCUSED: UINT = 0x0001;
pub const LVIS_SELECTED: UINT = 0x0002;
pub const LVNI_SELECTED: usize = 0x0002;
pub const LVCF_FMT: UINT = 0x0001;
pub const LVCF_WIDTH: UINT = 0x0002;
pub const LVCF_TEXT: UINT = 0x0004;
pub const LVCF_SUBITEM: UINT = 0x0008;
pub const LVCFMT_LEFT: i32 = 0x0000;

pub const LVM_FIRST: UINT = 0x1000;
pub const LVM_DELETEALLITEMS: UINT = LVM_FIRST + 9;
pub const LVM_GETNEXTITEM: UINT = LVM_FIRST + 12;
pub const LVM_ENSUREVISIBLE: UINT = LVM_FIRST + 19;
pub const LVM_SETCOLUMNWIDTH: UINT = LVM_FIRST + 30;
pub const LVM_SETITEMSTATE: UINT = LVM_FIRST + 43;
pub const LVM_SETEXTENDEDLISTVIEWSTYLE: UINT = LVM_FIRST + 54;
pub const LVM_INSERTITEMW: UINT = LVM_FIRST + 77;
pub const LVM_INSERTCOLUMNW: UINT = LVM_FIRST + 97;
pub const LVM_SETITEMTEXTW: UINT = LVM_FIRST + 116;

pub const CB_ADDSTRING: UINT = 0x0143;
pub const CB_GETCURSEL: UINT = 0x0147;
pub const CB_RESETCONTENT: UINT = 0x014B;
pub const CB_SETCURSEL: UINT = 0x014E;

pub const EM_SETSEL: UINT = 0x00B1;
pub const EM_SETLIMITTEXT: UINT = 0x00C5;

pub const SB_SETPARTS: UINT = 0x0404;
pub const SB_SETTEXTW: UINT = 0x040B;

// --- キー・ダイアログ・メニュー ---
pub const VK_RETURN: usize = 0x0D;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_ESCAPE: usize = 0x1B;
pub const VK_UP: usize = 0x26;
pub const VK_DOWN: usize = 0x28;
pub const VK_DELETE: usize = 0x2E;
pub const VK_F2: usize = 0x71;
pub const VK_F5: usize = 0x74;

pub const IDOK: i32 = 1;
pub const IDCANCEL: i32 = 2;
pub const IDYES: i32 = 6;
pub const MB_OK: UINT = 0x0000_0000;
pub const MB_YESNO: UINT = 0x0000_0004;
pub const MB_ICONERROR: UINT = 0x0000_0010;
pub const MB_ICONQUESTION: UINT = 0x0000_0020;
pub const MB_ICONWARNING: UINT = 0x0000_0030;
pub const MB_ICONINFORMATION: UINT = 0x0000_0040;
pub const MB_DEFBUTTON2: UINT = 0x0000_0100;

pub const MF_STRING: UINT = 0x0000_0000;
pub const MF_POPUP: UINT = 0x0000_0010;
pub const MF_SEPARATOR: UINT = 0x0000_0800;
pub const MF_BYCOMMAND: UINT = 0x0000_0000;
pub const MF_ENABLED: UINT = 0x0000_0000;
pub const MF_GRAYED: UINT = 0x0000_0001;
pub const MF_UNCHECKED: UINT = 0x0000_0000;
pub const MF_CHECKED: UINT = 0x0000_0008;
pub const TPM_LEFTALIGN: UINT = 0x0000;
pub const TPM_RIGHTBUTTON: UINT = 0x0002;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOWMAXIMIZED: i32 = 3;
pub const SW_SHOW: i32 = 5;
pub const SWP_NOZORDER: UINT = 0x0004;
pub const SWP_NOACTIVATE: UINT = 0x0010;

pub const GWLP_USERDATA: i32 = -21;
pub const COLOR_BTNFACE: i32 = 15;
pub const COLOR_WINDOWTEXT: i32 = 8;
pub const TRANSPARENT: i32 = 1;
pub const IDC_ARROW: usize = 32512;
pub const IDI_APPLICATION: usize = 32512;
pub const CS_HREDRAW: UINT = 0x0002;
pub const CS_VREDRAW: UINT = 0x0001;
pub const CW_USEDEFAULT: i32 = -2147483648;
pub const MONITOR_DEFAULTTONEAREST: DWORD = 2;

pub const SPI_GETNONCLIENTMETRICS: UINT = 0x0029;
pub const SPI_GETHIGHCONTRAST: UINT = 0x0042;
pub const HCF_HIGHCONTRASTON: DWORD = 0x0000_0001;

pub const ICC_LISTVIEW_CLASSES: DWORD = 0x0000_0001;
pub const ICC_BAR_CLASSES: DWORD = 0x0000_0004;

pub const CF_UNICODETEXT: UINT = 13;
pub const GMEM_MOVEABLE: UINT = 0x0002;

pub const COINIT_APARTMENTTHREADED: DWORD = 0x2;
pub const LOAD_LIBRARY_SEARCH_SYSTEM32: DWORD = 0x0000_0800;
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

pub const SEE_MASK_NOCLOSEPROCESS: DWORD = 0x0000_0040;
pub const WAIT_OBJECT_0: DWORD = 0;
pub const WAIT_TIMEOUT: DWORD = 0x0000_0102;
pub const ERROR_CANCELLED: DWORD = 1223;

pub const OFN_OVERWRITEPROMPT: DWORD = 0x0000_0002;
pub const OFN_NOCHANGEDIR: DWORD = 0x0000_0008;
pub const OFN_PATHMUSTEXIST: DWORD = 0x0000_0800;
pub const OFN_FILEMUSTEXIST: DWORD = 0x0000_1000;

// --- 構造体 ---
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub wparam: WPARAM,
    pub lparam: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cb_size: UINT,
    pub style: UINT,
    pub lpfn_wnd_proc: WNDPROC,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: HINSTANCE,
    pub h_icon: HICON,
    pub h_cursor: HCURSOR,
    pub hbr_background: HBRUSH,
    pub lpsz_menu_name: *const u16,
    pub lpsz_class_name: *const u16,
    pub h_icon_sm: HICON,
}

#[repr(C)]
#[derive(Default)]
pub struct MINMAXINFO {
    pub pt_reserved: POINT,
    pub pt_max_size: POINT,
    pub pt_max_position: POINT,
    pub pt_min_track_size: POINT,
    pub pt_max_track_size: POINT,
}

#[repr(C)]
#[derive(Default)]
pub struct MONITORINFO {
    pub cb_size: DWORD,
    pub rc_monitor: RECT,
    pub rc_work: RECT,
    pub dw_flags: DWORD,
}

#[repr(C)]
pub struct INITCOMMONCONTROLSEX {
    pub dw_size: DWORD,
    pub dw_icc: DWORD,
}

#[repr(C)]
#[derive(Default)]
pub struct NMHDR {
    pub hwnd_from: HWND,
    pub id_from: usize,
    pub code: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct NMLISTVIEW {
    pub hdr: NMHDR,
    pub i_item: i32,
    pub i_sub_item: i32,
    pub u_new_state: UINT,
    pub u_old_state: UINT,
    pub u_changed: UINT,
    pub pt_action: POINT,
    pub l_param: LPARAM,
}

#[repr(C)]
pub struct LVCOLUMNW {
    pub mask: UINT,
    pub fmt: i32,
    pub cx: i32,
    pub psz_text: *mut u16,
    pub cch_text_max: i32,
    pub i_sub_item: i32,
    pub i_image: i32,
    pub i_order: i32,
}

impl Default for LVCOLUMNW {
    fn default() -> Self {
        Self {
            mask: 0,
            fmt: 0,
            cx: 0,
            psz_text: std::ptr::null_mut(),
            cch_text_max: 0,
            i_sub_item: 0,
            i_image: 0,
            i_order: 0,
        }
    }
}

#[repr(C)]
pub struct LVITEMW {
    pub mask: UINT,
    pub i_item: i32,
    pub i_sub_item: i32,
    pub state: UINT,
    pub state_mask: UINT,
    pub psz_text: *mut u16,
    pub cch_text_max: i32,
    pub i_image: i32,
    pub l_param: LPARAM,
}

impl Default for LVITEMW {
    fn default() -> Self {
        Self {
            mask: 0,
            i_item: 0,
            i_sub_item: 0,
            state: 0,
            state_mask: 0,
            psz_text: std::ptr::null_mut(),
            cch_text_max: 0,
            i_image: 0,
            l_param: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LOGFONTW {
    pub lf_height: i32,
    pub lf_width: i32,
    pub lf_escapement: i32,
    pub lf_orientation: i32,
    pub lf_weight: i32,
    pub lf_italic: u8,
    pub lf_underline: u8,
    pub lf_strike_out: u8,
    pub lf_char_set: u8,
    pub lf_out_precision: u8,
    pub lf_clip_precision: u8,
    pub lf_quality: u8,
    pub lf_pitch_and_family: u8,
    pub lf_face_name: [u16; 32],
}

impl Default for LOGFONTW {
    fn default() -> Self {
        Self {
            lf_height: 0,
            lf_width: 0,
            lf_escapement: 0,
            lf_orientation: 0,
            lf_weight: 400,
            lf_italic: 0,
            lf_underline: 0,
            lf_strike_out: 0,
            lf_char_set: 1,
            lf_out_precision: 0,
            lf_clip_precision: 0,
            lf_quality: 5,
            lf_pitch_and_family: 0,
            lf_face_name: [0; 32],
        }
    }
}

#[repr(C)]
pub struct NONCLIENTMETRICSW {
    pub cb_size: UINT,
    pub i_border_width: i32,
    pub i_scroll_width: i32,
    pub i_scroll_height: i32,
    pub i_caption_width: i32,
    pub i_caption_height: i32,
    pub lf_caption_font: LOGFONTW,
    pub i_sm_caption_width: i32,
    pub i_sm_caption_height: i32,
    pub lf_sm_caption_font: LOGFONTW,
    pub i_menu_width: i32,
    pub i_menu_height: i32,
    pub lf_menu_font: LOGFONTW,
    pub lf_status_font: LOGFONTW,
    pub lf_message_font: LOGFONTW,
    pub i_padded_border_width: i32,
}

impl Default for NONCLIENTMETRICSW {
    fn default() -> Self {
        Self {
            cb_size: std::mem::size_of::<Self>() as UINT,
            i_border_width: 0,
            i_scroll_width: 0,
            i_scroll_height: 0,
            i_caption_width: 0,
            i_caption_height: 0,
            lf_caption_font: LOGFONTW::default(),
            i_sm_caption_width: 0,
            i_sm_caption_height: 0,
            lf_sm_caption_font: LOGFONTW::default(),
            i_menu_width: 0,
            i_menu_height: 0,
            lf_menu_font: LOGFONTW::default(),
            lf_status_font: LOGFONTW::default(),
            lf_message_font: LOGFONTW::default(),
            i_padded_border_width: 0,
        }
    }
}

#[repr(C)]
pub struct HIGHCONTRASTW {
    pub cb_size: UINT,
    pub dw_flags: DWORD,
    pub lpsz_default_scheme: *mut u16,
}

#[repr(C)]
pub struct SHELLEXECUTEINFOW {
    pub cb_size: DWORD,
    pub f_mask: DWORD,
    pub hwnd: HWND,
    pub lp_verb: *const u16,
    pub lp_file: *const u16,
    pub lp_parameters: *const u16,
    pub lp_directory: *const u16,
    pub n_show: i32,
    pub h_inst_app: HINSTANCE,
    pub lp_id_list: *mut c_void,
    pub lp_class: *const u16,
    pub hkey_class: HANDLE,
    pub dw_hot_key: DWORD,
    pub h_monitor: HANDLE,
    pub h_process: HANDLE,
}

impl Default for SHELLEXECUTEINFOW {
    fn default() -> Self {
        Self {
            cb_size: std::mem::size_of::<Self>() as DWORD,
            f_mask: 0,
            hwnd: 0,
            lp_verb: std::ptr::null(),
            lp_file: std::ptr::null(),
            lp_parameters: std::ptr::null(),
            lp_directory: std::ptr::null(),
            n_show: SW_HIDE,
            h_inst_app: 0,
            lp_id_list: std::ptr::null_mut(),
            lp_class: std::ptr::null(),
            hkey_class: 0,
            dw_hot_key: 0,
            h_monitor: 0,
            h_process: 0,
        }
    }
}

#[repr(C)]
pub struct OPENFILENAMEW {
    pub l_struct_size: DWORD,
    pub hwnd_owner: HWND,
    pub h_instance: HINSTANCE,
    pub lpstr_filter: *const u16,
    pub lpstr_custom_filter: *mut u16,
    pub n_max_cust_filter: DWORD,
    pub n_filter_index: DWORD,
    pub lpstr_file: *mut u16,
    pub n_max_file: DWORD,
    pub lpstr_file_title: *mut u16,
    pub n_max_file_title: DWORD,
    pub lpstr_initial_dir: *const u16,
    pub lpstr_title: *const u16,
    pub flags: DWORD,
    pub n_file_offset: u16,
    pub n_file_extension: u16,
    pub lpstr_def_ext: *const u16,
    pub l_cust_data: LPARAM,
    pub lpfn_hook: *const c_void,
    pub lp_template_name: *const u16,
    pub pv_reserved: *mut c_void,
    pub dw_reserved: DWORD,
    pub flags_ex: DWORD,
}

impl Default for OPENFILENAMEW {
    fn default() -> Self {
        Self {
            l_struct_size: std::mem::size_of::<Self>() as DWORD,
            hwnd_owner: 0,
            h_instance: 0,
            lpstr_filter: std::ptr::null(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: std::ptr::null_mut(),
            n_max_file: 0,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: std::ptr::null(),
            flags: 0,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(lp_module_name: *const u16) -> HINSTANCE;
    pub fn SetDefaultDllDirectories(directory_flags: DWORD) -> BOOL;
    pub fn LoadLibraryExW(
        lp_lib_file_name: *const u16,
        h_file: HANDLE,
        dw_flags: DWORD,
    ) -> HINSTANCE;
    pub fn GetProcAddress(h_module: HINSTANCE, lp_proc_name: *const i8) -> *const c_void;
    pub fn GlobalAlloc(u_flags: UINT, dw_bytes: usize) -> HGLOBAL;
    pub fn GlobalLock(h_mem: HGLOBAL) -> *mut c_void;
    pub fn GlobalUnlock(h_mem: HGLOBAL) -> BOOL;
    pub fn GlobalFree(h_mem: HGLOBAL) -> HGLOBAL;
    pub fn Beep(dw_freq: DWORD, dw_duration: DWORD) -> BOOL;
    pub fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: DWORD) -> DWORD;
    pub fn GetProcessId(process: HANDLE) -> DWORD;
    pub fn GetExitCodeProcess(h_process: HANDLE, lp_exit_code: *mut DWORD) -> BOOL;
    pub fn CloseHandle(h_object: HANDLE) -> BOOL;
    pub fn GetLastError() -> DWORD;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
    pub fn CreateWindowExW(
        dw_ex_style: DWORD,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: DWORD,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: *mut c_void,
    ) -> HWND;
    pub fn ShowWindow(h_wnd: HWND, n_cmd_show: i32) -> BOOL;
    pub fn UpdateWindow(h_wnd: HWND) -> BOOL;
    pub fn DestroyWindow(h_wnd: HWND) -> BOOL;
    pub fn DefWindowProcW(h_wnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub fn GetMessageW(
        lp_msg: *mut MSG,
        h_wnd: HWND,
        w_msg_filter_min: UINT,
        w_msg_filter_max: UINT,
    ) -> BOOL;
    pub fn TranslateMessage(lp_msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lp_msg: *const MSG) -> LRESULT;
    pub fn PostQuitMessage(n_exit_code: i32);
    pub fn IsDialogMessageW(h_dlg: HWND, lp_msg: *mut MSG) -> BOOL;
    pub fn SendMessageW(h_wnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub fn PostMessageW(h_wnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> BOOL;
    pub fn SetWindowTextW(h_wnd: HWND, lp_string: *const u16) -> BOOL;
    pub fn GetWindowTextLengthW(h_wnd: HWND) -> i32;
    pub fn GetWindowTextW(h_wnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
    pub fn MoveWindow(
        h_wnd: HWND,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        b_repaint: BOOL,
    ) -> BOOL;
    pub fn SetWindowPos(
        h_wnd: HWND,
        h_wnd_insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: UINT,
    ) -> BOOL;
    pub fn GetClientRect(h_wnd: HWND, lp_rect: *mut RECT) -> BOOL;
    pub fn GetWindowRect(h_wnd: HWND, lp_rect: *mut RECT) -> BOOL;
    pub fn EnableWindow(h_wnd: HWND, b_enable: BOOL) -> BOOL;
    pub fn IsWindow(h_wnd: HWND) -> BOOL;
    pub fn SetFocus(h_wnd: HWND) -> HWND;
    pub fn GetFocus() -> HWND;
    pub fn SetForegroundWindow(h_wnd: HWND) -> BOOL;
    pub fn IsZoomed(h_wnd: HWND) -> BOOL;
    pub fn MessageBoxW(
        h_wnd: HWND,
        lp_text: *const u16,
        lp_caption: *const u16,
        u_type: UINT,
    ) -> i32;
    pub fn MessageBeep(u_type: UINT) -> BOOL;
    pub fn LoadCursorW(h_instance: HINSTANCE, lp_cursor_name: *const u16) -> HCURSOR;
    pub fn LoadIconW(h_instance: HINSTANCE, lp_icon_name: *const u16) -> HICON;
    pub fn CreateMenu() -> HMENU;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(
        h_menu: HMENU,
        u_flags: UINT,
        u_id_new_item: usize,
        lp_new_item: *const u16,
    ) -> BOOL;
    pub fn SetMenu(h_wnd: HWND, h_menu: HMENU) -> BOOL;
    pub fn DestroyMenu(h_menu: HMENU) -> BOOL;
    pub fn CheckMenuItem(h_menu: HMENU, u_id_check_item: UINT, u_check: UINT) -> DWORD;
    pub fn EnableMenuItem(h_menu: HMENU, u_id_enable_item: UINT, u_enable: UINT) -> BOOL;
    pub fn TrackPopupMenu(
        h_menu: HMENU,
        u_flags: UINT,
        x: i32,
        y: i32,
        n_reserved: i32,
        h_wnd: HWND,
        prc_rect: *const RECT,
    ) -> BOOL;
    pub fn GetWindowLongPtrW(h_wnd: HWND, n_index: i32) -> isize;
    pub fn SetWindowLongPtrW(h_wnd: HWND, n_index: i32, dw_new_long: isize) -> isize;
    pub fn GetKeyState(n_virt_key: i32) -> i16;
    pub fn GetDpiForWindow(h_wnd: HWND) -> UINT;
    pub fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    pub fn AdjustWindowRectExForDpi(
        lp_rect: *mut RECT,
        dw_style: DWORD,
        b_menu: BOOL,
        dw_ex_style: DWORD,
        dpi: UINT,
    ) -> BOOL;
    pub fn SystemParametersInfoW(
        ui_action: UINT,
        ui_param: UINT,
        pv_param: *mut c_void,
        f_win_ini: UINT,
    ) -> BOOL;
    pub fn MonitorFromWindow(h_wnd: HWND, dw_flags: DWORD) -> HANDLE;
    pub fn GetMonitorInfoW(h_monitor: HANDLE, lpmi: *mut MONITORINFO) -> BOOL;
    pub fn GetSysColor(n_index: i32) -> COLORREF;
    pub fn GetSysColorBrush(n_index: i32) -> HBRUSH;
    pub fn GetDC(h_wnd: HWND) -> HDC;
    pub fn ReleaseDC(h_wnd: HWND, h_dc: HDC) -> i32;
    pub fn OpenClipboard(h_wnd_new_owner: HWND) -> BOOL;
    pub fn EmptyClipboard() -> BOOL;
    pub fn SetClipboardData(u_format: UINT, h_mem: HANDLE) -> HANDLE;
    pub fn CloseClipboard() -> BOOL;
    pub fn GetCursorPos(lp_point: *mut POINT) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateFontIndirectW(lplf: *const LOGFONTW) -> HFONT;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    pub fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    pub fn GetTextExtentPoint32W(hdc: HDC, lp_string: *const u16, c: i32, psizl: *mut SIZE)
    -> BOOL;
    pub fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub fn InitCommonControlsEx(picce: *const INITCOMMONCONTROLSEX) -> BOOL;
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub fn ShellExecuteW(
        hwnd: HWND,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> HINSTANCE;
    pub fn ShellExecuteExW(p_exec_info: *mut SHELLEXECUTEINFOW) -> BOOL;
    pub fn IsUserAnAdmin() -> BOOL;
}

#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: DWORD) -> i32;
    pub fn CoUninitialize();
}

#[link(name = "oleaut32")]
unsafe extern "system" {
    pub fn SysAllocStringLen(str_in: *const u16, ui: UINT) -> *mut u16;
    pub fn SysFreeString(bstr_string: *mut u16);
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    pub fn SetWindowTheme(
        hwnd: HWND,
        psz_sub_app_name: *const u16,
        psz_sub_id_list: *const u16,
    ) -> i32;
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    pub fn GetOpenFileNameW(arg1: *mut OPENFILENAMEW) -> BOOL;
    pub fn GetSaveFileNameW(arg1: *mut OPENFILENAMEW) -> BOOL;
}
