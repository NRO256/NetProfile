//! メイン画面のユーザーアクション実装モジュール。
//! モーダルダイアログ・MessageBox・ファイル選択ダイアログはすべて `APP_STATE` 借用解放後に実行する。

use std::sync::mpsc;

use netprofile_lib::config::{SnapshotStore, has_reparse_point_in_ancestors, profile_from_adapter};
use netprofile_lib::model::{ApplyTask, NetworkAdapterInfo, NetworkProfile};
use netprofile_lib::net::ipc::{encode_apply_args, encode_restore_args};
use netprofile_lib::net::{NetworkBackend, WindowsNetworkBackend};
use netprofile_lib::validation::validate_local_file_path;

use super::dialogs::{prompt_edit_profile, show_about_dialog, show_readonly_text_dialog};
use super::ffi::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, LVIF_STATE, LVIF_TEXT, LVIS_FOCUSED,
    LVIS_SELECTED, LVITEMW, LVM_DELETEALLITEMS, LVM_ENSUREVISIBLE, LVM_INSERTITEMW,
    LVM_SETITEMSTATE, LVM_SETITEMTEXTW, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING,
    PostMessageW, SendMessageW, WM_APP_APPLY_DONE, WM_APP_APPLY_PROGRESS,
};
use super::helpers::{
    WorkerLaunchOutcome, ask_confirm_default_no, browse_open_ini_file, browse_save_ini_file,
    copy_text_to_clipboard, open_with_shell, play_sound_error, play_sound_success,
    run_privileged_worker, set_sound_enabled, set_window_text, show_message_box, to_wide,
};
use super::state::{
    AppState, PendingModal, WorkerUiEvent, show_pending_modal, with_state, with_state_mut,
};

/// ネットワークアダプタ一覧を再取得してコンボボックス・現在情報表示を更新する。
pub fn refresh_adapters(announce: bool) {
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
            refresh_current_adapter_view(state, announce);
            rebuild_profile_list(state, state.selected_profile_index());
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
    if let Some(adapter) = state.selected_adapter().cloned() {
        let text = adapter.format_detail_text();
        set_window_text(state.hwnd_edit_current, &text);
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
    } else {
        set_window_text(
            state.hwnd_edit_current,
            "利用可能なネットワークアダプタが見つかりません。",
        );
        state.set_status("利用可能なネットワークアダプタがありません。", announce_uia);
    }
}

/// プロファイル一覧 ListView を再構築し、指定行を選択・フォーカス維持する。
pub fn rebuild_profile_list(state: &AppState, select_idx: Option<usize>) {
    let hwnd = state.hwnd_list_profiles;
    if hwnd == 0 {
        return;
    }
    // SAFETY: ListView 全消去・行挿入・サブアイテム設定。
    unsafe {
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
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, Some(new_idx));
        s.sync_controls_and_menu();
        match save_res {
            Ok(()) => {
                s.set_status(&format!("プロファイル「{name}」を作成しました。"), true);
                None
            }
            Err(e) => Some(PendingModal::Message {
                hwnd: s.hwnd_main,
                title: "保存エラー".into(),
                body: e,
                flags: MB_ICONERROR,
            }),
        }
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
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, Some(idx));
        s.sync_controls_and_menu();
        match save_res {
            Ok(()) => {
                s.set_status(&format!("プロファイル「{name}」を更新しました。"), true);
                None
            }
            Err(e) => Some(PendingModal::Message {
                hwnd: s.hwnd_main,
                title: "保存エラー".into(),
                body: e,
                flags: MB_ICONERROR,
            }),
        }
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
        copy.name = format!("{} (コピー)", copy.name);
        if copy.name.chars().count() > 64 {
            copy.name = copy.name.chars().take(64).collect();
        }
        let insert_idx = idx + 1;
        let name = copy.name.clone();
        s.store.profiles.insert(insert_idx, copy);
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, Some(insert_idx));
        s.sync_controls_and_menu();
        match save_res {
            Ok(()) => {
                s.set_status(&format!("プロファイル「{name}」を複製しました。"), true);
                None
            }
            Err(e) => Some(PendingModal::Message {
                hwnd: s.hwnd_main,
                title: "保存エラー".into(),
                body: e,
                flags: MB_ICONERROR,
            }),
        }
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

