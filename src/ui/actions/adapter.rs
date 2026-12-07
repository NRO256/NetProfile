//! アダプタ取得・コンボボックス更新・現在状態表示・プロファイル一覧 ListView 再構築。

use netprofile_lib::net::{NetworkBackend, WindowsNetworkBackend};

use super::super::ffi::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, InvalidateRect, LVIF_STATE,
    LVIF_TEXT, LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_DELETEALLITEMS, LVM_ENSUREVISIBLE,
    LVM_INSERTITEMW, LVM_SETITEMSTATE, LVM_SETITEMTEXTW, MB_ICONERROR, SendMessageW, WM_SETREDRAW,
};
use super::super::helpers::{set_window_text, to_wide};
use super::super::state::{AppState, PendingModal, show_pending_modal, with_state, with_state_mut};

/// ネットワークアダプタ一覧を再取得してコンボボックス・現在情報表示を更新する。
pub fn refresh_adapters(announce: bool) {
    refresh_adapters_with_options(announce, true);
}

/// 適用・復元完了後に、ステータスバー左ペインの完了要約を維持したままアダプタ表示を更新する。
pub fn refresh_adapters_preserving_status() {
    refresh_adapters_with_options(false, false);
}

fn refresh_adapters_with_options(announce: bool, update_status: bool) {
    let Some(show_all) = with_state(|s| {
        if s.is_busy {
            None
        } else {
            Some(s.config.show_all_adapters)
        }
    })
    .flatten() else {
        return;
    };
    let backend = WindowsNetworkBackend;
    let res = backend.list_adapters(show_all);

    let modal = with_state_mut(|state| match res {
        Ok(adapters) => {
            let prev_guid = state
                .selected_adapter()
                .map(|a| a.adapter_guid.clone())
                .or_else(|| state.config.last_adapter_guid.clone());

            state.adapters = adapters;
            rebuild_adapter_combo(state, prev_guid.as_deref());
            refresh_current_adapter_view_with_status(state, announce, update_status);
            let select_idx = state.selected_profile_index().or({
                if state.store.profiles.is_empty() {
                    None
                } else {
                    Some(0)
                }
            });
            rebuild_profile_list(state, select_idx);
            state.sync_controls_and_menu();
            None
        }
        Err(e) => {
            let msg = format!("ネットワークアダプタの取得に失敗しました: {e}");
            state.set_status(&msg, true);
            Some(PendingModal::Message {
                hwnd: state.hwnd_main,
                title: "エラー".to_string(),
                body: msg,
                flags: MB_ICONERROR,
            })
        }
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

fn rebuild_adapter_combo(state: &mut AppState, prefer_guid: Option<&str>) {
    // SAFETY: ComboBox 内容再構築。
    unsafe {
        SendMessageW(state.hwnd_combo_adapter, CB_RESETCONTENT, 0, 0);
        for a in &state.adapters {
            let w = to_wide(&a.display_label());
            SendMessageW(
                state.hwnd_combo_adapter,
                CB_ADDSTRING,
                0,
                w.as_ptr() as isize,
            );
        }
    }
    let idx = prefer_guid
        .and_then(|g| {
            state
                .adapters
                .iter()
                .position(|a| a.adapter_guid.eq_ignore_ascii_case(g))
        })
        .or(if state.adapters.is_empty() {
            None
        } else {
            Some(0)
        });
    state.selected_adapter_idx = idx;
    if let Some(i) = idx {
        // SAFETY: 選択位置を設定。
        unsafe {
            SendMessageW(state.hwnd_combo_adapter, CB_SETCURSEL, i, 0);
        }
        state.config.last_adapter_guid = Some(state.adapters[i].adapter_guid.clone());
    }
}

/// コンボボックス選択変更時のハンドラ。
pub fn on_adapter_combo_changed() {
    with_state_mut(|state| {
        // SAFETY: 現在選択中インデックス取得。
        let sel = unsafe { SendMessageW(state.hwnd_combo_adapter, CB_GETCURSEL, 0, 0) };
        if sel >= 0 && (sel as usize) < state.adapters.len() {
            state.selected_adapter_idx = Some(sel as usize);
            state.config.last_adapter_guid =
                Some(state.adapters[sel as usize].adapter_guid.clone());
            state.save_config_silently();
            refresh_current_adapter_view(state, true);
            state.sync_controls_and_menu();
        }
    });
}

pub fn refresh_current_adapter_view(state: &mut AppState, announce_uia: bool) {
    refresh_current_adapter_view_with_status(state, announce_uia, true);
}

fn refresh_current_adapter_view_with_status(
    state: &mut AppState,
    announce_uia: bool,
    update_status: bool,
) {
    if let Some(adapter) = state.selected_adapter().cloned() {
        let text = adapter.format_detail_text();
        set_window_text(state.hwnd_edit_current, &text);
        if update_status {
            let status_word = if adapter.oper_up {
                "接続中"
            } else {
                "未接続"
            };
            let v4 = adapter
                .ipv4_addresses
                .first()
                .map(|(ip, p)| format!("{ip}/{p}"))
                .unwrap_or_else(|| "なし".to_string());
            let notice = format!(
                "アダプタ: {} [{}] IPv4: {}",
                adapter.friendly_name, status_word, v4
            );
            state.set_status(&notice, announce_uia);
        }
    } else {
        set_window_text(
            state.hwnd_edit_current,
            "利用可能なネットワークアダプタが見つかりません。",
        );
        if update_status {
            state.set_status("利用可能なネットワークアダプタがありません。", announce_uia);
        }
    }
}

/// プロファイル一覧 ListView を再構築し、指定行を選択・フォーカス維持する。
pub fn rebuild_profile_list(state: &AppState, select_idx: Option<usize>) {
    let hwnd = state.hwnd_list_profiles;
    if hwnd == 0 {
        return;
    }
    // SAFETY: WM_SETREDRAW で再描画を抑止して ListView 全消去・行挿入・選択設定を行い、完了後に再描画する。
    unsafe {
        SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        SendMessageW(hwnd, LVM_DELETEALLITEMS, 0, 0);
        for (i, prof) in state.store.profiles.iter().enumerate() {
            let mut name_w = to_wide(&prof.name);
            let mut item = LVITEMW {
                mask: LVIF_TEXT,
                i_item: i as i32,
                i_sub_item: 0,
                psz_text: name_w.as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(hwnd, LVM_INSERTITEMW, 0, (&raw mut item) as isize);

            let adapter_col = match &prof.preferred_adapter_guid {
                Some(g) => state
                    .adapters
                    .iter()
                    .find(|a| a.adapter_guid.eq_ignore_ascii_case(g))
                    .map(|a| a.friendly_name.clone())
                    .unwrap_or_else(|| g.clone()),
                None => "(選択中アダプタ)".to_string(),
            };
            for (sub, text) in [
                (1, prof.ipv4.summary()),
                (2, prof.ipv6.summary()),
                (3, adapter_col),
                (4, prof.memo.clone()),
            ] {
                let mut sub_w = to_wide(&text);
                let mut sub_item = LVITEMW {
                    mask: LVIF_TEXT,
                    i_item: i as i32,
                    i_sub_item: sub,
                    psz_text: sub_w.as_mut_ptr(),
                    ..Default::default()
                };
                SendMessageW(hwnd, LVM_SETITEMTEXTW, i, (&raw mut sub_item) as isize);
            }
        }

        if let Some(sel) = select_idx
            && sel < state.store.profiles.len()
        {
            let mut st = LVITEMW {
                mask: LVIF_STATE,
                state: LVIS_SELECTED | LVIS_FOCUSED,
                state_mask: LVIS_SELECTED | LVIS_FOCUSED,
                ..Default::default()
            };
            SendMessageW(hwnd, LVM_SETITEMSTATE, sel, (&raw mut st) as isize);
            SendMessageW(hwnd, LVM_ENSUREVISIBLE, sel, 0);
        }
        SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}
