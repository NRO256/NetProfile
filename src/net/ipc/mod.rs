//! `netprofile.exe` ↔ `netprofile-apply.exe` 間の安全な IPC 層。
//! 一時ファイル媒介を完全廃止し、CLI 引数による指示渡し＋
//! 現ユーザー SID 限定 DACL・クライアント PID 検証付き名前付きパイプで進捗・結果を送受信する。

pub mod cli;
pub mod pipe;
pub mod protocol;

pub use cli::{
    WorkerCommand, decode_worker_args, encode_apply_args, encode_restore_args,
    extract_unique_valid_pipe_name, join_windows_args,
};
pub use pipe::{
    NamedPipeClient, NamedPipeServer, PipeCancelToken, generate_pipe_name, is_valid_pipe_name,
};
pub use protocol::{
    decode_progress_line, decode_report_line, encode_progress_line, encode_report_line,
};