/// 選択中のプロファイルを上または下へ並び替える（仕様書 §7.1 / §7.2）。
pub fn action_move_profile(up: bool) {
    let modal = with_state_mut(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let new_idx = if up {
            s.store.move_up(idx)?
        } else {
            s.store.move_down(idx)?
        };
        let name = s.store.profiles[new_idx].name.clone();
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, Some(new_idx));
        s.sync_controls_and_menu();
        match save_res {
            Ok(()) => {
                s.set_status(
                    &format!("「{name}」を {} 番目へ移動しました。", new_idx + 1),
                    true,
                );
                None
            }
            Err(e) => Some(PendingModal::Message {
                hwnd: s.hwnd_main,
                title: "保存エラー".into(),
                body: e,
                flags: MB_ICONERROR,
            }),
        }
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
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, next_sel);
        s.sync_controls_and_menu();
        match save_res {
            Ok(()) => {
                s.set_status(&format!("プロファイル「{name}」を削除しました。"), true);
                None
            }
            Err(e) => Some(PendingModal::Message {
                hwnd: s.hwnd_main,
                title: "保存エラー".into(),
                body: e,
                flags: MB_ICONERROR,
            }),
        }
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

const MAX_IMPORT_INI_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyTargetResolution {
    Matched(NetworkAdapterInfo),
    PreferredDiffers {
        preferred: NetworkAdapterInfo,
        selected: Box<NetworkAdapterInfo>,
    },
    PreferredMissing {
        preferred_guid: String,
    },
}

/// プロファイルの `preferred_adapter_guid` と現在選択 NIC から安全な適用対象を決定する（無言誤爆防止）。
pub fn resolve_apply_target(
    profile: &NetworkProfile,
    selected_adapter: &NetworkAdapterInfo,
    adapters: &[NetworkAdapterInfo],
) -> ApplyTargetResolution {
    let Some(pref_guid) = profile.preferred_adapter_guid.as_deref() else {
        return ApplyTargetResolution::Matched(selected_adapter.clone());
    };
    if selected_adapter
        .adapter_guid
        .eq_ignore_ascii_case(pref_guid)
    {
        return ApplyTargetResolution::Matched(selected_adapter.clone());
    }
    match adapters
        .iter()
        .find(|a| a.adapter_guid.eq_ignore_ascii_case(pref_guid))
    {
        Some(preferred) => ApplyTargetResolution::PreferredDiffers {
            preferred: preferred.clone(),
            selected: Box::new(selected_adapter.clone()),
        },
        None => ApplyTargetResolution::PreferredMissing {
            preferred_guid: pref_guid.to_string(),
        },
    }
}

