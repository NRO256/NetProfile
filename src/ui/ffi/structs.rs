//! Win32 API FFI 構造体定義（`#[repr(C)]`）。

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;

use super::constants::SW_HIDE;
use super::types::{
    DWORD, HANDLE, HBRUSH, HCURSOR, HDC, HICON, HINSTANCE, HWND, LPARAM, UINT, WNDPROC, WPARAM,
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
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
#[derive(Default)]
pub struct WINDOWPLACEMENT {
    pub length: UINT,
    pub flags: UINT,
    pub show_cmd: UINT,
    pub pt_min_position: POINT,
    pub pt_max_position: POINT,
    pub rc_normal_position: RECT,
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
#[derive(Default)]
pub struct NMITEMACTIVATE {
    pub hdr: NMHDR,
    pub i_item: i32,
    pub i_sub_item: i32,
    pub u_new_state: UINT,
    pub u_old_state: UINT,
    pub u_changed: UINT,
    pub pt_action: POINT,
    pub l_param: LPARAM,
    pub u_key_flags: UINT,
}

#[repr(C)]
#[derive(Default)]
pub struct NMCUSTOMDRAW {
    pub hdr: NMHDR,
    pub dw_draw_stage: DWORD,
    pub hdc: HDC,
    pub rc: RECT,
    pub dw_item_spec: usize,
    pub u_item_state: UINT,
    pub l_item_lparam: LPARAM,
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
pub struct TCITEMW {
    pub mask: UINT,
    pub dw_state: DWORD,
    pub dw_state_mask: DWORD,
    pub psz_text: *mut u16,
    pub cch_text_max: i32,
    pub i_image: i32,
    pub l_param: LPARAM,
}

impl Default for TCITEMW {
    fn default() -> Self {
        Self {
            mask: 0,
            dw_state: 0,
            dw_state_mask: 0,
            psz_text: std::ptr::null_mut(),
            cch_text_max: 0,
            i_image: -1,
            l_param: 0,
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub f_erase: i32,
    pub rc_paint: RECT,
    pub f_restore: i32,
    pub f_inc_update: i32,
    pub rgb_reserved: [u8; 32],
}

#[repr(C)]
pub struct NMLVDISPINFOW {
    pub hdr: NMHDR,
    pub item: LVITEMW,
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

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn test_nmlistview_x64_layout() {
        assert_eq!(size_of::<NMLISTVIEW>(), 64);
        assert_eq!(offset_of!(NMLISTVIEW, i_item), 24);
        assert_eq!(offset_of!(NMLISTVIEW, u_new_state), 32);
        assert_eq!(offset_of!(NMLISTVIEW, u_old_state), 36);
        assert_eq!(offset_of!(NMLISTVIEW, u_changed), 40);
        assert_eq!(offset_of!(NMLISTVIEW, pt_action), 44);
        assert_eq!(offset_of!(NMLISTVIEW, l_param), 56);
    }

    #[test]
    fn test_nmitemactivate_x64_layout() {
        assert_eq!(size_of::<NMITEMACTIVATE>(), 72);
        assert_eq!(offset_of!(NMITEMACTIVATE, i_item), 24);
        assert_eq!(offset_of!(NMITEMACTIVATE, i_sub_item), 28);
        assert_eq!(offset_of!(NMITEMACTIVATE, u_new_state), 32);
        assert_eq!(offset_of!(NMITEMACTIVATE, u_old_state), 36);
        assert_eq!(offset_of!(NMITEMACTIVATE, u_changed), 40);
        assert_eq!(offset_of!(NMITEMACTIVATE, pt_action), 44);
        assert_eq!(offset_of!(NMITEMACTIVATE, l_param), 56);
        assert_eq!(offset_of!(NMITEMACTIVATE, u_key_flags), 64);
    }

    #[test]
    fn test_windowplacement_x64_layout() {
        assert_eq!(size_of::<WINDOWPLACEMENT>(), 44);
        assert_eq!(offset_of!(WINDOWPLACEMENT, show_cmd), 8);
        assert_eq!(offset_of!(WINDOWPLACEMENT, rc_normal_position), 28);
    }

    #[test]
    fn test_nmcustomdraw_x64_layout() {
        assert_eq!(size_of::<NMCUSTOMDRAW>(), 80);
        assert_eq!(offset_of!(NMCUSTOMDRAW, dw_draw_stage), 24);
        assert_eq!(offset_of!(NMCUSTOMDRAW, hdc), 32);
        assert_eq!(offset_of!(NMCUSTOMDRAW, rc), 40);
        assert_eq!(offset_of!(NMCUSTOMDRAW, dw_item_spec), 56);
    }

    #[test]
    fn test_guid_size() {
        assert_eq!(size_of::<GUID>(), 16);
    }

    #[test]
    fn test_tcitemw_and_paintstruct_x64_layout() {
        assert_eq!(size_of::<TCITEMW>(), 40);
        assert_eq!(offset_of!(TCITEMW, psz_text), 16);
        assert_eq!(offset_of!(TCITEMW, cch_text_max), 24);
        assert_eq!(size_of::<PAINTSTRUCT>(), 72);
        assert_eq!(offset_of!(PAINTSTRUCT, rc_paint), 12);
    }
}
