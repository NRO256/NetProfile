//! メインウィンドウのコントロール ID・メニュー ID・メニュー構築・同期モジュール。

use super::ffi::{
    AppendMenuW, CheckMenuItem, CreateMenu, CreatePopupMenu, EnableMenuItem, HMENU, HWND,
    MF_BYCOMMAND, MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, SetMenu,
};
use super::helpers::to_wide;

// --- 子コントロール ID ---
pub const IDC_LBL_ADAPTER: usize = 1001;
pub const IDC_COMBO_ADAPTER: usize = 1002;
pub const IDC_BTN_REFRESH: usize = 1003;
pub const IDC_EDIT_CURRENT: usize = 1004;
pub const IDC_LIST_PROFILES: usize = 1005;
pub const IDC_LBL_CURRENT: usize = 1006;
pub const IDC_LBL_PROFILES: usize = 1007;
pub const IDC_LBL_FILTER: usize = 1008;
pub const IDC_EDIT_FILTER: usize = 1009;
pub const IDC_BTN_APPLY: usize = 1010;
pub const IDC_BTN_NEW: usize = 1011;
pub const IDC_BTN_FROM_CURRENT: usize = 1012;
pub const IDC_BTN_EDIT: usize = 1013;
pub const IDC_BTN_DUPLICATE: usize = 1014;
pub const IDC_BTN_DELETE: usize = 1015;
pub const IDC_BTN_RESTORE: usize = 1016;
pub const IDC_PROGRESS: usize = 1017;
pub const IDC_BTN_FILTER_CLEAR: usize = 1018;
pub const IDC_STATUSBAR: usize = 1020;

// --- メニューコマンド ID ---
pub const IDM_FILE_APPLY: usize = 2001;
pub const IDM_FILE_RESTORE: usize = 2002;
pub const IDM_FILE_IMPORT: usize = 2003;
pub const IDM_FILE_EXPORT: usize = 2004;
pub const IDM_FILE_EXIT: usize = 2005;
pub const IDM_FILE_COPY_APPLY_CMD: usize = 2006;
pub const IDM_FILE_CREATE_SHORTCUT: usize = 2007;

pub const IDM_EDIT_NEW: usize = 2101;
pub const IDM_EDIT_FROM_CURRENT: usize = 2102;
pub const IDM_EDIT_EDIT: usize = 2103;
pub const IDM_EDIT_DUPLICATE: usize = 2104;
pub const IDM_EDIT_MOVE_UP: usize = 2105;
pub const IDM_EDIT_MOVE_DOWN: usize = 2106;
pub const IDM_EDIT_DELETE: usize = 2107;

pub const IDM_NET_REFRESH: usize = 2201;
pub const IDM_NET_SHOW_ALL: usize = 2202;
pub const IDM_NET_COPY_CURRENT: usize = 2203;

pub const IDM_TOOL_SOUND: usize = 2301;
pub const IDM_TOOL_CONFIRM: usize = 2302;
pub const IDM_TOOL_OPEN_DIR: usize = 2303;

pub const IDM_HELP_SHORTCUTS: usize = 2401;
pub const IDM_HELP_ABOUT: usize = 2402;
pub const IDM_HELP_PORTAL: usize = 2403;
pub const IDM_HELP_RELEASE: usize = 2404;

fn append_item(menu: HMENU, id: usize, label: &str) {
    let w = to_wide(label);
    // SAFETY: 有効な HMENU へ NUL 終端 UTF-16 項目を追加。
    unsafe {
        AppendMenuW(menu, MF_STRING, id, w.as_ptr());
    }
}

fn append_sep(menu: HMENU) {
    // SAFETY: 有効な HMENU へセパレータを追加。
    unsafe {
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    }
}

