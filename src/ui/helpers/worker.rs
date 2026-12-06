//! 特権適用ワーカー (`netprofile-apply.exe`) の UAC 昇格起動およびパイプ回収制御。

use std::path::Path;

use netprofile_lib::config::get_exe_dir;
use netprofile_lib::model::{ApplyReport, ApplyStepProgress};
use netprofile_lib::net::ipc::{NamedPipeServer, generate_pipe_name, join_windows_args};

use super::super::ffi::{
    CloseHandle, ERROR_CANCELLED, GetExitCodeProcess, GetLastError, GetProcessId, HANDLE, HWND,
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SW_HIDE, ShellExecuteExW, WAIT_OBJECT_0,
    WAIT_TIMEOUT, WaitForSingleObject,
};
use super::win32::to_wide;

struct ProcessHandleGuard(HANDLE);

impl Drop for ProcessHandleGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: ShellExecuteExW で取得した有効なプロセスハンドルを確実に閉じる。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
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

    if sei.h_process == 0 {
        return WorkerLaunchOutcome::Failed(
            "特権ワーカーのプロセスハンドルを取得できなかったため処理を中止しました。".into(),
        );
    }
    let proc_guard = ProcessHandleGuard(sei.h_process);
    // SAFETY: 子プロセス PID を取得してパイプ接続元を厳密検証する（失敗時はフェイルクローズド）。
    let child_pid = unsafe { GetProcessId(proc_guard.0) };
    if child_pid == 0 {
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
    let wait_rc = unsafe { WaitForSingleObject(proc_guard.0, 180_000) };
    if wait_rc == WAIT_OBJECT_0 {
        // SAFETY: 終了コードを取得。
        unsafe {
            GetExitCodeProcess(proc_guard.0, &raw mut exit_code);
        }
    } else if wait_rc == WAIT_TIMEOUT {
        timed_out = true;
    }
    drop(proc_guard);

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