/// 選択中のプロファイルを対象アダプタへ非同期 UAC 昇格適用する。
pub fn action_apply_selected_profile() {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let prof = s.store.profiles[idx].clone();
        let selected_adapter = s.selected_adapter()?.clone();
        let resolution = resolve_apply_target(&prof, &selected_adapter, &s.adapters);

        Some((
            s.hwnd_main,
            prof,
            resolution,
            s.config.confirm_before_apply,
            s.config.auto_rollback_on_failure,
        ))
    })
    .flatten();

    let Some((hwnd, prof, resolution, confirm, auto_rollback)) = prep else {
        return;
    };

    let target_adapter = match resolution {
        ApplyTargetResolution::Matched(adapter) => {
            if confirm {
                let body = format!(
                    "以下のプロファイルを適用しますか？\r\n\r\nプロファイル: {}\r\n対象アダプタ: {}\r\nIPv4: {}\r\nIPv6: {}\r\n\r\n※管理者権限の確認（UAC）が表示されます。",
                    prof.name,
                    adapter.display_label(),
                    prof.ipv4.summary(),
                    prof.ipv6.summary()
                );
                if !ask_confirm_default_no(hwnd, "プロファイル適用の確認", &body) {
                    return;
                }
            }
            adapter
        }
        ApplyTargetResolution::PreferredDiffers {
            preferred,
            selected,
        } => {
            let body = format!(
                "現在選択中のアダプタと、プロファイルに紐付けられたアダプタが異なります。\r\n\r\nプロファイル: {}\r\n現在の選択: {}\r\n紐付け先: {}\r\nIPv4: {}\r\nIPv6: {}\r\n\r\n紐付け先のアダプタ「{}」へ適用しますか？\r\n※管理者権限の確認（UAC）が表示されます。",
                prof.name,
                selected.display_label(),
                preferred.display_label(),
                prof.ipv4.summary(),
                prof.ipv6.summary(),
                preferred.friendly_name
            );
            if !ask_confirm_default_no(hwnd, "紐付けアダプタへの適用確認", &body) {
                return;
            }
            preferred
        }
        ApplyTargetResolution::PreferredMissing { preferred_guid } => {
            let body = format!(
                "このプロファイルに紐付けられたアダプタ ({preferred_guid}) が現在の一覧に見つかりません。\r\n\r\n誤ったアダプタへの書き換えを防ぐため適用を中止しました。\r\nケーブル接続を確認するか、「ネットワーク」メニューの「全アダプタ（仮想含む）を表示」を有効にするか、プロファイルの紐付け設定を変更してください。"
            );
            show_message_box(hwnd, "対象アダプタが見つかりません", &body, MB_ICONWARNING);
            return;
        }
    };

    let task = ApplyTask {
        adapter_guid: target_adapter.adapter_guid.clone(),
        profile: prof.clone(),
        auto_rollback,
        pipe_name: None,
    };
    let args = encode_apply_args(&task);
    launch_worker_async(
        hwnd,
        args,
        format!("プロファイル「{}」の適用を開始しています...", prof.name),
    );
}

/// `last_snapshot.ini` に記録された直前の状態へ非同期 UAC 復元する。
pub fn action_restore_last_snapshot() {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let snap = s.last_snapshot.clone()?;
        Some((s.hwnd_main, snap))
    })
    .flatten();

    let Some((hwnd, snap)) = prep else {
        return;
    };

    let body = format!(
        "直前のネットワーク状態へ復元しますか？\r\n\r\n対象アダプタ: {} ({})\r\n※管理者権限の確認（UAC）が表示されます。",
        snap.adapter_name, snap.adapter_guid
    );
    if !ask_confirm_default_no(hwnd, "直前の状態へ戻す確認", &body) {
        return;
    }

    let args = encode_restore_args(&snap, None);
    launch_worker_async(
        hwnd,
        args,
        format!("{} を直前の状態へ復元しています...", snap.adapter_name),
    );
}

fn launch_worker_async(hwnd: super::ffi::HWND, args: Vec<String>, start_msg: String) {
    let (tx, rx) = mpsc::channel::<WorkerUiEvent>();
    with_state_mut(|s| {
        s.is_busy = true;
        s.worker_rx = Some(rx);
        s.set_status(&start_msg, true);
        s.sync_controls_and_menu();
    });

    std::thread::spawn(move || {
        let tx_prog = tx.clone();
        let outcome = run_privileged_worker(hwnd, args, move |prog| {
            let _ = tx_prog.send(WorkerUiEvent::Progress(prog));
            // SAFETY: メインウィンドウへ非同期進捗通知をポスト。
            unsafe {
                PostMessageW(hwnd, WM_APP_APPLY_PROGRESS, 0, 0);
            }
        });
        let _ = tx.send(WorkerUiEvent::Done(outcome));
        // SAFETY: メインウィンドウへ完了通知をポスト。
        unsafe {
            PostMessageW(hwnd, WM_APP_APPLY_DONE, 0, 0);
        }
    });
}

