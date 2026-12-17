//! 先行キーボードショートカット処理モジュール。
//! 仕様書 §7.1 準拠: `Enter` 適用および `Alt+Up`/`Alt+Down`・`Delete` は
//! メイン `SysListView32` フォーカス時のみ発火させ、ボタンやコンボ操作を阻害しない。

use super::actions;
use super::ffi::{
    EM_SETSEL, GetFocus, GetKeyState, MSG, SendMessageW, VK_CONTROL, VK_DELETE, VK_DOWN, VK_F2,
    VK_F5, VK_MENU, VK_RETURN, VK_SHIFT, VK_UP, WM_KEYDOWN, WM_SYSKEYDOWN,
};
use super::state::with_state;

pub fn handle_pre_translate_key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }

    let (is_busy, list_hwnd, edit_hwnd) =
        with_state(|s| (s.is_busy, s.hwnd_list_profiles, s.hwnd_edit_current))
            .unwrap_or((true, 0, 0));
    if is_busy {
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

    // AltGr (Ctrl+Alt) 誤爆防止
    if ctrl && alt {
        return false;
    }

    match msg.wparam {
        0x41 if on_edit && ctrl && !alt && !shift => {
            // Ctrl+A: 現在設定 EDIT の全選択
            // SAFETY: 有効な EDIT ハンドルへの EM_SETSEL 送信。
            unsafe {
                SendMessageW(edit_hwnd, EM_SETSEL, 0, -1);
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
        VK_UP if on_list && alt && !ctrl && !shift => {
            actions::action_move_profile(true);
            true
        }
        VK_DOWN if on_list && alt && !ctrl && !shift => {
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
        0x5A if ctrl && !alt && !shift => {
            // Ctrl+Z
            actions::action_restore_last_snapshot();
            true
        }
        _ => false,
    }
}
