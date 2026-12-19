//! NetProfile GUI / CLI 直接適用エントリポイント（`netprofile.exe`、`asInvoker` 通常ユーザー権限）。

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ui;

use netprofile_lib::cli::{
    CliLaunchMode, EXIT_INVALID_ARGS, EXIT_OK, cli_usage_text, parse_cli_args,
};
use netprofile_lib::config::write_error_log;

fn main() {
    ui::init_process_security_and_dpi();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let launch_mode = match parse_cli_args(&raw_args) {
        Ok(mode) => mode,
        Err(msg) => {
            write_error_log(&format!("CLI 引数エラー: {msg}"));
            eprintln!("{msg}");
            eprintln!("\n{}", cli_usage_text());
            std::process::exit(EXIT_INVALID_ARGS);
        }
    };

    match launch_mode {
        CliLaunchMode::Help => {
            println!("{}", cli_usage_text());
            std::process::exit(EXIT_OK);
        }
        CliLaunchMode::Apply(cli_args) => {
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
