//! メイン画面のユーザーアクション実装モジュール。
//! モーダルダイアログ・MessageBox・ファイル選択ダイアログはすべて `APP_STATE` 借用解放後に実行する。

mod adapter;
mod apply_worker;
mod io_and_misc;
mod profile_crud;

#[allow(unused_imports)] // 既存公開シンボル維持（将来の UI 拡張向け）
pub use adapter::refresh_current_adapter_view;
pub use adapter::{
    apply_filter_from_edit, clear_filter, drain_adapter_load_events, fill_listview_dispinfo,
    on_adapter_combo_changed, rebuild_profile_list, refresh_adapters,
};
#[allow(unused_imports)] // 既存公開シンボル維持（apply_worker 単体テスト対象）
pub use apply_worker::{ApplyTargetResolution, resolve_apply_target};
pub use apply_worker::{
    action_apply_selected_profile, action_restore_last_snapshot, drain_worker_events,
};
pub use io_and_misc::{
    action_copy_apply_command, action_copy_current_adapter, action_create_apply_shortcut,
    action_export_profiles, action_import_profiles, action_open_data_dir, action_open_portal,
    action_open_releases, action_show_about, action_show_shortcuts, action_toggle_confirm,
    action_toggle_show_all_adapters, action_toggle_sound,
};
pub use profile_crud::{
    action_delete_profile, action_duplicate_profile, action_edit_profile, action_move_profile,
    action_new_profile,
};