/// ワーカースレッドからの進捗・完了イベントを `APP_STATE` 借用安全に処理する。
pub fn drain_worker_events() {
    let mut modals = Vec::new();
    let mut need_refresh = false;

    loop {
        let ev =
            with_state_mut(|s| s.worker_rx.as_ref().and_then(|rx| rx.try_recv().ok())).flatten();
        let Some(event) = ev else {
            break;
        };
        match event {
            WorkerUiEvent::Progress(prog) => {
                with_state_mut(|s| {
                    let msg = format!(
                        "[{}/{}] {}",
                        prog.step_index, prog.total_steps, prog.message
                    );
                    s.set_status(&msg, true);
                });
            }
            WorkerUiEvent::Done(outcome) => {
                let maybe_modal = with_state_mut(|s| {
                    s.is_busy = false;
                    s.worker_rx = None;
                    match outcome {
                        WorkerLaunchOutcome::CancelledByUac => {
                            s.set_status("管理者権限の確認がキャンセルされました。", true);
                            s.sync_controls_and_menu();
                            None
                        }
                        WorkerLaunchOutcome::Completed(report) => {
                            if let Some(snap_ini) = &report.snapshot_ini
                                && let Some(snap) = SnapshotStore::parse(snap_ini)
                            {
                                let _ = SnapshotStore::save_to_path(&snap, &s.snapshot_path());
                                s.last_snapshot = Some(snap);
                            }
                            if report.success {
                                play_sound_success();
                            } else {
                                play_sound_error();
                            }
                            s.set_status(&report.summary, true);
                            s.sync_controls_and_menu();
                            need_refresh = true;
                            Some(PendingModal::Message {
                                hwnd: s.hwnd_main,
                                title: if report.success {
                                    "適用完了".into()
                                } else {
                                    "適用結果".into()
                                },
                                body: AppState::format_apply_report_body(&report),
                                flags: if report.success {
                                    MB_ICONINFORMATION
                                } else {
                                    MB_ICONWARNING
                                },
                            })
                        }
                        WorkerLaunchOutcome::Failed(err_msg) => {
                            play_sound_error();
                            s.set_status(&err_msg, true);
                            s.sync_controls_and_menu();
                            Some(PendingModal::Message {
                                hwnd: s.hwnd_main,
                                title: "適用エラー".into(),
                                body: err_msg,
                                flags: MB_ICONERROR,
                            })
                        }
                    }
                })
                .flatten();
                if let Some(m) = maybe_modal {
                    modals.push(m);
                }
            }
        }
    }

    if need_refresh {
        refresh_adapters(false);
    }
    for m in modals {
        show_pending_modal(m);
    }
}

pub fn action_import_profiles() {
    let hwnd = match with_state(|s| if s.is_busy { None } else { Some(s.hwnd_main) }).flatten() {
        Some(h) => h,
        None => return,
    };
    let Some(path) = browse_open_ini_file(hwnd, "プロファイル INI のインポート") else {
        return;
    };
    if let Err(e) = validate_local_file_path(&path) {
        show_message_box(hwnd, "パスエラー", &e.message, MB_ICONWARNING);
        return;
    }
    if has_reparse_point_in_ancestors(&path) {
        show_message_box(
            hwnd,
            "パスエラー",
            "シンボリックリンクまたはリパースポイントを含むパスは読み込めません。",
            MB_ICONWARNING,
        );
        return;
    }
    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > MAX_IMPORT_INI_BYTES => {
            show_message_box(
                hwnd,
                "読込エラー",
                "インポート対象ファイルが上限サイズ (1 MiB) を超えているため中止しました。",
                MB_ICONWARNING,
            );
            return;
        }
        Ok(_) => {}
        Err(e) => {
            show_message_box(
                hwnd,
                "読込エラー",
                &format!("ファイル情報の取得に失敗しました: {e}"),
                MB_ICONERROR,
            );
            return;
        }
    }
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            show_message_box(
                hwnd,
                "読込エラー",
                &format!("ファイル読み込みに失敗しました: {e}"),
                MB_ICONERROR,
            );
            return;
        }
    };

    let modal = with_state_mut(|s| {
        let (added, errs) = s.store.import_from_str(&content);
        let save_res = s.store.save_to_path(&s.profiles_path());
        rebuild_profile_list(s, s.store.profiles.len().checked_sub(1));
        s.sync_controls_and_menu();
        let mut msg = format!("{added} 件のプロファイルをインポートしました。");
        if !errs.is_empty() {
            msg.push_str(&format!(
                "\r\nスキップ ({} 件):\r\n{}",
                errs.len(),
                errs.join("\r\n")
            ));
        }
        if let Err(e) = save_res {
            msg.push_str(&format!("\r\n保存エラー: {e}"));
        }
        s.set_status(&format!("{added} 件をインポートしました。"), true);
        Some(PendingModal::Message {
            hwnd: s.hwnd_main,
            title: "インポート結果".into(),
            body: msg,
            flags: MB_ICONINFORMATION,
        })
    })
    .flatten();

    if let Some(m) = modal {
        show_pending_modal(m);
    }
}