/// メインメニューバーを構築してウィンドウへ適用する。
pub fn build_main_menu(hwnd: HWND) -> HMENU {
    // SAFETY: Win32 メニュー API でトップメニューと各ポップアップを構築する。
    unsafe {
        let menubar = CreateMenu();

        let m_file = CreatePopupMenu();
        append_item(m_file, IDM_FILE_APPLY, "プロファイル適用(&A)...\tEnter");
        append_item(m_file, IDM_FILE_RESTORE, "直前の状態へ戻す(&Z)...\tCtrl+Z");
        append_sep(m_file);
        append_item(
            m_file,
            IDM_FILE_COPY_APPLY_CMD,
            "このプロファイルの適用コマンドをコピー(&K)",
        );
        append_item(
            m_file,
            IDM_FILE_CREATE_SHORTCUT,
            "デスクトップへ適用ショートカットを作成(&L)...",
        );
        append_sep(m_file);
        append_item(m_file, IDM_FILE_IMPORT, "プロファイルのインポート(&I)...");
        append_item(m_file, IDM_FILE_EXPORT, "プロファイルのエクスポート(&E)...");
        append_sep(m_file);
        append_item(m_file, IDM_FILE_EXIT, "終了(&Q)\tAlt+F4");

        let m_edit = CreatePopupMenu();
        append_item(m_edit, IDM_EDIT_NEW, "新規作成(&N)...\tCtrl+N");
        append_item(
            m_edit,
            IDM_EDIT_FROM_CURRENT,
            "現在設定から作成(&C)...\tCtrl+Shift+N",
        );
        append_item(m_edit, IDM_EDIT_EDIT, "編集(&E)...\tF2");
        append_item(m_edit, IDM_EDIT_DUPLICATE, "複製(&D)\tCtrl+D");
        append_sep(m_edit);
        append_item(m_edit, IDM_EDIT_MOVE_UP, "上へ移動(&U)\tAlt+Up");
        append_item(m_edit, IDM_EDIT_MOVE_DOWN, "下へ移動(&W)\tAlt+Down");
        append_sep(m_edit);
        append_item(m_edit, IDM_EDIT_DELETE, "削除(&X)...\tDelete");

        let m_net = CreatePopupMenu();
        append_item(m_net, IDM_NET_REFRESH, "アダプタ一覧を更新(&R)\tF5");
        append_item(m_net, IDM_NET_SHOW_ALL, "全アダプタ（仮想含む）を表示(&V)");
        append_sep(m_net);
        append_item(
            m_net,
            IDM_NET_COPY_CURRENT,
            "現在設定をクリップボードへコピー(&Y)",
        );

        let m_tool = CreatePopupMenu();
        append_item(m_tool, IDM_TOOL_SOUND, "音声通知（効果音）(&S)");
        append_item(m_tool, IDM_TOOL_CONFIRM, "適用前に確認ダイアログを表示(&P)");
        append_sep(m_tool);
        append_item(m_tool, IDM_TOOL_OPEN_DIR, "設定フォルダを開く(&O)");

        let m_help = CreatePopupMenu();
        append_item(m_help, IDM_HELP_PORTAL, "公開ポータルサイトを開く(&P)");
        append_item(
            m_help,
            IDM_HELP_RELEASE,
            "ダウンロード・リリースページを開く(&D)",
        );
        append_sep(m_help);
        append_item(
            m_help,
            IDM_HELP_SHORTCUTS,
            "キーボードショートカット一覧(&K)",
        );
        append_item(m_help, IDM_HELP_ABOUT, "バージョン情報(&A)...");

        for (sub, title) in [
            (m_file, "ファイル(&F)"),
            (m_edit, "編集(&E)"),
            (m_net, "ネットワーク(&N)"),
            (m_tool, "ツール(&T)"),
            (m_help, "ヘルプ(&H)"),
        ] {
            let w = to_wide(title);
            AppendMenuW(menubar, MF_POPUP, sub as usize, w.as_ptr());
        }

        SetMenu(hwnd, menubar);
        menubar
    }
}

