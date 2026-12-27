//! Win32 API FFI 外部関数宣言。

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;

use super::structs::{
    GUID, INITCOMMONCONTROLSEX, LOGFONTW, MONITORINFO, MSG, OPENFILENAMEW, PAINTSTRUCT, RECT,
    SHELLEXECUTEINFOW, SIZE, WINDOWPLACEMENT, WNDCLASSEXW,
};
use super::types::{
    ATOM, BOOL, COLORREF, DWORD, HANDLE, HBRUSH, HCURSOR, HDC, HFONT, HGDIOBJ, HGLOBAL, HICON,
    HIMC, HINSTANCE, HMENU, HWND, LPARAM, LRESULT, SUBCLASSPROC, UINT, WPARAM,
};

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
    pub fn CreateMutexW(
        lp_mutex_attributes: *mut c_void,
        b_initial_owner: BOOL,
        lp_name: *const u16,
    ) -> HANDLE;
    pub fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: DWORD) -> DWORD;
    pub fn GetProcessId(process: HANDLE) -> DWORD;
    pub fn GetExitCodeProcess(h_process: HANDLE, lp_exit_code: *mut DWORD) -> BOOL;
    pub fn CloseHandle(h_object: HANDLE) -> BOOL;
    pub fn GetLastError() -> DWORD;
    pub fn AttachConsole(dw_process_id: DWORD) -> BOOL;
    pub fn GetStdHandle(n_std_handle: DWORD) -> HANDLE;
    pub fn GetFileType(h_file: HANDLE) -> DWORD;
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
    pub fn InvalidateRect(h_wnd: HWND, lp_rect: *const RECT, b_erase: BOOL) -> BOOL;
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
    pub fn GetClassNameW(h_wnd: HWND, lp_class_name: *mut u16, n_max_count: i32) -> i32;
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
    pub fn GetWindowPlacement(h_wnd: HWND, lpwndpl: *mut WINDOWPLACEMENT) -> BOOL;
    pub fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> HWND;
    pub fn IsIconic(h_wnd: HWND) -> BOOL;
    pub fn EnableWindow(h_wnd: HWND, b_enable: BOOL) -> BOOL;
    pub fn IsWindow(h_wnd: HWND) -> BOOL;
    pub fn IsWindowEnabled(h_wnd: HWND) -> BOOL;
    pub fn IsWindowVisible(h_wnd: HWND) -> BOOL;
    pub fn IsChild(h_wnd_parent: HWND, h_wnd: HWND) -> BOOL;
    pub fn GetParent(h_wnd: HWND) -> HWND;
    pub fn GetNextDlgTabItem(h_dlg: HWND, h_ctl: HWND, b_previous: BOOL) -> HWND;
    pub fn SetFocus(h_wnd: HWND) -> HWND;
    pub fn GetFocus() -> HWND;
    pub fn SetForegroundWindow(h_wnd: HWND) -> BOOL;
    pub fn GetLastActivePopup(h_wnd: HWND) -> HWND;
    pub fn IsZoomed(h_wnd: HWND) -> BOOL;
    pub fn SetTimer(
        h_wnd: HWND,
        n_id_event: usize,
        u_elapse: UINT,
        lp_timer_func: *const c_void,
    ) -> usize;
    pub fn KillTimer(h_wnd: HWND, u_id_event: usize) -> BOOL;
    pub fn MessageBoxW(
        h_wnd: HWND,
        lp_text: *const u16,
        lp_caption: *const u16,
        u_type: UINT,
    ) -> i32;
    pub fn LoadCursorW(h_instance: HINSTANCE, lp_cursor_name: *const u16) -> HCURSOR;
    pub fn LoadIconW(h_instance: HINSTANCE, lp_icon_name: *const u16) -> HICON;
    pub fn LoadImageW(
        h_inst: HINSTANCE,
        name: *const u16,
        img_type: UINT,
        cx: i32,
        cy: i32,
        fu_load: UINT,
    ) -> HANDLE;
    pub fn GetSystemMetrics(n_index: i32) -> i32;
    pub fn FillRect(h_dc: HDC, lprc: *const RECT, hbr: HBRUSH) -> i32;
    pub fn DrawFocusRect(h_dc: HDC, lprc: *const RECT) -> BOOL;
    pub fn BeginPaint(h_wnd: HWND, lp_paint: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(h_wnd: HWND, lp_paint: *const PAINTSTRUCT) -> BOOL;
    pub fn DrawTextW(
        hdc: HDC,
        lpch_text: *const u16,
        cch_text: i32,
        lprc: *mut RECT,
        format: UINT,
    ) -> i32;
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
    pub fn MonitorFromRect(lprc: *const RECT, dw_flags: DWORD) -> HANDLE;
    pub fn GetMonitorInfoW(h_monitor: HANDLE, lpmi: *mut MONITORINFO) -> BOOL;
    pub fn ScreenToClient(h_wnd: HWND, lp_point: *mut super::structs::POINT) -> BOOL;
    pub fn ClientToScreen(h_wnd: HWND, lp_point: *mut super::structs::POINT) -> BOOL;
    pub fn EnumChildWindows(
        h_wnd_parent: HWND,
        lp_enum_func: Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>,
        l_param: LPARAM,
    ) -> BOOL;
    pub fn GetSysColor(n_index: i32) -> COLORREF;
    pub fn GetSysColorBrush(n_index: i32) -> HBRUSH;
    pub fn GetDC(h_wnd: HWND) -> HDC;
    pub fn ReleaseDC(h_wnd: HWND, h_dc: HDC) -> i32;
    pub fn OpenClipboard(h_wnd_new_owner: HWND) -> BOOL;
    pub fn EmptyClipboard() -> BOOL;
    pub fn SetClipboardData(u_format: UINT, h_mem: HANDLE) -> HANDLE;
    pub fn CloseClipboard() -> BOOL;
    pub fn GetCursorPos(lp_point: *mut super::structs::POINT) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateFontIndirectW(lplf: *const LOGFONTW) -> HFONT;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    pub fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    pub fn GetTextExtentPoint32W(hdc: HDC, lp_string: *const u16, c: i32, psizl: *mut SIZE)
    -> BOOL;
    pub fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    pub fn SetBkColor(hdc: HDC, color: COLORREF) -> COLORREF;
    pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub fn CreateSolidBrush(color: COLORREF) -> HBRUSH;
    pub fn CreatePen(i_style: i32, c_width: i32, color: COLORREF) -> HGDIOBJ;
    pub fn MoveToEx(hdc: HDC, x: i32, y: i32, lppt: *mut super::structs::POINT) -> BOOL;
    pub fn LineTo(hdc: HDC, x: i32, y: i32) -> BOOL;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    pub fn DwmSetWindowAttribute(
        hwnd: HWND,
        dw_attribute: DWORD,
        pv_attribute: *const c_void,
        cb_attribute: DWORD,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    pub fn RegGetValueW(
        hkey: isize,
        lp_sub_key: *const u16,
        lp_value: *const u16,
        dw_flags: DWORD,
        pdw_type: *mut DWORD,
        pv_data: *mut c_void,
        pcb_data: *mut DWORD,
    ) -> i32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub fn InitCommonControlsEx(picce: *const INITCOMMONCONTROLSEX) -> BOOL;
    pub fn SetWindowSubclass(
        h_wnd: HWND,
        pfn_subclass: SUBCLASSPROC,
        u_id_subclass: usize,
        dw_ref_data: usize,
    ) -> BOOL;
    pub fn RemoveWindowSubclass(
        h_wnd: HWND,
        pfn_subclass: SUBCLASSPROC,
        u_id_subclass: usize,
    ) -> BOOL;
    pub fn DefSubclassProc(h_wnd: HWND, u_msg: UINT, w_param: WPARAM, l_param: LPARAM) -> LRESULT;
}

#[link(name = "imm32")]
unsafe extern "system" {
    pub fn ImmGetContext(h_wnd: HWND) -> HIMC;
    pub fn ImmReleaseContext(h_wnd: HWND, h_imc: HIMC) -> BOOL;
    pub fn ImmGetCompositionStringW(
        h_imc: HIMC,
        dw_index: DWORD,
        lp_buf: *mut c_void,
        dw_buf_len: DWORD,
    ) -> i32;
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
    pub fn SHGetKnownFolderPath(
        rfid: *const GUID,
        dw_flags: DWORD,
        h_token: HANDLE,
        ppsz_path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: DWORD) -> i32;
    pub fn CoUninitialize();
    pub fn CoCreateInstance(
        rclsid: *const GUID,
        p_unk_outer: *mut c_void,
        dw_cls_context: DWORD,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> i32;
    pub fn CoTaskMemFree(pv: *mut c_void);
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

#[link(name = "winmm")]
unsafe extern "system" {
    pub fn PlaySoundW(psz_sound: *const u16, hmod: HINSTANCE, fdw_sound: DWORD) -> BOOL;
}