pub fn action_export_profiles() {
    let prep = with_state(|s| {
        if s.is_busy {
            None
        } else {
            Some((s.hwnd_main, s.store.serialize(), s.store.profiles.len()))
        }
    })
    .flatten();
    let Some((hwnd, data, count)) = prep else {
        return;
    };
    let Some(path) = browse_save_ini_file(
        hwnd,
        "プロファイル INI のエクスポート",
        "netprofile_export.ini",
    ) else {
        return;
    };
    if let Err(e) = validate_local_file_path(&path) {
        show_message_box(hwnd, "パスエラー", &e.message, MB_ICONWARNING);
        return;
    }
    match netprofile_lib::config::atomic_write_file(&path, data.as_bytes()) {
        Ok(()) => {
            with_state_mut(|s| {
                s.set_status(
                    &format!("{count} 件のプロファイルをエクスポートしました。"),
                    true,
                );
            });
            show_message_box(
                hwnd,
                "エクスポート完了",
                &format!(
                    "{count} 件のプロファイルを保存しました:\r\n{}",
                    path.display()
                ),
                MB_ICONINFORMATION,
            );
        }
        Err(e) => {
            show_message_box(hwnd, "保存エラー", &e, MB_ICONERROR);
        }
    }
}

pub fn action_copy_current_adapter() {
    let info = with_state(|s| {
        if s.is_busy {
            return None;
        }
        s.selected_adapter()
            .map(|a| (s.hwnd_main, a.format_detail_text()))
    })
    .flatten();
    if let Some((hwnd, text)) = info
        && copy_text_to_clipboard(hwnd, &text)
    {
        with_state_mut(|s| {
            s.set_status(
                "現在のネットワーク設定をクリップボードへコピーしました。",
                true,
            );
        });
    }
}

pub fn action_toggle_show_all_adapters() {
    let toggled = with_state_mut(|s| {
        if s.is_busy {
            return false;
        }
        s.config.show_all_adapters = !s.config.show_all_adapters;
        s.save_config_silently();
        true
    })
    .unwrap_or(false);
    if toggled {
        refresh_adapters(true);
    }
}

pub fn action_toggle_sound() {
    with_state_mut(|s| {
        s.config.sound_enabled = !s.config.sound_enabled;
        set_sound_enabled(s.config.sound_enabled);
        s.save_config_silently();
        let st = if s.config.sound_enabled {
            "有効"
        } else {
            "無効"
        };
        s.set_status(&format!("音声通知を{st}にしました。"), true);
        s.sync_controls_and_menu();
    });
}

pub fn action_toggle_confirm() {
    with_state_mut(|s| {
        s.config.confirm_before_apply = !s.config.confirm_before_apply;
        s.save_config_silently();
        let st = if s.config.confirm_before_apply {
            "有効"
        } else {
            "無効"
        };
        s.set_status(&format!("適用前確認ダイアログを{st}にしました。"), true);
        s.sync_controls_and_menu();
    });
}

pub fn action_open_data_dir() {
    let info = with_state(|s| {
        if s.is_busy {
            None
        } else {
            Some((s.hwnd_main, s.data_dir.clone()))
        }
    })
    .flatten();
    if let Some((hwnd, dir)) = info {
        open_with_shell(hwnd, &dir.to_string_lossy());
    }
}

