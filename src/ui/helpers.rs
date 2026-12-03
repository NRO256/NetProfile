//! Win32 UI 共通ヘルパー（UTF-16 変換・DPI 計算・クリップボード・音声通知・UAC ワーカー起動）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use netprofile_lib::config::get_exe_dir;
use netprofile_lib::model::{ApplyReport, ApplyStepProgress};
use netprofile_lib::net::ipc::{NamedPipeServer, generate_pipe_name, join_windows_args};

use super::ffi::{
    Beep, CF_UNICODETEXT, CloseClipboard, CloseHandle, ERROR_CANCELLED, EmptyClipboard,
    GMEM_MOVEABLE, GetDC, GetDpiForWindow, GetExitCodeProcess, GetLastError, GetOpenFileNameW,
    GetProcessId, GetSaveFileNameW, GetTextExtentPoint32W, GetWindowTextLengthW, GetWindowTextW,
    GlobalAlloc, GlobalFree, GlobalLock, GlobalUnlock, HFONT, HWND, IsUserAnAdmin, MB_DEFBUTTON2,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MessageBeep, MessageBoxW,
    OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    OpenClipboard, ReleaseDC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SIZE, SW_HIDE,
    SW_SHOWNORMAL, SelectObject, SetClipboardData, SetWindowTextW, ShellExecuteExW, ShellExecuteW,
    UINT, WAIT_OBJECT_0, WAIT_TIMEOUT, WaitForSingleObject,
};

