//! プロファイルの作成・編集・複製・並び替え・削除アクション。

use netprofile_lib::config::profile_from_adapter;
use netprofile_lib::model::NetworkProfile;

use super::super::dialogs::prompt_edit_profile;
use super::super::ffi::MB_ICONERROR;
use super::super::helpers::ask_confirm_default_no;
use super::super::state::{AppState, PendingModal, show_pending_modal, with_state, with_state_mut};
use super::adapter::rebuild_profile_list;

const DUPLICATE_SUFFIX: &str = " (コピー)";

fn format_duplicated_name(base: &str) -> String {
    let suffix_len = DUPLICATE_SUFFIX.chars().count();
    let max_base = 64usize.saturating_sub(suffix_len);
    let trimmed_base: String = base.chars().take(max_base).collect();
    format!("{}{DUPLICATE_SUFFIX}", trimmed_base.trim_end())
}

fn persist_profiles_and_refresh(
    s: &mut AppState,
    select_idx: Option<usize>,
    ok_status: &str,
) -> Option<PendingModal> {
    let save_res = s.store.save_to_path(&s.profiles_path());
    rebuild_profile_list(s, select_idx);
    s.sync_controls_and_menu();
    match save_res {
        Ok(()) => {
            s.set_status(ok_status, true);
            None
        }
        Err(e) => Some(PendingModal::Message {
            hwnd: s.hwnd_main,
            title: "保存エラー".into(),
            body: e,
            flags: MB_ICONERROR,
        }),
    }
}

/// 新規プロファイル作成（`from_current = true` 時は現在選択アダプタの値を取り込む）。
pub fn action_new_profile(from_current: bool) {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let id = s.store.generate_unique_id("profile");
        let initial = if from_current {
            let adapter = s.selected_adapter()?;
            profile_from_adapter(id, format!("{} の設定", adapter.friendly_name), adapter)
        } else {
            NetworkProfile {
                id,
                ..Default::default()
            }
        };
        Some((
            s.hwnd_main,
            s.hfont,
            initial,
            s.adapters.clone(),
            s.selected_adapter().cloned(),
        ))
    })
    .flatten();

    let Some((hwnd, font, initial, adapters, cur_adapter)) = prep else {
        return;
    };

    let title = if from_current {
        "現在の設定からプロファイルを作成"
    } else {
        "プロファイルの新規作成"
    };
    let Some(created) =
        prompt_edit_profile(hwnd, font, title, &initial, &adapters, cur_adapter.as_ref())
    else {
        return;
    };

    let modal = with_state_mut(|s| {
        let new_idx = s.store.profiles.len();
        let name = created.name.clone();
        s.store.profiles.push(created);
        persist_profiles_and_refresh(
            s,
            Some(new_idx),
            &format!("プロファイル「{name}」を作成しました。"),
        )
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

/// 選択中のプロファイルを編集する。
pub fn action_edit_profile() {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        Some((
            s.hwnd_main,
            s.hfont,
            idx,
            s.store.profiles[idx].clone(),
            s.adapters.clone(),
            s.selected_adapter().cloned(),
        ))
    })
    .flatten();

    let Some((hwnd, font, idx, current, adapters, cur_adapter)) = prep else {
        return;
    };

    let Some(updated) = prompt_edit_profile(
        hwnd,
        font,
        "プロファイルの編集",
        &current,
        &adapters,
        cur_adapter.as_ref(),
    ) else {
        return;
    };

    let modal = with_state_mut(|s| {
        if idx >= s.store.profiles.len() {
            return None;
        }
        let name = updated.name.clone();
        s.store.profiles[idx] = updated;
        persist_profiles_and_refresh(
            s,
            Some(idx),
            &format!("プロファイル「{name}」を更新しました。"),
        )
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

/// 選択中のプロファイルを複製する。
pub fn action_duplicate_profile() {
    let modal = with_state_mut(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let mut copy = s.store.profiles[idx].clone();
        copy.id = s.store.generate_unique_id("copy");
        copy.name = format_duplicated_name(&copy.name);
        let insert_idx = idx + 1;
        let name = copy.name.clone();
        s.store.profiles.insert(insert_idx, copy);
        persist_profiles_and_refresh(
            s,
            Some(insert_idx),
            &format!("プロファイル「{name}」を複製しました。"),
        )
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

/// 選択中のプロファイルを上または下へ並び替える（仕様書 §7.1 / §7.2）。
/// 絞り込み表示中は表示順と保存順のズレを防ぐため並び替えを無効化する。
pub fn action_move_profile(up: bool) {
    let modal = with_state_mut(|s| {
        if s.is_busy || s.is_filter_active() {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let new_idx = if up {
            s.store.move_up(idx)?
        } else {
            s.store.move_down(idx)?
        };
        let name = s.store.profiles[new_idx].name.clone();
        persist_profiles_and_refresh(
            s,
            Some(new_idx),
            &format!("「{name}」を {} 番目へ移動しました。", new_idx + 1),
        )
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

/// 選択中のプロファイルを確認後に削除する。
pub fn action_delete_profile() {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        Some((s.hwnd_main, idx, s.store.profiles[idx].name.clone()))
    })
    .flatten();

    let Some((hwnd, idx, name)) = prep else {
        return;
    };

    if !ask_confirm_default_no(
        hwnd,
        "プロファイルの削除確認",
        &format!("プロファイル「{name}」を削除しますか？\r\nこの操作は元に戻せません。"),
    ) {
        return;
    }

    let modal = with_state_mut(|s| {
        if idx >= s.store.profiles.len() {
            return None;
        }
        s.store.profiles.remove(idx);
        let next_sel = if s.store.profiles.is_empty() {
            None
        } else {
            Some(idx.min(s.store.profiles.len() - 1))
        };
        persist_profiles_and_refresh(
            s,
            next_sel,
            &format!("プロファイル「{name}」を削除しました。"),
        )
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_duplicated_name_preserves_suffix_within_64_chars() {
        assert_eq!(format_duplicated_name("自宅"), "自宅 (コピー)");

        let long_jp = "あ".repeat(64);
        let dup_jp = format_duplicated_name(&long_jp);
        assert_eq!(dup_jp.chars().count(), 64);
        assert!(dup_jp.ends_with(" (コピー)"));

        let long_ascii = "Profile_".repeat(10);
        let dup_ascii = format_duplicated_name(&long_ascii);
        assert!(dup_ascii.chars().count() <= 64);
        assert!(dup_ascii.ends_with(" (コピー)"));
    }
}
