//! INI ファイル選択コモンダイアログ（`OFN_NOCHANGEDIR` 徹底）。

use std::path::PathBuf;

use super::super::ffi::{
    GetOpenFileNameW, GetSaveFileNameW, HWND, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use super::win32::to_wide;

pub fn browse_open_ini_file(hwnd: HWND, title: &str) -> Option<PathBuf> {
    let mut buf = vec![0u16; 4096];
    let filter = to_wide("INI ファイル (*.ini)\0*.ini\0すべてのファイル (*.*)\0*.*\0");
    let title_w = to_wide(title);
    let mut ofn = OPENFILENAMEW {
        hwnd_owner: hwnd,
        lpstr_filter: filter.as_ptr(),
        lpstr_file: buf.as_mut_ptr(),
        n_max_file: buf.len() as u32,
        lpstr_title: title_w.as_ptr(),
        flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: 構造体サイズ設定済みの OPENFILENAMEW を渡す。
    let ok = unsafe { GetOpenFileNameW(&raw mut ofn) };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

pub fn browse_save_ini_file(hwnd: HWND, title: &str, default_name: &str) -> Option<PathBuf> {
    let mut buf = vec![0u16; 4096];
    for (dst, src) in buf.iter_mut().zip(default_name.encode_utf16()) {
        *dst = src;
    }
    let filter = to_wide("INI ファイル (*.ini)\0*.ini\0すべてのファイル (*.*)\0*.*\0");
    let title_w = to_wide(title);
    let def_ext = to_wide("ini");
    let mut ofn = OPENFILENAMEW {
        hwnd_owner: hwnd,
        lpstr_filter: filter.as_ptr(),
        lpstr_file: buf.as_mut_ptr(),
        n_max_file: buf.len() as u32,
        lpstr_title: title_w.as_ptr(),
        lpstr_def_ext: def_ext.as_ptr(),
        flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: 構造体サイズ設定済みの OPENFILENAMEW を渡す。
    let ok = unsafe { GetSaveFileNameW(&raw mut ofn) };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}
