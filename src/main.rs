//! NetProfile GUI / CLI 直接適用エントリポイント（`netprofile.exe`、`asInvoker` 通常ユーザー権限）。

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ui;

use netprofile_lib::cli::{
    CliLaunchMode, EXIT_INVALID_ARGS, EXIT_OK, cli_usage_text, parse_cli_args,
};
use netprofile_lib::config::write_error_log;

fn is_handle_redirected(std_handle_id: u32) -> bool {
    // SAFETY: 標準出力・標準エラーハンドルの種別を参照するのみ。
    unsafe {
        let h = ui::ffi::GetStdHandle(std_handle_id);
        if h == 0 || h == -1 {
            return false;
        }
        matches!(
            ui::ffi::GetFileType(h),
            ui::ffi::FILE_TYPE_DISK | ui::ffi::FILE_TYPE_PIPE
        )
    }
}

/// CLI 実行時かつパイプ・ファイルへリダイレクト済みでない場合のみ親コンソールへ接続する。
fn attach_parent_console_if_needed() {
    if is_handle_redirected(ui::ffi::STD_OUTPUT_HANDLE)
        || is_handle_redirected(ui::ffi::STD_ERROR_HANDLE)
    {
        return;
    }
    // SAFETY: GUI サブシステムバイナリの対話コンソール実行時のみ親コンソールへ接続する。
    unsafe {
        let _ = ui::ffi::AttachConsole(ui::ffi::ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    ui::init_process_security_and_dpi();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let launch_mode = match parse_cli_args(&raw_args) {
        Ok(mode) => mode,
        Err(msg) => {
            attach_parent_console_if_needed();
            write_error_log(&format!("CLI 引数エラー: {msg}"));
            eprintln!("{msg}");
            eprintln!("\n{}", cli_usage_text());
            std::process::exit(EXIT_INVALID_ARGS);
        }
    };

    match launch_mode {
        CliLaunchMode::Help => {
            attach_parent_console_if_needed();
            println!("{}", cli_usage_text());
            std::process::exit(EXIT_OK);
        }
        CliLaunchMode::Apply(cli_args) => {
            attach_parent_console_if_needed();
            let code = ui::cli_apply::run_cli_apply(cli_args);
            std::process::exit(code);
        }
        CliLaunchMode::Gui { allow_multi } => {
            let Some(_single_instance) = ui::try_acquire_single_instance(allow_multi) else {
                return;
            };

            std::panic::set_hook(Box::new(|info| {
                let msg = format!("予期しないエラーが発生しました: {info}");
                write_error_log(&msg);
                ui::helpers::show_message_box(
                    0,
                    "NetProfile 致命的エラー",
                    &msg,
                    ui::ffi::MB_ICONERROR,
                );
            }));

            if let Err(err) = ui::run_app() {
                write_error_log(&err);
                ui::helpers::show_message_box(
                    0,
                    "NetProfile 起動エラー",
                    &err,
                    ui::ffi::MB_ICONERROR,
                );
                std::process::exit(1);
            }
        }
    }
}
