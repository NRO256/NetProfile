//! 適用対象解決・非同期 UAC 特権ワーカー起動・スナップショット復元・イベント回収。

use std::sync::mpsc;

use netprofile_lib::config::{RestoreSnapshotChoice, SnapshotStore, write_error_log};
use netprofile_lib::model::{ApplyTask, NetworkAdapterInfo, NetworkProfile};
use netprofile_lib::net::applier::format_apply_diff_preview;
use netprofile_lib::net::ipc::{encode_apply_args, encode_restore_args};

use super::super::ffi::{
    HWND, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, PostMessageW, WM_APP_APPLY_DONE,
    WM_APP_APPLY_PROGRESS,
};
use super::super::helpers::{
    WorkerLaunchOutcome, ask_confirm_default_no, play_sound_error, play_sound_success,
    run_privileged_worker, show_message_box,
};
use super::super::state::{
    AppState, PendingModal, WorkerOperationKind, WorkerUiEvent, show_pending_modal, with_state,
    with_state_mut,
};
use super::adapter::refresh_adapters_preserving_status;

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
                let preview_crlf = format_apply_diff_preview(&adapter, &prof).replace('\n', "\r\n");
                let body = format!(
                    "以下のプロファイルを適用しますか？\r\n\r\nプロファイル: {}\r\n対象アダプタ: {}\r\n\r\n[変更内容のプレビュー (現在 → 適用後)]\r\n{preview_crlf}\r\n\r\n※管理者権限の確認（UAC）が表示されます。",
                    prof.name,
                    adapter.display_label()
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
            let preview_crlf = format_apply_diff_preview(&preferred, &prof).replace('\n', "\r\n");
            let body = format!(
                "現在選択中のアダプタと、プロファイルに紐付けられたアダプタが異なります。\r\n\r\nプロファイル: {}\r\n現在の選択: {}\r\n紐付け先: {}\r\n\r\n[変更内容のプレビュー (現在 → 適用後)]\r\n{preview_crlf}\r\n\r\n紐付け先のアダプタ「{}」へ適用しますか？\r\n※管理者権限の確認（UAC）が表示されます。",
                prof.name,
                selected.display_label(),
                preferred.display_label(),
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
        WorkerOperationKind::Apply,
        args,
        format!("プロファイル「{}」の適用を開始しています...", prof.name),
    );
}

/// `last_snapshot.ini` に記録された直前の状態（現在選択中アダプタ優先）へ非同期 UAC 復元する。
pub fn action_restore_last_snapshot() {
    let prep = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let selected_guid = s.selected_adapter().map(|a| a.adapter_guid.as_str());
        let choice = s.snapshot_history.resolve_for_restore(selected_guid)?;
        Some((s.hwnd_main, choice))
    })
    .flatten();

    let Some((hwnd, choice)) = prep else {
        return;
    };

    let (header_msg, snap) = match choice {
        RestoreSnapshotChoice::MatchedAdapter(snap) => (
            "選択中アダプタの直前のネットワーク状態へ復元しますか？",
            snap,
        ),
        RestoreSnapshotChoice::FallbackLatest(snap) => (
            "現在選択中のアダプタには直前スナップショットがありません。\r\n代わりに全体で最新のスナップショット（別アダプタ）へ復元しますか？",
            snap,
        ),
    };

    let captured = if snap.captured_at.trim().is_empty() {
        "不明"
    } else {
        snap.captured_at.as_str()
    };
    let summary_crlf = snap.format_summary().replace('\n', "\r\n");
    let body = format!(
        "{header_msg}\r\n\r\n対象アダプタ: {} ({})\r\n取得日時: {captured}\r\n{summary_crlf}\r\n\r\n※管理者権限の確認（UAC）が表示されます。",
        snap.adapter_name, snap.adapter_guid
    );
    if !ask_confirm_default_no(hwnd, "直前の状態へ戻す確認", &body) {
        return;
    }

    let args = encode_restore_args(&snap, None);
    launch_worker_async(
        hwnd,
        WorkerOperationKind::Restore,
        args,
        format!("{} を直前の状態へ復元しています...", snap.adapter_name),
    );
}

