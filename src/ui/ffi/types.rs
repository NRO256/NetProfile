//! Win32 API FFI 基本型エイリアスとウィンドウプロシージャ型定義。

#![allow(clippy::upper_case_acronyms)]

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
pub type HIMC = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type UINT = u32;
pub type DWORD = u32;
pub type BOOL = i32;
pub type ATOM = u16;
pub type COLORREF = u32;

pub type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;
pub type SUBCLASSPROC =
    Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM, usize, usize) -> LRESULT>;
