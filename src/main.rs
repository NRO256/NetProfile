//! NetProfile GUI エントリポイント（`netprofile.exe`、`asInvoker` 通常ユーザー権限）。

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ui;

use netprofile_lib::config::write_error_log;

fn main() {
    ui::init_process_security_and_dpi();

    let allow_multi = std::env::args().skip(1).any(|a| a == "--multi");
    let Some(_single_instance) = ui::try_acquire_single_instance(allow_multi) else {
        return;
    };

    std::panic::set_hook(Box::new(|info| {
        let msg = format!("予期しないエラーが発生しました: {info}");
        write_error_log(&msg);
        ui::helpers::show_message_box(0, "NetProfile 致命的エラー", &msg, ui::ffi::MB_ICONERROR);
    }));

    if let Err(err) = ui::run_app() {
        write_error_log(&err);
        ui::helpers::show_message_box(0, "NetProfile 起動エラー", &err, ui::ffi::MB_ICONERROR);
        std::process::exit(1);
    }
}
