//! Windows デスクトップ上への適用ショートカット（`.lnk`）作成ヘルパー（外部クレートゼロ COM FFI）。

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use netprofile_lib::cli::{build_cli_apply_args, sanitize_shortcut_filename};
use netprofile_lib::config::has_reparse_point_in_ancestors;
use netprofile_lib::model::{NetworkAdapterInfo, NetworkProfile};
use netprofile_lib::net::ipc::join_windows_args;
use netprofile_lib::validation::validate_local_file_path;

use super::super::ffi::{CoCreateInstance, CoTaskMemFree, GUID, SHGetKnownFolderPath};
use super::win32::to_wide;

const CLSCTX_INPROC_SERVER: u32 = 1;

// FOLDERID_Desktop {B4BFCC3A-DB2C-424C-B029-7FE99A87C641}
static FOLDERID_DESKTOP: GUID = GUID {
    data1: 0xB4BF_CC3A,
    data2: 0xDB2C,
    data3: 0x424C,
    data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
};

// CLSID_ShellLink {00021401-0000-0000-C000-000000000046}
static CLSID_SHELL_LINK: GUID = GUID {
    data1: 0x0002_1401,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

// IID_IShellLinkW {000214F9-0000-0000-C000-000000000046}
static IID_ISHELL_LINK_W: GUID = GUID {
    data1: 0x0002_14F9,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

// IID_IPersistFile {0000010B-0000-0000-C000-000000000046}
static IID_IPERSIST_FILE: GUID = GUID {
    data1: 0x0000_010B,
    data2: 0x0000,
    data3: 0x0000,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

// Windows SDK 10.0.26100.0 `shobjidl_core.h` 検証済み IShellLinkWVtbl レイアウト（index 0..20）
#[repr(C)]
struct IShellLinkWVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_path: *const c_void,
    get_id_list: *const c_void,
    set_id_list: *const c_void,
    get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_working_directory: *const c_void,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_arguments: *const c_void,
    set_arguments: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_hotkey: *const c_void,
    set_hotkey: *const c_void,
    get_show_cmd: *const c_void,
    set_show_cmd: *const c_void,
    get_icon_location: *const c_void,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    set_relative_path: *const c_void,
    resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
}

// Windows SDK 10.0.26100.0 `objidl.h` 検証済み IPersistFileVtbl レイアウト（index 0..8）
#[repr(C)]
struct IPersistFileVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_class_id: *const c_void,
    is_dirty: *const c_void,
    load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    save_completed: *const c_void,
    get_cur_file: *const c_void,
}

struct ComPtr(*mut c_void);

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: COM IUnknown vtable の先頭 3 番目 (index 2) は常に Release。
            unsafe {
                let vtbl = *(self.0 as *const *const IUnknownReleaseVtbl);
                ((*vtbl).release)(self.0);
            }
        }
    }
}

#[repr(C)]
struct IUnknownReleaseVtbl {
    _query_interface: *const c_void,
    _add_ref: *const c_void,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// 現在のユーザーのデスクトップフォルダを取得する。
pub fn get_desktop_dir() -> Result<PathBuf, String> {
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: FOLDERID_Desktop の有効な GUID を渡し、返却された CoTaskMem 文字列を解放する。
    let hr = unsafe { SHGetKnownFolderPath(&raw const FOLDERID_DESKTOP, 0, 0, &raw mut raw) };
    if hr < 0 || raw.is_null() {
        return Err(format!(
            "デスクトップフォルダの取得に失敗しました (HRESULT: 0x{hr:08X})。"
        ));
    }
    let mut len = 0usize;
    // SAFETY: OS が返す NUL 終端 UTF-16 文字列長を走査する。
    unsafe {
        while *raw.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw, len);
        let path = PathBuf::from(String::from_utf16_lossy(slice));
        CoTaskMemFree(raw.cast::<c_void>());
        Ok(path)
    }
}

/// 指定プロファイル向けのデスクトップショートカット保存先パスを解決する。
pub fn resolve_desktop_shortcut_path(profile_name: &str) -> Result<PathBuf, String> {
    let desktop = get_desktop_dir()?;
    Ok(desktop.join(sanitize_shortcut_filename(profile_name)))
}

