//! 設定・プロファイル・スナップショットの永続化層。
//! レジストリ書き込みを行わず、実行フォルダ（書き込み不可時 `%LOCALAPPDATA%\NetProfile`）へ
//! `MoveFileExW` を用いて原子的に保存する。

pub mod app_config;
mod ini;
pub mod profile_store;
pub mod snapshot_store;

pub use app_config::AppConfig;
pub use profile_store::{ProfileStore, profile_from_adapter};
pub use snapshot_store::{RestoreSnapshotChoice, SnapshotHistory, SnapshotStore};

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;
const MOVE_RETRY_MAX_ATTEMPTS: usize = 3;
const MOVE_RETRY_DELAY_MS: u64 = 20;
const ERROR_LOG_MAX_BYTES: u64 = 256 * 1024;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static CACHED_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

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

/// 対象パスおよび存在するすべての親ディレクトリにリパースポイントが含まれていないか検証する。
pub fn has_reparse_point_in_ancestors(path: &Path) -> bool {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.as_os_str().is_empty() {
            break;
        }
        if is_reparse_point(p) {
            return true;
        }
        cur = p.parent();
    }
    false
}

/// 解決済みデータディレクトリをキャッシュ付きで返す（ログ出力ごとのディスクプローブ抑止用）。
pub fn resolve_data_dir_cached() -> &'static Path {
    CACHED_DATA_DIR
        .get_or_init(|| resolve_data_dir().0)
        .as_path()
}

fn is_retryable_move_error(raw_os_error: Option<i32>) -> bool {
    matches!(
        raw_os_error,
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_ACCESS_DENIED)
    )
}

fn retry_on_sharing_violation<F>(
    max_attempts: usize,
    delay: Duration,
    mut op: F,
) -> Result<(), std::io::Error>
where
    F: FnMut() -> Result<(), std::io::Error>,
{
    let attempts = max_attempts.max(1);
    for attempt in 0..attempts {
        match op() {
            Ok(()) => return Ok(()),
            Err(err) => {
                if attempt + 1 < attempts && is_retryable_move_error(err.raw_os_error()) {
                    if !delay.is_zero() {
                        std::thread::sleep(delay);
                    }
                    continue;
                }
                return Err(err);
            }
        }
    }
    unreachable!()
}

fn move_file_replace(src: &Path, dst: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let src_w: Vec<u16> = src
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dst_w: Vec<u16> = dst
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        retry_on_sharing_violation(
            MOVE_RETRY_MAX_ATTEMPTS,
            Duration::from_millis(MOVE_RETRY_DELAY_MS),
            || {
                // SAFETY: 両引数は NUL 終端済みの有効な UTF-16 パス。
                let ok = unsafe {
                    MoveFileExW(
                        src_w.as_ptr(),
                        dst_w.as_ptr(),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                };
                if ok != 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            },
        )
        .map_err(|err| format!("ファイルの原子的置換に失敗しました: {err}"))?;
    }
    #[cfg(not(windows))]
    {
        fs::rename(src, dst).map_err(|e| format!("ファイル置換に失敗しました: {e}"))?;
    }
    Ok(())
}

/// 一時ファイル作成 → `sync_all` → `MoveFileExW` でファイルを原子的に書き換える。
pub fn atomic_write_file(dest: &Path, content: &[u8]) -> Result<(), String> {
    if has_reparse_point_in_ancestors(dest) {
        return Err(
            "保存先または親ディレクトリにシンボリックリンク／リパースポイントが含まれているため書き込みを拒否しました。"
                .to_string(),
        );
    }
    let parent = dest
        .parent()
        .ok_or_else(|| "保存先の親ディレクトリを特定できません。".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("保存先ディレクトリの作成に失敗しました: {e}"))?;
    if has_reparse_point_in_ancestors(parent) {
        return Err(
            "保存先ディレクトリがリパースポイントのため書き込みを拒否しました。".to_string(),
        );
    }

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

    if let Err(err) = move_file_replace(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// エラーログをデータディレクトリへ追記する（リパースポイント非追従・キャッシュ済パス使用・256KiBローテーション）。
/// データディレクトリへ書き込めない場合は `std::env::temp_dir()` へフォールバックする。
pub fn write_error_log(message: &str) {
    let dir = resolve_data_dir_cached();
    if !write_error_log_to_dir(dir, message, ERROR_LOG_MAX_BYTES) {
        let temp = std::env::temp_dir();
        if temp != dir {
            let _ = write_error_log_to_dir(&temp, message, ERROR_LOG_MAX_BYTES);
        }
    }
}

fn write_error_log_to_dir(dir: &Path, message: &str, max_bytes: u64) -> bool {
    let path = dir.join("netprofile_error.log");
    if has_reparse_point_in_ancestors(&path) {
        return false;
    }
    if let Ok(meta) = fs::symlink_metadata(&path)
        && meta.len() > max_bytes
    {
        let bak = dir.join("netprofile_error.log.bak");
        if has_reparse_point_in_ancestors(&bak) {
            return false;
        }
        if move_file_replace(&path, &bak).is_err() {
            return false;
        }
    }
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    if let Ok(mut f) = opts.open(&path) {
        let ts = crate::net::applier::format_current_local_timestamp();
        return writeln!(f, "[{ts}] {message}").is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_error_log_adds_timestamp_and_rotates_to_bak() {
        let dir = std::env::temp_dir().join(format!("netprofile_errlog_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        write_error_log_to_dir(&dir, "first error message", 32);
        let log_path = dir.join("netprofile_error.log");
        let content1 = fs::read_to_string(&log_path).unwrap();
        assert!(content1.starts_with('['));
        assert!(content1.contains("] first error message"));
        assert!(!dir.join("netprofile_error.log.bak").exists());

        // 32バイト超過後の追記で .bak へローテーションされること
        write_error_log_to_dir(&dir, "second error message", 32);
        let bak_content = fs::read_to_string(dir.join("netprofile_error.log.bak")).unwrap();
        assert!(bak_content.contains("first error message"));
        let content2 = fs::read_to_string(&log_path).unwrap();
        assert!(content2.contains("second error message"));
        assert!(!content2.contains("first error message"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_retry_on_sharing_violation_retries_up_to_limit() {
        let mut calls = 0usize;
        let ok_res = retry_on_sharing_violation(3, Duration::ZERO, || {
            calls += 1;
            if calls < 3 {
                Err(std::io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION))
            } else {
                Ok(())
            }
        });
        assert!(ok_res.is_ok());
        assert_eq!(calls, 3);

        // 非リトライエラー（例: ERROR_FILE_NOT_FOUND = 2）は 1 回で即時終了
        let mut non_retry_calls = 0usize;
        let non_retry_res = retry_on_sharing_violation(3, Duration::ZERO, || {
            non_retry_calls += 1;
            Err(std::io::Error::from_raw_os_error(2))
        });
        assert!(non_retry_res.is_err());
        assert_eq!(non_retry_calls, 1);

        // 上限超過時は失敗を返す
        let mut exhaust_calls = 0usize;
        let exhaust_res = retry_on_sharing_violation(3, Duration::ZERO, || {
            exhaust_calls += 1;
            Err(std::io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION))
        });
        assert!(exhaust_res.is_err());
        assert_eq!(exhaust_calls, 3);
    }

    #[test]
    fn test_write_error_log_to_dir_returns_false_for_missing_dir() {
        let missing = std::env::temp_dir().join(format!(
            "netprofile_missing_dir_{}\\nested",
            std::process::id()
        ));
        assert!(!write_error_log_to_dir(&missing, "cannot write", 256));
    }
}
