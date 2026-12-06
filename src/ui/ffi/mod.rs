//! Win32 API FFI 宣言・定数・構造体定義（外部クレートゼロ・純粋 Win32）。

#![allow(clippy::upper_case_acronyms)]

mod constants;
mod functions;
mod structs;
mod types;

pub use constants::*;
pub use functions::*;
pub use structs::*;
pub use types::*;