/// Windows ショートカットファイル（`.lnk`）を書き出す。
pub fn write_windows_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    args: &str,
    working_dir: &Path,
    description: &str,
) -> Result<(), String> {
    validate_local_file_path(lnk_path).map_err(|e| e.message)?;
    if has_reparse_point_in_ancestors(lnk_path) {
        return Err(
            "ショートカット保存先にシンボリックリンク／リパースポイントが含まれているため中止しました。"
                .to_string(),
        );
    }

    let mut shell_link_raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: CoInitializeEx(STA) 済みスレッドで CLSID_ShellLink / IID_IShellLinkW を生成する。
    let hr = unsafe {
        CoCreateInstance(
            &raw const CLSID_SHELL_LINK,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &raw const IID_ISHELL_LINK_W,
            &raw mut shell_link_raw,
        )
    };
    if hr < 0 || shell_link_raw.is_null() {
        return Err(format!(
            "ショートカット作成オブジェクトの初期化に失敗しました (HRESULT: 0x{hr:08X})。"
        ));
    }
    let shell_link = ComPtr(shell_link_raw);

    let exe_w = to_wide(&target_exe.to_string_lossy());
    let args_w = to_wide(args);
    let dir_w = to_wide(&working_dir.to_string_lossy());
    let desc_w = to_wide(description);
    let lnk_w = to_wide(&lnk_path.to_string_lossy());

    // SAFETY: 検証済み IShellLinkWVtbl / IPersistFileVtbl 関数ポインタを呼び出す。
    unsafe {
        let sl_vtbl = *(shell_link.0 as *const *const IShellLinkWVtbl);
        check_hr(
            ((*sl_vtbl).set_path)(shell_link.0, exe_w.as_ptr()),
            "SetPath",
        )?;
        check_hr(
            ((*sl_vtbl).set_arguments)(shell_link.0, args_w.as_ptr()),
            "SetArguments",
        )?;
        check_hr(
            ((*sl_vtbl).set_working_directory)(shell_link.0, dir_w.as_ptr()),
            "SetWorkingDirectory",
        )?;
        check_hr(
            ((*sl_vtbl).set_description)(shell_link.0, desc_w.as_ptr()),
            "SetDescription",
        )?;
        check_hr(
            ((*sl_vtbl).set_icon_location)(shell_link.0, exe_w.as_ptr(), 0),
            "SetIconLocation",
        )?;

        let mut persist_raw: *mut c_void = std::ptr::null_mut();
        check_hr(
            ((*sl_vtbl).query_interface)(
                shell_link.0,
                &raw const IID_IPERSIST_FILE,
                &raw mut persist_raw,
            ),
            "QueryInterface(IPersistFile)",
        )?;
        let persist = ComPtr(persist_raw);
        let pf_vtbl = *(persist.0 as *const *const IPersistFileVtbl);
        check_hr(((*pf_vtbl).save)(persist.0, lnk_w.as_ptr(), 1), "Save")?;
    }

    Ok(())
}

/// プロファイル直接適用用のショートカットをデスクトップへ作成する。
pub fn create_desktop_apply_shortcut(
    exe_path: &Path,
    profile: &NetworkProfile,
    fallback_adapter: Option<&NetworkAdapterInfo>,
) -> Result<PathBuf, String> {
    let lnk_path = resolve_desktop_shortcut_path(&profile.name)?;
    let args = join_windows_args(&build_cli_apply_args(profile, fallback_adapter, true, true));
    let work_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    let desc = format!("NetProfile プロファイル「{}」を適用", profile.name);
    write_windows_shortcut(&lnk_path, exe_path, &args, work_dir, &desc)?;
    Ok(lnk_path)
}

fn check_hr(hr: i32, op: &str) -> Result<(), String> {
    if hr < 0 {
        Err(format!(
            "ショートカット作成 ({op}) に失敗しました (HRESULT: 0x{hr:08X})。"
        ))
    } else {
        Ok(())
    }
}
