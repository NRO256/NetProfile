//! NetProfile 共通コアライブラリ。
//! UI 層は `netprofile.exe`（`src/main.rs`）側のみに配置し、
//! 特権適用ワーカー `netprofile-apply.exe` への GUI 依存混入を防止する。

pub mod cli;
pub mod config;
pub mod model;
pub mod net;
pub mod validation;
