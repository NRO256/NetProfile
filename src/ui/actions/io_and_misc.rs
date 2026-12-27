//! INI インポート／エクスポート・クリップボードコピー・設定トグル・ヘルプ表示。

use netprofile_lib::cli::format_cli_apply_command;
use netprofile_lib::config::has_reparse_point_in_ancestors;
use netprofile_lib::validation::validate_local_file_path;

use super::super::dialogs::{show_about_dialog, show_readonly_text_dialog};
use super::super::ffi::{MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING};
use super::super::helpers::{
    ask_confirm_default_no, browse_open_ini_file, browse_save_ini_file, copy_text_to_clipboard,
    create_desktop_apply_shortcut, open_with_shell, resolve_desktop_shortcut_path,
    set_sound_enabled, show_message_box,
};
use super::super::state::{PendingModal, show_pending_modal, with_state, with_state_mut};
use super::adapter::{rebuild_profile_list, refresh_adapters};

const MAX_IMPORT_INI_BYTES: u64 = 1024 * 1024;
const PORTAL_URL: &str = "https://nro256.github.io/portal/";
const RELEASE_URL: &str = "https://github.com/NRO256/NetProfile/releases";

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
        if let Err(ref e) = save_res {
            msg.push_str(&format!("\r\n保存エラー: {e}"));
        }
        s.set_status(&format!("{added} 件をインポートしました。"), true);
        let has_warning = !errs.is_empty() || save_res.is_err();
        Some(PendingModal::Message {
            hwnd: s.hwnd_main,
            title: "インポート結果".into(),
            body: msg,
            flags: if has_warning {
                MB_ICONWARNING
            } else {
                MB_ICONINFORMATION
            },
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
    if count == 0 {
        show_message_box(
            hwnd,
            "エクスポート",
            "エクスポートするプロファイルがありません。",
            MB_ICONINFORMATION,
        );
        return;
    }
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

pub fn action_copy_apply_command() {
    let info = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let prof = &s.store.profiles[idx];
        let exe = std::env::current_exe().ok()?;
        let cmd = format_cli_apply_command(&exe, prof, s.selected_adapter());
        Some((s.hwnd_main, prof.name.clone(), cmd))
    })
    .flatten();

    let Some((hwnd, name, cmd)) = info else {
        return;
    };
    if copy_text_to_clipboard(hwnd, &cmd) {
        with_state_mut(|s| {
            s.set_status(
                &format!("「{name}」の適用コマンドをクリップボードへコピーしました。"),
                true,
            );
        });
    } else {
        let msg =
            "クリップボードへのコピーに失敗しました。他アプリが占有している可能性があります。";
        with_state_mut(|s| {
            s.set_status(msg, true);
        });
        show_message_box(hwnd, "コピーエラー", msg, MB_ICONWARNING);
    }
}

pub fn action_create_apply_shortcut() {
    let info = with_state(|s| {
        if s.is_busy {
            return None;
        }
        let idx = s.selected_profile_index()?;
        let prof = s.store.profiles[idx].clone();
        let fallback_adapter = s.selected_adapter().cloned();
        let exe = std::env::current_exe().ok()?;
        Some((s.hwnd_main, exe, prof, fallback_adapter))
    })
    .flatten();

    let Some((hwnd, exe, prof, fallback_adapter)) = info else {
        return;
    };

    let target_lnk = match resolve_desktop_shortcut_path(&prof.name) {
        Ok(p) => p,
        Err(e) => {
            show_message_box(hwnd, "ショートカット作成エラー", &e, MB_ICONERROR);
            return;
        }
    };
    if target_lnk.exists()
        && !ask_confirm_default_no(
            hwnd,
            "上書きの確認",
            &format!(
                "デスクトップに同名のショートカットが既に存在します。\r\n上書きしますか？\r\n\r\n{}",
                target_lnk.display()
            ),
        )
    {
        return;
    }

    match create_desktop_apply_shortcut(&exe, &prof, fallback_adapter.as_ref()) {
        Ok(path) => {
            with_state_mut(|s| {
                s.set_status(
                    &format!(
                        "「{}」の適用ショートカットをデスクトップへ作成しました。",
                        prof.name
                    ),
                    true,
                );
            });
            show_message_box(
                hwnd,
                "ショートカット作成完了",
                &format!(
                    "デスクトップに適用ショートカットを作成しました:\r\n{}\r\n\r\n※ダブルクリックすると確認画面を省略して適用（UAC 確認のみ表示）されます。",
                    path.display()
                ),
                MB_ICONINFORMATION,
            );
        }
        Err(e) => {
            show_message_box(hwnd, "ショートカット作成エラー", &e, MB_ICONERROR);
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
    if let Some((hwnd, text)) = info {
        if copy_text_to_clipboard(hwnd, &text) {
            with_state_mut(|s| {
                s.set_status(
                    "現在のネットワーク設定をクリップボードへコピーしました。",
                    true,
                );
            });
        } else {
            let msg =
                "クリップボードへのコピーに失敗しました。他アプリが占有している可能性があります。";
            with_state_mut(|s| {
                s.set_status(msg, true);
            });
            show_message_box(hwnd, "コピーエラー", msg, MB_ICONWARNING);
        }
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
        if s.is_busy {
            return;
        }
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
        if s.is_busy {
            return;
        }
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

pub fn action_open_portal() {
    let hwnd = with_state(|s| if s.is_busy { None } else { Some(s.hwnd_main) }).flatten();
    if let Some(h) = hwnd {
        open_with_shell(h, PORTAL_URL);
    }
}

pub fn action_open_releases() {
    let hwnd = with_state(|s| if s.is_busy { None } else { Some(s.hwnd_main) }).flatten();
    if let Some(h) = hwnd {
        open_with_shell(h, RELEASE_URL);
    }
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
- ダブルクリック (プロファイル一覧): 選択中のプロファイルを編集\r\n\
- Ctrl+N: プロファイルの新規作成\r\n\
- Ctrl+Shift+N: 現在のアダプタ設定からプロファイルを作成\r\n\
- F2: 選択中のプロファイルを編集\r\n\
- Ctrl+D: 選択中のプロファイルを複製\r\n\
- Alt+Up / Alt+Down (一覧フォーカス時): プロファイルを上へ／下へ移動\r\n\
- Delete (一覧フォーカス時): 選択中のプロファイルを削除\r\n\
- Ctrl+Z: 直前のネットワーク状態へ戻す\r\n\
- F5: アダプタ一覧と現在の設定を更新\r\n\
- Ctrl+Shift+C: 現在のネットワーク設定をクリップボードへコピー\r\n\
- Ctrl+A (現在設定欄・絞り込み欄フォーカス時): テキストを全選択\r\n\
- Ctrl+F: プロファイル絞り込み入力欄へフォーカス\r\n\
- Esc (絞り込み中): 絞り込み条件をクリアして一覧へ戻る\r\n\
- Shift+F10 / Appsキー: プロファイル一覧のコンテキストメニュー\r\n\
- Alt+F4: 終了\r\n\
\r\n\
[プロファイル編集ダイアログのショートカット]\r\n\
- Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+PageUp / Ctrl+PageDown: IPv4 設定／IPv6 設定タブを切替\r\n\
- Alt+4 / Alt+6: IPv4／IPv6 設定タブへ移動してモード欄へフォーカス\r\n\
- Alt+G: 現在のアダプタ設定を編集欄へ取り込み\r\n\
- Ctrl+A (入力欄フォーカス時): 入力内容を全選択\r\n\
- Enter / Esc: 保存 / キャンセル（IME 変換中・コンボ展開中は保護）\r\n";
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
