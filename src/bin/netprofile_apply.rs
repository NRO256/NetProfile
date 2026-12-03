//! 特権ネットワーク設定適用ワーカー（`netprofile-apply.exe`）。
//! マニフェストにより `requireAdministrator` で起動され、一時ファイルや設定ファイルを一切参照せず、
//! CLI 引数の二重検証後にネットワーク適用を実行し、名前付きパイプで進捗・結果を親へ返却する。

#![cfg_attr(not(test), windows_subsystem = "windows")]

use netprofile_lib::model::ApplyReport;
use netprofile_lib::net::WindowsNetworkBackend;
use netprofile_lib::net::applier::{apply_profile, restore_snapshot};
use netprofile_lib::net::ipc::{
    NamedPipeClient, WorkerCommand, decode_worker_args, extract_unique_valid_pipe_name,
};

const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetDefaultDllDirectories(directory_flags: u32) -> i32;
}

fn main() {
    #[cfg(windows)]
    // SAFETY: DLL ハイジャック防止のため System32 のみへ検索パスを制限する。
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = match decode_worker_args(&raw_args) {
        Ok(c) => c,
        Err(e) => {
            // パイプ名が一意かつ有効指定されていればエラーレポートを返す
            if let Some(pipe_name) = extract_unique_valid_pipe_name(&raw_args)
                && let Ok(client) = NamedPipeClient::connect(&pipe_name)
            {
                let _ = client.send_report(&ApplyReport {
                    success: false,
                    rolled_back: false,
                    summary: format!("入力検証エラー: {}", e.message),
                    details: vec![e.message],
                    snapshot_ini: None,
                });
            }
            std::process::exit(2);
        }
    };

    let backend = WindowsNetworkBackend;
    match cmd {
        WorkerCommand::Apply(task) => {
            let client = task
                .pipe_name
                .as_deref()
                .and_then(|name| NamedPipeClient::connect(name).ok());
            let report = apply_profile(
                &backend,
                &task.adapter_guid,
                &task.profile,
                task.auto_rollback,
                |prog| {
                    if let Some(c) = &client {
                        let _ = c.send_progress(&prog);
                    }
                },
            );
            let exit_code = if report.success { 0 } else { 1 };
            if let Some(c) = &client {
                let _ = c.send_report(&report);
            }
            std::process::exit(exit_code);
        }
        WorkerCommand::Restore {
            snapshot,
            pipe_name,
        } => {
            let client = pipe_name
                .as_deref()
                .and_then(|name| NamedPipeClient::connect(name).ok());
            let report = restore_snapshot(&backend, &snapshot, |prog| {
                if let Some(c) = &client {
                    let _ = c.send_progress(&prog);
                }
            });
            let exit_code = if report.success { 0 } else { 1 };
            if let Some(c) = &client {
                let _ = c.send_report(&report);
            }
            std::process::exit(exit_code);
        }
    }
}