fn launch_worker_async(hwnd: HWND, op: WorkerOperationKind, args: Vec<String>, start_msg: String) {
    let (tx, rx) = mpsc::channel::<WorkerUiEvent>();
    with_state_mut(|s| {
        s.is_busy = true;
        s.active_operation = Some(op);
        s.worker_rx = Some(rx);
        s.set_progress_visible(true, 0, 5);
        super::super::layout::relayout(s);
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
                    s.set_progress_visible(
                        true,
                        prog.step_index as i32,
                        prog.total_steps.max(1) as i32,
                    );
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
                    s.set_progress_visible(false, 0, 1);
                    super::super::layout::relayout(s);
                    let op = s
                        .active_operation
                        .take()
                        .unwrap_or(WorkerOperationKind::Apply);
                    s.worker_rx = None;
                    match outcome {
                        WorkerLaunchOutcome::CancelledByUac => {
                            s.set_status("管理者権限の確認がキャンセルされました。", true);
                            s.sync_controls_and_menu();
                            None
                        }
                        WorkerLaunchOutcome::Completed(mut report) => {
                            let mut snapshot_save_err: Option<String> = None;
                            if let Some(snap_ini) = &report.snapshot_ini
                                && let Some(snap) = SnapshotStore::parse(snap_ini)
                            {
                                s.snapshot_history.upsert(snap);
                                if let Err(e) = s.snapshot_history.save_to_path(&s.snapshot_path())
                                {
                                    write_error_log(&format!("last_snapshot.ini 保存失敗: {e}"));
                                    snapshot_save_err = Some(e);
                                }
                            }
                            let (status_msg, has_warning) = apply_snapshot_save_warning(
                                &mut report,
                                snapshot_save_err.as_deref(),
                            );
                            if report.success && !has_warning {
                                play_sound_success();
                            } else {
                                play_sound_error();
                            }
                            s.set_status(&status_msg, true);
                            s.sync_controls_and_menu();
                            need_refresh = true;
                            Some(PendingModal::Message {
                                hwnd: s.hwnd_main,
                                title: completion_modal_title(op, report.success).into(),
                                body: AppState::format_apply_report_body(&report),
                                flags: if report.success && !has_warning {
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
                                title: failure_modal_title(op).into(),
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
        refresh_adapters_preserving_status();
    }
    for m in modals {
        show_pending_modal(m);
    }
}

fn apply_snapshot_save_warning(
    report: &mut netprofile_lib::model::ApplyReport,
    snapshot_save_err: Option<&str>,
) -> (String, bool) {
    if let Some(err) = snapshot_save_err {
        report.details.push(format!(
            "警告: 直前スナップショットの保存に失敗しました: {err}"
        ));
        (
            format!(
                "{}（直前スナップショットの保存に失敗しました）",
                report.summary
            ),
            true,
        )
    } else {
        (report.summary.clone(), false)
    }
}

fn completion_modal_title(op: WorkerOperationKind, success: bool) -> &'static str {
    match (op, success) {
        (WorkerOperationKind::Apply, true) => "適用完了",
        (WorkerOperationKind::Apply, false) => "適用結果",
        (WorkerOperationKind::Restore, true) => "復元完了",
        (WorkerOperationKind::Restore, false) => "復元結果",
    }
}

fn failure_modal_title(op: WorkerOperationKind) -> &'static str {
    match op {
        WorkerOperationKind::Apply => "適用エラー",
        WorkerOperationKind::Restore => "復元エラー",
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
            ipv4_static_dns_configured: None,
            ipv6_static_dns_configured: None,
            ipv6_has_manual_address: false,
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

    #[test]
    fn test_worker_operation_modal_titles() {
        assert_eq!(
            completion_modal_title(WorkerOperationKind::Apply, true),
            "適用完了"
        );
        assert_eq!(
            completion_modal_title(WorkerOperationKind::Apply, false),
            "適用結果"
        );
        assert_eq!(
            completion_modal_title(WorkerOperationKind::Restore, true),
            "復元完了"
        );
        assert_eq!(
            completion_modal_title(WorkerOperationKind::Restore, false),
            "復元結果"
        );
        assert_eq!(
            failure_modal_title(WorkerOperationKind::Apply),
            "適用エラー"
        );
        assert_eq!(
            failure_modal_title(WorkerOperationKind::Restore),
            "復元エラー"
        );
    }

    #[test]
    fn test_apply_snapshot_save_warning_preserves_error_in_status_and_details() {
        let mut report = netprofile_lib::model::ApplyReport {
            success: true,
            rolled_back: false,
            summary: "プロファイルを適用しました。".to_string(),
            details: vec!["適用後検証一致".to_string()],
            snapshot_ini: None,
        };
        let (ok_status, ok_warn) = apply_snapshot_save_warning(&mut report, None);
        assert_eq!(ok_status, "プロファイルを適用しました。");
        assert!(!ok_warn);
        assert_eq!(report.details.len(), 1);

        let (err_status, err_warn) =
            apply_snapshot_save_warning(&mut report, Some("アクセスが拒否されました"));
        assert!(err_warn);
        assert!(err_status.contains("直前スナップショットの保存に失敗しました"));
        assert_eq!(report.details.len(), 2);
        assert!(report.details[1].contains("アクセスが拒否されました"));
    }
}
