//! Win32 UI 共通ヘルパー（UTF-16 変換・DPI 計算・クリップボード・音声通知・UAC ワーカー起動）。

mod file_dialog;
mod sound;
mod win32;
mod worker;

pub use file_dialog::{browse_open_ini_file, browse_save_ini_file};
pub use sound::{play_sound_error, play_sound_success, set_sound_enabled};
pub use win32::{
    ask_confirm_default_no, copy_text_to_clipboard, get_window_dpi, get_window_text,
    is_elevated_admin, measure_text_width, open_with_shell, scale_dpi, set_window_text,
    show_message_box, to_wide,
};
pub use worker::{WorkerLaunchOutcome, run_privileged_worker};