/// コンテキストメニュー（右クリック / Shift+F10）を構築する。
pub fn build_context_menu(
    has_selection: bool,
    has_adapter: bool,
    can_up: bool,
    can_down: bool,
) -> HMENU {
    // SAFETY: ポップアップメニューを構築する（呼び出し側で DestroyMenu する）。
    unsafe {
        let menu = CreatePopupMenu();
        if has_selection {
            append_item(menu, IDM_FILE_APPLY, "このプロファイルを適用(&A)...");
            if !has_adapter {
                EnableMenuItem(menu, IDM_FILE_APPLY as u32, MF_BYCOMMAND | MF_GRAYED);
            }
            append_item(menu, IDM_FILE_COPY_APPLY_CMD, "適用コマンドをコピー(&K)");
            append_item(
                menu,
                IDM_FILE_CREATE_SHORTCUT,
                "デスクトップへショートカット作成(&L)...",
            );
            append_sep(menu);
            append_item(menu, IDM_EDIT_EDIT, "編集(&E)...");
            append_item(menu, IDM_EDIT_DUPLICATE, "複製(&D)");
            if can_up {
                append_item(menu, IDM_EDIT_MOVE_UP, "上へ移動(&U)");
            }
            if can_down {
                append_item(menu, IDM_EDIT_MOVE_DOWN, "下へ移動(&W)");
            }
            append_sep(menu);
            append_item(menu, IDM_EDIT_DELETE, "削除(&X)...");
        } else {
            append_item(menu, IDM_EDIT_NEW, "新規作成(&N)...");
            append_item(menu, IDM_EDIT_FROM_CURRENT, "現在設定から作成(&C)...");
            if !has_adapter {
                EnableMenuItem(menu, IDM_EDIT_FROM_CURRENT as u32, MF_BYCOMMAND | MF_GRAYED);
            }
            append_sep(menu);
            append_item(menu, IDM_NET_REFRESH, "アダプタ一覧を更新(&R)");
        }
        menu
    }
}

/// メニュー項目の有効・チェック同期入力状態。
pub struct MenuSyncState {
    pub is_busy: bool,
    pub has_adapter: bool,
    pub has_selection: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub has_snapshot: bool,
    pub show_all: bool,
    pub sound_enabled: bool,
    pub confirm_before_apply: bool,
}

