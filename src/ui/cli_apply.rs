//! コマンドライン直接適用モード（`netprofile.exe --apply ...`）の実行エントリ。

use netprofile_lib::cli::{
    CliApplyArgs, EXIT_ADAPTER_NOT_FOUND, EXIT_APPLY_FAILED, EXIT_CANCELLED, EXIT_OK,
    EXIT_PROFILE_NOT_FOUND, resolve_cli_adapter, resolve_cli_profile,
};
use netprofile_lib::config::{
    AppConfig, ProfileStore, SnapshotHistory, SnapshotStore, resolve_data_dir, write_error_log,
};
use netprofile_lib::model::ApplyTask;
use netprofile_lib::net::applier::format_apply_diff_preview;
use netprofile_lib::net::ipc::encode_apply_args;
use netprofile_lib::net::{NetworkBackend, WindowsNetworkBackend};

use super::ffi::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONWARNING,
};
use super::helpers::{
    WorkerLaunchOutcome, ask_confirm_default_no, play_sound_error, play_sound_error_sync,
    play_sound_success, play_sound_success_sync, run_privileged_worker, set_sound_enabled,
    show_message_box,
};
use super::state::AppState;

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: 初期化成功時のみ対で CoUninitialize を呼ぶ。
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// CLI `--apply` モードを実行し、プロセス終了コードを返す。
/// `--notify` が未指定の異常系ではブロッキング `MessageBoxW` を表示せず即時終了コードを返す。
pub fn run_cli_apply(args: CliApplyArgs) -> i32 {
    // SAFETY: ShellExecuteExW 等の COM 連携向け STA 初期化。
    let _com = unsafe {
        let hr = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        ComGuard(hr >= 0)
    };

    let (data_dir, _is_fallback_dir) = resolve_data_dir();
    let config = AppConfig::load_from_path(&data_dir.join("config.ini"));
    let (store, _diag) = ProfileStore::load_from_path(&data_dir.join("profiles.ini"));
    let mut snapshot_history = SnapshotHistory::load_from_path(&data_dir.join("last_snapshot.ini"));
    set_sound_enabled(config.sound_enabled);

    let profile = match resolve_cli_profile(&store.profiles, &args.profile_query) {
        Ok(p) => p,
        Err(msg) => {
            write_error_log(&format!("CLI 適用エラー: {msg}"));
            eprintln!("{msg}");
            if args.notify {
                show_message_box(0, "NetProfile CLI エラー", &msg, MB_ICONERROR);
            }
            return EXIT_PROFILE_NOT_FOUND;
        }
    };

    let include_all = args.adapter_query.is_some()
        || profile.preferred_adapter_guid.is_some()
        || config.show_all_adapters;
    let backend = WindowsNetworkBackend;
    let adapters = match backend.list_adapters(include_all) {
        Ok(list) => list,
        Err(e) => {
            let msg = format!("ネットワークアダプタの取得に失敗しました: {e}");
            write_error_log(&format!("CLI 適用エラー: {msg}"));
            eprintln!("{msg}");
            if args.notify {
                show_message_box(0, "NetProfile CLI エラー", &msg, MB_ICONERROR);
            }
            return EXIT_ADAPTER_NOT_FOUND;
        }
    };

    let adapter = match resolve_cli_adapter(
        profile,
        args.adapter_query.as_deref(),
        &adapters,
        config.last_adapter_guid.as_deref(),
    ) {
        Ok(a) => a,
        Err(msg) => {
            write_error_log(&format!("CLI 適用エラー: {msg}"));
            eprintln!("{msg}");
            if args.notify {
                show_message_box(0, "NetProfile CLI エラー", &msg, MB_ICONERROR);
            }
            return EXIT_ADAPTER_NOT_FOUND;
        }
    };

    if !args.yes {
        let preview_crlf = format_apply_diff_preview(adapter, profile).replace('\n', "\r\n");
        let body = format!(
            "以下のプロファイルを適用しますか？\r\n\r\nプロファイル: {}\r\n対象アダプタ: {}\r\n\r\n[変更内容のプレビュー (現在 → 適用後)]\r\n{preview_crlf}\r\n\r\n※管理者権限の確認（UAC）が表示されます。",
            profile.name,
            adapter.display_label()
        );
        if !ask_confirm_default_no(0, "NetProfile プロファイル適用の確認", &body) {
            eprintln!("適用をキャンセルしました。");
            return EXIT_CANCELLED;
        }
    }

    let task = ApplyTask {
        adapter_guid: adapter.adapter_guid.clone(),
        profile: profile.clone(),
        auto_rollback: config.auto_rollback_on_failure,
        pipe_name: None,
    };
    let worker_args = encode_apply_args(&task);
    let outcome = run_privileged_worker(0, worker_args, |_| {});
    let show_popup = args.notify || !args.yes;

    match outcome {
        WorkerLaunchOutcome::CancelledByUac => {
            let msg = "管理者権限の確認（UAC）がキャンセルされました。";
            eprintln!("{msg}");
            if show_popup {
                show_message_box(0, "NetProfile", msg, MB_ICONINFORMATION);
            }
            EXIT_CANCELLED
        }
        WorkerLaunchOutcome::Completed(mut report) => {
            let mut snapshot_save_err: Option<String> = None;
            if let Some(snap_ini) = &report.snapshot_ini
                && let Some(snap) = SnapshotStore::parse(snap_ini)
            {
                snapshot_history.upsert(snap);
                if let Err(e) = snapshot_history.save_to_path(&data_dir.join("last_snapshot.ini")) {
                    write_error_log(&format!("last_snapshot.ini 保存失敗: {e}"));
                    snapshot_save_err = Some(e);
                }
            }
            if let Some(err) = snapshot_save_err.as_deref() {
                report.details.push(format!(
                    "警告: 直前スナップショットの保存に失敗しました: {err}"
                ));
            }
            let has_warning = snapshot_save_err.is_some();
            if report.success && !has_warning {
                if show_popup {
                    play_sound_success();
                } else {
                    play_sound_success_sync();
                }
                println!("{}", report.summary);
            } else {
                if show_popup {
                    play_sound_error();
                } else {
                    play_sound_error_sync();
                }
                eprintln!("{}", report.summary);
            }
            if show_popup {
                show_message_box(
                    0,
                    if report.success {
                        "NetProfile 適用完了"
                    } else {
                        "NetProfile 適用結果"
                    },
                    &AppState::format_apply_report_body(&report),
                    if report.success && !has_warning {
                        MB_ICONINFORMATION
                    } else {
                        MB_ICONWARNING
                    },
                );
            }
            if report.success {
                EXIT_OK
            } else {
                EXIT_APPLY_FAILED
            }
        }
        WorkerLaunchOutcome::Failed(err_msg) => {
            write_error_log(&format!("CLI 適用失敗: {err_msg}"));
            if show_popup {
                play_sound_error();
            } else {
                play_sound_error_sync();
            }
            eprintln!("{err_msg}");
            if show_popup {
                show_message_box(0, "NetProfile 適用エラー", &err_msg, MB_ICONERROR);
            }
            EXIT_APPLY_FAILED
        }
    }
}
