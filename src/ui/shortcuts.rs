//! 先行キーボードショートカット処理モジュール。
//! 仕様書 §7.1 準拠: `Enter` 適用および `Alt+Up`/`Alt+Down`・`Delete` は
//! メイン `SysListView32` フォーカス時のみ発火させ、ボタンやコンボ操作を阻害しない。

use super::actions;
use super::ffi::{
    EM_SETSEL, GetFocus, GetKeyState, IsWindowEnabled, MSG, SendMessageW, SetFocus, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F2, VK_F5, VK_MENU, VK_RETURN, VK_SHIFT, VK_UP, WM_KEYDOWN,
    WM_SYSKEYDOWN,
};
use super::state::{with_state, with_state_mut};

pub fn handle_pre_translate_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }

    let (main_hwnd, is_busy, list_hwnd, edit_hwnd, filter_hwnd, filter_active) = with_state(|s| {
        (
            s.hwnd_main,
            s.is_busy,
            s.hwnd_list_profiles,
            s.hwnd_edit_current,
            s.hwnd_edit_filter,
            s.is_filter_active(),
        )
    })
    .unwrap_or((0, true, 0, 0, 0, false));
    if is_busy || main_hwnd == 0 || unsafe { IsWindowEnabled(main_hwnd) == 0 } {
        return false;
    }

    // SAFETY: 修飾キーと現在フォーカス取得。
    let (ctrl, shift, alt, focus) = unsafe {
        (
            GetKeyState(VK_CONTROL) < 0,
            GetKeyState(VK_SHIFT) < 0,
            GetKeyState(VK_MENU) < 0,
            GetFocus(),
        )
    };
    let on_list = focus == list_hwnd && list_hwnd != 0;
    let on_edit = focus == edit_hwnd && edit_hwnd != 0;
    let on_filter = focus == filter_hwnd && filter_hwnd != 0;

    // AltGr (Ctrl+Alt) 誤爆防止
    if ctrl && alt {
        return false;
    }

    match msg.wparam {
        0x46 if ctrl && !alt && !shift && filter_hwnd != 0 => {
            // Ctrl+F: 絞り込み入力欄へフォーカス＋全選択
            // SAFETY: 有効な EDIT ハンドルへのフォーカス移動と EM_SETSEL 送信。
            unsafe {
                SetFocus(filter_hwnd);
                SendMessageW(filter_hwnd, EM_SETSEL, 0, -1);
            }
            true
        }
        0x41 if (on_edit || on_filter) && ctrl && !alt && !shift => {
            // Ctrl+A: 現在設定 EDIT または絞り込み EDIT の全選択
            let target = if on_filter { filter_hwnd } else { edit_hwnd };
            // SAFETY: 有効な EDIT ハンドルへの EM_SETSEL 送信。
            unsafe {
                SendMessageW(target, EM_SETSEL, 0, -1);
            }
            true
        }
        VK_ESCAPE if !ctrl && !alt && !shift && (on_filter || (on_list && filter_active)) => {
            if filter_active {
                actions::clear_filter(true);
                true
            } else if on_filter && list_hwnd != 0 {
                // SAFETY: 空の絞り込み欄で Esc を押した場合は一覧へフォーカス移動。
                unsafe {
                    SetFocus(list_hwnd);
                }
                true
            } else {
                false
            }
        }
        VK_RETURN | VK_DOWN if on_filter && !ctrl && !alt && !shift => {
            actions::apply_filter_from_edit(false);
            let (has_rows, total) =
                with_state(|s| (!s.filtered_indices.is_empty(), s.store.profiles.len()))
                    .unwrap_or((false, 0));
            if has_rows && list_hwnd != 0 {
                // SAFETY: 一致結果がある場合は一覧へフォーカスを移す。
                unsafe {
                    SetFocus(list_hwnd);
                }
            } else if !has_rows {
                with_state_mut(|s| {
                    let msg = if s.is_filter_active() {
                        format!(
                            "絞り込み結果: {total} 件中 0 件です。一致するプロファイルはありません。"
                        )
                    } else {
                        "登録されているプロファイルはありません。".to_string()
                    };
                    s.set_status(&msg, true);
                });
            }
            true
        }
        VK_F5 if !ctrl && !alt && !shift => {
            actions::refresh_adapters(true);
            true
        }
        VK_F2 if !ctrl && !alt && !shift => {
            actions::action_edit_profile();
            true
        }
        VK_RETURN if on_list && !ctrl && !alt && !shift => {
            actions::action_apply_selected_profile();
            true
        }
        VK_DELETE if on_list && !ctrl && !alt && !shift => {
            actions::action_delete_profile();
            true
        }
        VK_UP if on_list && alt && !ctrl && !shift && !filter_active => {
            actions::action_move_profile(true);
            true
        }
        VK_DOWN if on_list && alt && !ctrl && !shift && !filter_active => {
            actions::action_move_profile(false);
            true
        }
        0x4E if ctrl && !alt && !shift => {
            // Ctrl+N
            actions::action_new_profile(false);
            true
        }
        0x4E if ctrl && shift && !alt => {
            // Ctrl+Shift+N
            actions::action_new_profile(true);
            true
        }
        0x44 if ctrl && !alt && !shift => {
            // Ctrl+D
            actions::action_duplicate_profile();
            true
        }
        0x43 if ctrl && shift && !alt => {
            // Ctrl+Shift+C: 現在のネットワーク設定をクリップボードへコピー
            actions::action_copy_current_adapter();
            true
        }
        0x5A if !on_filter && ctrl && !alt && !shift => {
            // Ctrl+Z（絞り込み入力欄では EDIT 標準のアンドゥを優先する）
            actions::action_restore_last_snapshot();
            true
        }
        _ => false,
    }
}
