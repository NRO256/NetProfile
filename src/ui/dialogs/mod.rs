//! 独自モーダルダイアログ群（プロファイル作成・編集、バージョン情報、ショートカット一覧）。
//! すべてのモーダル終了時に win32-rust-gui.md §8 の Z オーダー保護順序
//! （EnableWindow(parent, TRUE) -> GWLP_USERDATA=0 -> DestroyWindow -> SetForegroundWindow(parent)）を厳守する。

mod about;
mod modal;
mod profile_edit;
mod text_view;

pub use about::show_about_dialog;
pub use profile_edit::prompt_edit_profile;
pub use text_view::show_readonly_text_dialog;
