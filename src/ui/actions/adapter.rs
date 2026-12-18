//! アダプタ非同期取得・コンボボックス更新・現在状態表示・仮想 ListView (`LVS_OWNERDATA`) 更新。

use std::sync::mpsc;

use netprofile_lib::net::{NetworkBackend, WindowsNetworkBackend};

use super::super::ffi::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, InvalidateRect, LPARAM, LVIF_STATE,
    LVIF_TEXT, LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_ENSUREVISIBLE, LVM_SETITEMCOUNT,
    LVM_SETITEMSTATE, LVSICF_NOINVALIDATEALL, LVSICF_NOSCROLL, MB_ICONERROR, NMLVDISPINFOW,
    PostMessageW, SendMessageW, WM_APP_ADAPTERS_LOADED,
};
use super::super::helpers::{set_window_text, to_wide};
use super::super::state::{
    AdapterLoadEvent, AppState, PendingAdapterRefresh, PendingModal, show_pending_modal,
    with_state, with_state_mut,
};

/// ネットワークアダプタ一覧をバックグラウンドスレッドで非同期取得する。
pub fn refresh_adapters(announce: bool) {
    refresh_adapters_with_options(announce, true);
}

/// 適用・復元完了後に、ステータスバー左ペインの完了要約を維持したままアダプタ表示を非同期更新する。
pub fn refresh_adapters_preserving_status() {
    refresh_adapters_with_options(false, false);
}

fn refresh_adapters_with_options(announce: bool, update_status: bool) {
    let prep = with_state_mut(|s| {
        if s.is_busy {
            return None;
        }
        if s.adapter_loading {
            s.pending_adapter_refresh = Some(PendingAdapterRefresh::merge(
                s.pending_adapter_refresh,
                announce,
                update_status,
            ));
            return None;
        }
        let (tx, rx) = mpsc::channel::<AdapterLoadEvent>();
        s.adapter_loading = true;
        s.adapter_rx = Some(rx);
        if update_status {
            s.set_status("ネットワークアダプタを読み込み中...", false);
        }
        Some((s.hwnd_main, s.config.show_all_adapters, tx))
    })
    .flatten();

    let Some((hwnd, show_all, tx)) = prep else {
        return;
    };

    std::thread::spawn(move || {
        let backend = WindowsNetworkBackend;
        let result = backend.list_adapters(show_all).map_err(|e| e.to_string());
        let _ = tx.send(AdapterLoadEvent {
            result,
            announce,
            update_status,
        });
        // SAFETY: メインウィンドウへ非同期読込完了通知をポストする。
        unsafe {
            PostMessageW(hwnd, WM_APP_ADAPTERS_LOADED, 0, 0);
        }
    });
}

/// バックグラウンドアダプタ列挙の完了イベントを回収して UI へ反映する。
pub fn drain_adapter_load_events() {
    let ev = with_state_mut(|s| s.adapter_rx.as_ref().and_then(|rx| rx.try_recv().ok())).flatten();
    let Some(event) = ev else {
        return;
    };

    let mut next_refresh = None;
    let modal = with_state_mut(|state| {
        state.adapter_loading = false;
        state.adapter_rx = None;
        next_refresh = state.pending_adapter_refresh.take();
        match event.result {
            Ok(adapters) => {
                let prev_guid = state
                    .selected_adapter()
                    .map(|a| a.adapter_guid.clone())
                    .or_else(|| state.config.last_adapter_guid.clone());

                state.adapters = adapters;
                rebuild_adapter_combo(state, prev_guid.as_deref());
                refresh_current_adapter_view_with_status(
                    state,
                    event.announce,
                    event.update_status,
                );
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
        }
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
    if let Some(pending) = next_refresh {
        refresh_adapters_with_options(pending.announce, pending.update_status);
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

/// コンボボックス選択変更時のハンドラ（設定保存は 300ms デバウンス）。
pub fn on_adapter_combo_changed() {
    with_state_mut(|state| {
        // SAFETY: 現在選択中インデックス取得。
        let sel = unsafe { SendMessageW(state.hwnd_combo_adapter, CB_GETCURSEL, 0, 0) };
        if sel >= 0 && (sel as usize) < state.adapters.len() {
            state.selected_adapter_idx = Some(sel as usize);
            state.config.last_adapter_guid =
                Some(state.adapters[sel as usize].adapter_guid.clone());
            state.schedule_config_save_debounced();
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

/// 仮想 ListView (`LVS_OWNERDATA`) の件数・選択行・再描画を更新する。
pub fn rebuild_profile_list(state: &AppState, select_idx: Option<usize>) {
    let hwnd = state.hwnd_list_profiles;
    if hwnd == 0 {
        return;
    }
    let count = state.store.profiles.len();
    // SAFETY: 仮想リスト件数更新＋選択行設定＋非同期再描画予約。
    unsafe {
        SendMessageW(
            hwnd,
            LVM_SETITEMCOUNT,
            count,
            LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL,
        );
        if let Some(sel) = select_idx
            && sel < count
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
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

/// 仮想 ListView の `LVN_GETDISPINFOW` 通知に対し、対象行・列の表示文字列を書き込む。
pub fn fill_listview_dispinfo(lparam: LPARAM) {
    if lparam == 0 {
        return;
    }
    // SAFETY: LVN_GETDISPINFOW の lparam は NMLVDISPINFOW ポインタ。
    let disp = unsafe { &mut *(lparam as *mut NMLVDISPINFOW) };
    if (disp.item.mask & LVIF_TEXT) == 0
        || disp.item.psz_text.is_null()
        || disp.item.cch_text_max <= 0
    {
        return;
    }
    let row = disp.item.i_item;
    let col = disp.item.i_sub_item;
    if row < 0 {
        return;
    }
    let text = with_state(|state| {
        let prof = state.store.profiles.get(row as usize)?;
        let s = match col {
            0 => prof.name.clone(),
            1 => prof.ipv4.summary(),
            2 => prof.ipv6.summary(),
            3 => match &prof.preferred_adapter_guid {
                Some(g) => state
                    .adapters
                    .iter()
                    .find(|a| a.adapter_guid.eq_ignore_ascii_case(g))
                    .map(|a| a.friendly_name.clone())
                    .unwrap_or_else(|| g.clone()),
                None => "(選択中アダプタ)".to_string(),
            },
            4 => prof.memo.clone(),
            _ => String::new(),
        };
        Some(s)
    })
    .flatten()
    .unwrap_or_default();

    let max_chars = (disp.item.cch_text_max as usize).saturating_sub(1);
    let mut written = 0usize;
    // SAFETY: cch_text_max 範囲内に UTF-16 と NUL 終端を書き込む。
    unsafe {
        for u in text.encode_utf16().take(max_chars) {
            *disp.item.psz_text.add(written) = u;
            written += 1;
        }
        *disp.item.psz_text.add(written) = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pending_adapter_refresh_merge_preserves_stronger_flags() {
        let p1 = PendingAdapterRefresh::merge(None, false, false);
        assert_eq!(
            p1,
            PendingAdapterRefresh {
                announce: false,
                update_status: false,
            }
        );

        let p2 = PendingAdapterRefresh::merge(Some(p1), true, true);
        assert_eq!(
            p2,
            PendingAdapterRefresh {
                announce: true,
                update_status: true,
            }
        );

        let p3 = PendingAdapterRefresh::merge(Some(p2), false, false);
        assert_eq!(
            p3,
            PendingAdapterRefresh {
                announce: true,
                update_status: true,
            }
        );
    }
}