static SOUND_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_sound_enabled(enabled: bool) {
    SOUND_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_sound_enabled() -> bool {
    SOUND_ENABLED.load(Ordering::Relaxed)
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn scale_dpi(px_at_96: i32, dpi: u32) -> i32 {
    let d = if dpi == 0 { 96 } else { dpi } as i64;
    ((px_at_96 as i64 * d + 48) / 96) as i32
}

pub fn get_window_dpi(hwnd: HWND) -> u32 {
    if hwnd == 0 {
        return 96;
    }
    // SAFETY: 有効な HWND の DPI を取得する。
    let d = unsafe { GetDpiForWindow(hwnd) };
    if d == 0 { 96 } else { d }
}

pub fn is_elevated_admin() -> bool {
    // SAFETY: Win32 shell32 管理者判定。
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn set_window_text(hwnd: HWND, text: &str) {
    if hwnd == 0 {
        return;
    }
    let w = to_wide(text);
    // SAFETY: NUL 終端 UTF-16 文字列を渡す。
    unsafe {
        SetWindowTextW(hwnd, w.as_ptr());
    }
}

pub fn get_window_text(hwnd: HWND) -> String {
    if hwnd == 0 {
        return String::new();
    }
    // SAFETY: テキスト長を取得して読み出す。
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let written = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if written <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

pub fn measure_text_width(hwnd: HWND, font: HFONT, text: &str) -> i32 {
    if hwnd == 0 {
        return 80;
    }
    let u16s: Vec<u16> = text.encode_utf16().collect();
    if u16s.is_empty() {
        return 20;
    }
    // SAFETY: DC を取得し旧フォントを必ず復元してから解放する。
    unsafe {
        let hdc = GetDC(hwnd);
        if hdc == 0 {
            return 80;
        }
        let old = if font != 0 {
            SelectObject(hdc, font)
        } else {
            0
        };
        let mut sz = SIZE::default();
        let ok = GetTextExtentPoint32W(hdc, u16s.as_ptr(), u16s.len() as i32, &raw mut sz);
        if old != 0 {
            SelectObject(hdc, old);
        }
        ReleaseDC(hwnd, hdc);
        if ok != 0 { sz.cx } else { 80 }
    }
}

pub fn show_message_box(hwnd: HWND, title: &str, body: &str, flags: UINT) -> i32 {
    let t = to_wide(title);
    let b = to_wide(body);
    // SAFETY: NUL 終端 UTF-16 文字列を渡す。
    unsafe { MessageBoxW(hwnd, b.as_ptr(), t.as_ptr(), flags) }
}

pub fn ask_confirm_default_no(hwnd: HWND, title: &str, body: &str) -> bool {
    show_message_box(
        hwnd,
        title,
        body,
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == super::ffi::IDYES
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: Win32 クリップボード標準手順。EmptyClipboard 失敗時はメモリ解放して中断。
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return false;
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem == 0 {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast::<u8>(), byte_len);
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem) == 0 {
            GlobalFree(hmem);
            CloseClipboard();
            return false;
        }
        CloseClipboard();
        true
    }
}

pub fn play_sound_success() {
    if !is_sound_enabled() {
        return;
    }
    std::thread::spawn(|| unsafe {
        MessageBeep(MB_ICONINFORMATION);
        Beep(880, 90);
        Beep(1318, 120);
    });
}

pub fn play_sound_error() {
    if !is_sound_enabled() {
        return;
    }
    std::thread::spawn(|| unsafe {
        MessageBeep(MB_ICONERROR);
        Beep(440, 140);
        Beep(330, 180);
    });
}

pub fn open_with_shell(hwnd: HWND, target: &str) {
    let op = to_wide("open");
    let f = to_wide(target);
    // SAFETY: 検証済みローカルフォルダパスまたは固定 HTTPS URL を開く。
    unsafe {
        ShellExecuteW(
            hwnd,
            op.as_ptr(),
            f.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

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

/// 特権ワーカー実行結果。
pub enum WorkerLaunchOutcome {
    CancelledByUac,
    Completed(ApplyReport),
    Failed(String),
}

/// `netprofile-apply.exe` を絶対パスから UAC 昇格起動し、
/// 厳格 DACL＋PID 検証付き名前付きパイプ経由で進捗と結果を受信する。
pub fn run_privileged_worker<F>(
    hwnd_owner: HWND,
    mut args_without_pipe: Vec<String>,
    on_progress: F,
) -> WorkerLaunchOutcome
where
    F: FnMut(ApplyStepProgress) + Send + 'static,
{
    let worker_exe = get_exe_dir().join("netprofile-apply.exe");
    if !worker_exe.is_file() {
        return WorkerLaunchOutcome::Failed(format!(
            "特権適用ワーカーが見つかりません: {}",
            worker_exe.display()
        ));
    }

    let pipe_name = generate_pipe_name();
    let server = match NamedPipeServer::create(&pipe_name) {
        Ok(s) => s,
        Err(e) => return WorkerLaunchOutcome::Failed(e.message),
    };

    args_without_pipe.push("--pipe".to_string());
    args_without_pipe.push(pipe_name);
    let params = join_windows_args(&args_without_pipe);

    let verb = to_wide("runas");
    let file_w = to_wide(&worker_exe.to_string_lossy());
    let params_w = to_wide(&params);
    let dir_w = to_wide(
        worker_exe
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_string_lossy()
            .as_ref(),
    );

    let mut sei = SHELLEXECUTEINFOW {
        f_mask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: hwnd_owner,
        lp_verb: verb.as_ptr(),
        lp_file: file_w.as_ptr(),
        lp_parameters: params_w.as_ptr(),
        lp_directory: dir_w.as_ptr(),
        n_show: SW_HIDE,
        ..Default::default()
    };

    // SAFETY: 同一フォルダ絶対パスの netprofile-apply.exe を runas 起動する。
    let ok = unsafe { ShellExecuteExW(&raw mut sei) };
    if ok == 0 {
        // SAFETY: 直前の Win32 エラーコードを取得。
        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            return WorkerLaunchOutcome::CancelledByUac;
        }
        return WorkerLaunchOutcome::Failed(format!(
            "特権ワーカーの起動に失敗しました (Win32 エラー: {err})"
        ));
    }

    let h_proc = sei.h_process;
    if h_proc == 0 {
        return WorkerLaunchOutcome::Failed(
            "特権ワーカーのプロセスハンドルを取得できなかったため処理を中止しました。".into(),
        );
    }
    // SAFETY: 子プロセス PID を取得してパイプ接続元を厳密検証する（失敗時はフェイルクローズド）。
    let child_pid = unsafe { GetProcessId(h_proc) };
    if child_pid == 0 {
        // SAFETY: プロセスハンドル解放。
        unsafe {
            CloseHandle(h_proc);
        }
        return WorkerLaunchOutcome::Failed(
            "特権ワーカーの PID を特定できないためセキュリティ保護により中止しました。".into(),
        );
    }

    let cancel_token = server.cancel_token();
    let (res_tx, res_rx) = std::sync::mpsc::channel();
    let reader_handle = std::thread::spawn(move || {
        let res = server.accept_and_read(Some(child_pid), on_progress);
        let _ = res_tx.send(res);
    });

    // 仕様書 §6.1: 親待機上限 180 秒
    let mut exit_code: u32 = 1;
    let mut timed_out = false;
    // SAFETY: 有効なプロセスハンドルを最大 180 秒待機する。
    let wait_rc = unsafe { WaitForSingleObject(h_proc, 180_000) };
    if wait_rc == WAIT_OBJECT_0 {
        // SAFETY: 終了コードを取得。
        unsafe {
            GetExitCodeProcess(h_proc, &raw mut exit_code);
        }
    } else if wait_rc == WAIT_TIMEOUT {
        timed_out = true;
    }
    // SAFETY: プロセスハンドル解放。
    unsafe {
        CloseHandle(h_proc);
    }

    if timed_out {
        cancel_token.cancel_all();
        let _ = reader_handle.join();
        return WorkerLaunchOutcome::Failed(
            "特権適用ワーカーがタイムアウトしました (180秒)。ネットワーク状態を再読込して確認してください。"
                .to_string(),
        );
    }

    // 子プロセス終了済みの場合、未接続 ConnectNamedPipe のみ即座にキャンセルし、既接続の読み切りは短時間待機する
    cancel_token.cancel_connect();
    let recv_res = match res_rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(res) => Ok(res),
        Err(_) => {
            cancel_token.cancel_all();
            Err(())
        }
    };
    let join_res = reader_handle.join();

    match (recv_res, join_res) {
        (Ok(Ok(report)), Ok(())) => WorkerLaunchOutcome::Completed(report),
        (Ok(Err(e)), Ok(())) => {
            if exit_code == 0 {
                WorkerLaunchOutcome::Completed(ApplyReport {
                    success: true,
                    rolled_back: false,
                    summary: "ネットワーク設定の適用が完了しました。".to_string(),
                    details: vec![e.message],
                    snapshot_ini: None,
                })
            } else {
                WorkerLaunchOutcome::Failed(format!(
                    "特権ワーカーが異常終了しました (終了コード: {exit_code}) / {}",
                    e.message
                ))
            }
        }
        (Err(()), _) => WorkerLaunchOutcome::Failed(format!(
            "特権ワーカー終了後、進捗パイプの完了待機がタイムアウトしました (終了コード: {exit_code})"
        )),
        (_, Err(_)) => {
            WorkerLaunchOutcome::Failed("進捗受信スレッドでエラーが発生しました。".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale_dpi() {
        assert_eq!(scale_dpi(100, 96), 100);
        assert_eq!(scale_dpi(100, 144), 150);
        assert_eq!(scale_dpi(100, 192), 200);
    }
}