pub fn action_show_shortcuts() {
    let info = with_state(|s| {
        if s.is_busy {
            None
        } else {
            Some((s.hwnd_main, s.hfont))
        }
    })
    .flatten();
    if let Some((hwnd, font)) = info {
        let text = "\
[メイン画面のキーボードショートカット]\r\n\
- Enter (プロファイル一覧フォーカス時): 選択中のプロファイルを適用\r\n\
- Ctrl+N: プロファイルの新規作成\r\n\
- Ctrl+Shift+N: 現在のアダプタ設定からプロファイルを作成\r\n\
- F2: 選択中のプロファイルを編集\r\n\
- Ctrl+D: 選択中のプロファイルを複製\r\n\
- Alt+Up / Alt+Down (一覧フォーカス時): プロファイルを上へ／下へ移動\r\n\
- Delete (一覧フォーカス時): 選択中のプロファイルを削除\r\n\
- Ctrl+Z: 直前のネットワーク状態へ戻す\r\n\
- F5: アダプタ一覧と現在の設定を更新\r\n\
- Shift+F10 / Appsキー: プロファイル一覧のコンテキストメニュー\r\n\
- Alt+F4: 終了\r\n";
        show_readonly_text_dialog(hwnd, font, "キーボードショートカット一覧", text);
    }
}

pub fn action_show_about() {
    let info = with_state(|s| {
        if s.is_busy {
            None
        } else {
            Some((s.hwnd_main, s.hfont))
        }
    })
    .flatten();
    if let Some((hwnd, font)) = info {
        show_about_dialog(hwnd, font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netprofile_lib::model::{Ipv4Profile, Ipv6Profile};

    fn dummy_adapter(guid: &str, name: &str) -> NetworkAdapterInfo {
        NetworkAdapterInfo {
            interface_index: 1,
            ipv6_interface_index: 1,
            interface_luid: 1,
            adapter_guid: guid.to_string(),
            friendly_name: name.to_string(),
            description: "Mock".to_string(),
            if_type: 6,
            oper_up: true,
            ipv4_dhcp_enabled: true,
            ipv4_addresses: vec![],
            ipv4_gateways: vec![],
            ipv4_dns_servers: vec![],
            ipv6_addresses: vec![],
            ipv6_link_local: vec![],
            ipv6_gateways: vec![],
            ipv6_dns_servers: vec![],
            from_offline_store: false,
        }
    }

    fn dummy_profile(pref: Option<&str>) -> NetworkProfile {
        NetworkProfile {
            id: "p1".into(),
            name: "テスト".into(),
            preferred_adapter_guid: pref.map(ToString::to_string),
            memo: String::new(),
            ipv4: Ipv4Profile::default(),
            ipv6: Ipv6Profile::default(),
        }
    }

    #[test]
    fn test_resolve_apply_target_cases() {
        let a1 = dummy_adapter("{11111111-1111-1111-1111-111111111111}", "LAN1");
        let a2 = dummy_adapter("{22222222-2222-2222-2222-222222222222}", "WiFi");
        let list = vec![a1.clone(), a2.clone()];

        assert_eq!(
            resolve_apply_target(&dummy_profile(None), &a1, &list),
            ApplyTargetResolution::Matched(a1.clone())
        );
        assert_eq!(
            resolve_apply_target(
                &dummy_profile(Some("{11111111-1111-1111-1111-111111111111}")),
                &a1,
                &list
            ),
            ApplyTargetResolution::Matched(a1.clone())
        );
        assert_eq!(
            resolve_apply_target(
                &dummy_profile(Some("{22222222-2222-2222-2222-222222222222}")),
                &a1,
                &list
            ),
            ApplyTargetResolution::PreferredDiffers {
                preferred: a2,
                selected: Box::new(a1.clone()),
            }
        );
        assert_eq!(
            resolve_apply_target(
                &dummy_profile(Some("{33333333-3333-3333-3333-333333333333}")),
                &a1,
                &list
            ),
            ApplyTargetResolution::PreferredMissing {
                preferred_guid: "{33333333-3333-3333-3333-333333333333}".into(),
            }
        );
    }
}
