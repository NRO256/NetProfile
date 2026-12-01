//! 設定・プロファイル・スナップショットの永続化層。
//! レジストリ書き込みを行わず、実行フォルダ（書き込み不可時 `%LOCALAPPDATA%\NetProfile`）へ
//! `MoveFileExW` を用いて原子的に保存する。

pub mod app_config;
pub mod profile_store;

pub use app_config::AppConfig;
pub use profile_store::{ProfileStore, SnapshotStore, profile_from_adapter};

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn GetFileAttributesW(lp_file_name: *const u16) -> u32;
}

/// 実行ファイルのディレクトリを返す。
pub fn get_exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// 指定ディレクトリに書き込み可能かプローブファイルで検証する。
pub fn is_dir_writable(dir: &Path) -> bool {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(
        ".netprofile_probe_{}_{}.tmp",
        std::process::id(),
        seq
    ));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// データ保存ディレクトリとフォールバック有無を解決する。
/// 1) 実行フォルダが書き込み可能なら実行フォルダ（XCOPY・フォルダ削除アンインストール完結）
/// 2) 保護フォルダ（Program Files 等）なら `%LOCALAPPDATA%\NetProfile`
pub fn resolve_data_dir() -> (PathBuf, bool) {
    let exe_dir = get_exe_dir();
    if is_dir_writable(&exe_dir) {
        return (exe_dir, false);
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let fallback = PathBuf::from(local_app_data).join("NetProfile");
        let _ = fs::create_dir_all(&fallback);
        return (fallback, true);
    }
    (exe_dir, false)
}

/// パスがリパースポイント（シンボリックリンク・ジャンクション）か検査する。
#[cfg(windows)]
pub fn is_reparse_point(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: NUL 終端済みの有効な UTF-16 文字列ポインタを渡す。
    let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
pub fn is_reparse_point(_path: &Path) -> bool {
    false
}

/// 一時ファイル作成 → `sync_all` → `MoveFileExW` でファイルを原子的に書き換える。
pub fn atomic_write_file(dest: &Path, content: &[u8]) -> Result<(), String> {
    if is_reparse_point(dest) {
        return Err(
            "保存先がシンボリックリンクまたはリパースポイントのため書き込みを拒否しました。"
                .to_string(),
        );
    }
    let parent = dest
        .parent()
        .ok_or_else(|| "保存先の親ディレクトリを特定できません。".to_string())?;
    if is_reparse_point(parent) {
        return Err(
            "保存先ディレクトリがリパースポイントのため書き込みを拒否しました。".to_string(),
        );
    }
    fs::create_dir_all(parent)
        .map_err(|e| format!("保存先ディレクトリの作成に失敗しました: {e}"))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("netprofile");
    let tmp_path = parent.join(format!("{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> Result<(), String> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("一時ファイル作成に失敗しました: {e}"))?;
        f.write_all(content)
            .map_err(|e| format!("一時ファイル書き込みに失敗しました: {e}"))?;
        f.sync_all()
            .map_err(|e| format!("ディスク同期に失敗しました: {e}"))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let src_w: Vec<u16> = tmp_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dst_w: Vec<u16> = dest
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: 両引数は NUL 終端済みの有効な UTF-16 パス。
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("ファイルの原子的置換に失敗しました: {err}"));
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(&tmp_path, dest).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("ファイル置換に失敗しました: {e}")
        })?;
    }

    Ok(())
}

/// エラーログをデータディレクトリへ追記する。
pub fn write_error_log(message: &str) {
    let (dir, _) = resolve_data_dir();
    let path = dir.join("netprofile_error.log");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{message}");
    }
}
