//! Win32 API FFI 定数定義。

#![allow(clippy::upper_case_acronyms)]

use super::types::{DWORD, UINT};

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
pub const WM_DESTROY: UINT = 0x0002;
pub const WM_SIZE: UINT = 0x0005;
pub const WM_SETREDRAW: UINT = 0x000B;
pub const WM_CLOSE: UINT = 0x0010;
pub const WM_SYSCOLORCHANGE: UINT = 0x0015;
pub const WM_SETTINGCHANGE: UINT = 0x001A;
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
pub const CB_GETDROPPEDSTATE: UINT = 0x0157;

pub const EM_SETSEL: UINT = 0x00B1;
pub const EM_SETLIMITTEXT: UINT = 0x00C5;
pub const EM_SETCUEBANNER: UINT = 0x1501;

pub const DM_GETDEFID: UINT = 0x0400;
pub const DC_HASDEFID: usize = 0x534B;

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
pub const SW_RESTORE: i32 = 9;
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
pub const ERROR_ALREADY_EXISTS: DWORD = 183;
pub const ERROR_CANCELLED: DWORD = 1223;

#[allow(dead_code)]
pub const SND_SYNC: DWORD = 0x0000_0000;
pub const SND_ASYNC: DWORD = 0x0000_0001;
pub const SND_NODEFAULT: DWORD = 0x0000_0002;
pub const SND_MEMORY: DWORD = 0x0000_0004;

pub const OFN_OVERWRITEPROMPT: DWORD = 0x0000_0002;
pub const OFN_NOCHANGEDIR: DWORD = 0x0000_0008;
pub const OFN_PATHMUSTEXIST: DWORD = 0x0000_0800;
pub const OFN_FILEMUSTEXIST: DWORD = 0x0000_1000;