/// メニュー項目の有効・チェック状態を同期する。
pub fn sync_menu_states(hmenu: HMENU, state: &MenuSyncState) {
    if hmenu == 0 {
        return;
    }
    let set_en = |id: usize, enabled: bool| unsafe {
        EnableMenuItem(
            hmenu,
            id as u32,
            MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED },
        );
    };
    let set_chk = |id: usize, checked: bool| unsafe {
        CheckMenuItem(
            hmenu,
            id as u32,
            MF_BYCOMMAND | if checked { MF_CHECKED } else { MF_UNCHECKED },
        );
    };

    let not_busy = !state.is_busy;
    set_en(
        IDM_FILE_APPLY,
        not_busy && state.has_adapter && state.has_selection,
    );
    set_en(IDM_FILE_RESTORE, not_busy && state.has_snapshot);
    set_en(IDM_FILE_COPY_APPLY_CMD, not_busy && state.has_selection);
    set_en(IDM_FILE_CREATE_SHORTCUT, not_busy && state.has_selection);
    set_en(IDM_FILE_IMPORT, not_busy);
    set_en(IDM_FILE_EXPORT, not_busy);
    set_en(IDM_FILE_EXIT, not_busy);
    set_en(IDM_EDIT_NEW, not_busy);
    set_en(IDM_EDIT_FROM_CURRENT, not_busy && state.has_adapter);
    set_en(IDM_EDIT_EDIT, not_busy && state.has_selection);
    set_en(IDM_EDIT_DUPLICATE, not_busy && state.has_selection);
    set_en(IDM_EDIT_MOVE_UP, not_busy && state.can_move_up);
    set_en(IDM_EDIT_MOVE_DOWN, not_busy && state.can_move_down);
    set_en(IDM_EDIT_DELETE, not_busy && state.has_selection);
    set_en(IDM_NET_REFRESH, not_busy);
    set_en(IDM_NET_SHOW_ALL, not_busy);
    set_en(IDM_NET_COPY_CURRENT, not_busy && state.has_adapter);
    set_en(IDM_TOOL_SOUND, not_busy);
    set_en(IDM_TOOL_CONFIRM, not_busy);
    set_en(IDM_TOOL_OPEN_DIR, not_busy);
    set_en(IDM_HELP_PORTAL, not_busy);
    set_en(IDM_HELP_RELEASE, not_busy);
    set_en(IDM_HELP_SHORTCUTS, not_busy);
    set_en(IDM_HELP_ABOUT, not_busy);

    set_chk(IDM_NET_SHOW_ALL, state.show_all);
    set_chk(IDM_TOOL_SOUND, state.sound_enabled);
    set_chk(IDM_TOOL_CONFIRM, state.confirm_before_apply);
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    fn extract_accel(label: &str) -> Option<char> {
        let mut chars = label.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '&'
                && let Some(&next) = chars.peek()
            {
                if next == '&' {
                    chars.next();
                } else {
                    return Some(next.to_ascii_uppercase());
                }
            }
        }
        None
    }

    fn assert_no_conflicts(items: &[&str], group: &str) {
        let mut seen = HashSet::new();
        for item in items {
            if let Some(ch) = extract_accel(item) {
                assert!(
                    seen.insert(ch),
                    "Duplicate accelerator '&{ch}' in {group}: {item}"
                );
            }
        }
    }

    #[test]
    fn test_menu_and_button_accelerators_have_no_conflicts() {
        assert_no_conflicts(
            &[
                "ファイル(&F)",
                "編集(&E)",
                "ネットワーク(&N)",
                "ツール(&T)",
                "ヘルプ(&H)",
            ],
            "Top MenuBar",
        );
        assert_no_conflicts(
            &[
                "プロファイル適用(&A)...",
                "直前の状態へ戻す(&Z)...",
                "このプロファイルの適用コマンドをコピー(&K)",
                "デスクトップへ適用ショートカットを作成(&L)...",
                "プロファイルのインポート(&I)...",
                "プロファイルのエクスポート(&E)...",
                "終了(&Q)",
            ],
            "File Menu",
        );
        assert_no_conflicts(
            &[
                "新規作成(&N)...",
                "現在設定から作成(&C)...",
                "編集(&E)...",
                "複製(&D)",
                "上へ移動(&U)",
                "下へ移動(&W)",
                "削除(&X)...",
            ],
            "Edit Menu",
        );
        assert_no_conflicts(
            &[
                "アダプタ一覧を更新(&R)",
                "全アダプタ（仮想含む）を表示(&V)",
                "現在設定をクリップボードへコピー(&Y)",
            ],
            "Network Menu",
        );
        assert_no_conflicts(
            &[
                "音声通知（効果音）(&S)",
                "適用前に確認ダイアログを表示(&P)",
                "設定フォルダを開く(&O)",
            ],
            "Tool Menu",
        );
        assert_no_conflicts(
            &[
                "公開ポータルサイトを開く(&P)",
                "ダウンロード・リリースページを開く(&D)",
                "キーボードショートカット一覧(&K)",
                "バージョン情報(&A)...",
            ],
            "Help Menu",
        );
        assert_no_conflicts(
            &[
                "このプロファイルを適用(&A)...",
                "適用コマンドをコピー(&K)",
                "デスクトップへショートカット作成(&L)...",
                "編集(&E)...",
                "複製(&D)",
                "上へ移動(&U)",
                "下へ移動(&W)",
                "削除(&X)...",
            ],
            "Context Menu (Selected)",
        );
        assert_no_conflicts(
            &[
                "新規作成(&N)...",
                "現在設定から作成(&C)...",
                "アダプタ一覧を更新(&R)",
            ],
            "Context Menu (Empty)",
        );
        assert_no_conflicts(
            &[
                "対象ネットワークアダプタ(&I):",
                "更新(&R)",
                "現在のネットワーク設定(&S):",
                "絞り込み(&K):",
                "クリア(&M)",
                "登録プロファイル一覧(&L):",
                "適用(&A)",
                "新規(&N)",
                "現在値から作成(&C)",
                "編集(&E)",
                "複製(&D)",
                "削除(&X)",
                "直前へ戻す(&Z)",
            ],
            "Main Window Controls",
        );
    }
}
