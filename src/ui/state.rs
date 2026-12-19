//! メイン UI 状態（`APP_STATE`）および `RefCell` 再入安全アクセサ・借用解放後モーダル定義。

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use netprofile_lib::config::{AppConfig, ProfileStore, SnapshotHistory, write_error_log};
use netprofile_lib::model::{ApplyReport, ApplyStepProgress, NetworkAdapterInfo};

use super::a11y::notify_screen_reader;
use super::controls::{MenuSyncState, sync_menu_states};
use super::ffi::{
    DeleteObject, EnableWindow, GetFocus, HFONT, HMENU, HWND, LVM_GETNEXTITEM, LVNI_SELECTED,
    PBM_SETPOS, PBM_SETRANGE32, SB_SETTEXTW, SW_HIDE, SW_SHOW, SendMessageW, SetFocus, SetTimer,
    ShowWindow, TIMER_SAVE_CONFIG_DEBOUNCE, UINT, WM_SETFONT,
};
use super::helpers::{is_elevated_admin, show_message_box, to_wide};
use super::theme::create_ui_font;

/// 非同期特権ワーカーの操作種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerOperationKind {
    Apply,
    Restore,
}

/// バックグラウンド適用スレッドからの通知イベント。
pub enum WorkerUiEvent {
    Progress(ApplyStepProgress),
    Done(super::helpers::WorkerLaunchOutcome),
}

/// バックグラウンドアダプタ列挙スレッドからの通知イベント。
pub struct AdapterLoadEvent {
    pub result: Result<Vec<NetworkAdapterInfo>, String>,
    pub announce: bool,
    pub update_status: bool,
}

/// アダプタ読込中に到来した再読込要求の保留フラグ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingAdapterRefresh {
    pub announce: bool,
    pub update_status: bool,
}

impl PendingAdapterRefresh {
    pub fn merge(current: Option<Self>, announce: bool, update_status: bool) -> Self {
        match current {
            Some(prev) => Self {
                announce: prev.announce || announce,
                update_status: prev.update_status || update_status,
            },
            None => Self {
                announce,
                update_status,
            },
        }
    }
}

/// `APP_STATE` 借用解放後に表示すべきモーダル指示（再入パニック防止）。
pub enum PendingModal {
    Message {
        hwnd: HWND,
        title: String,
        body: String,
        flags: UINT,
    },
}

pub fn show_pending_modal(modal: PendingModal) {
    match modal {
        PendingModal::Message {
            hwnd,
            title,
            body,
            flags,
        } => {
            show_message_box(hwnd, &title, &body, flags);
        }
    }
}

pub fn format_window_title(is_admin: bool) -> &'static str {
    if is_admin {
        "NetProfile [管理者]"
    } else {
        "NetProfile"
    }
}

pub struct AppInitParams {
    pub hwnd_main: HWND,
    pub hmenu: HMENU,
    pub hfont: HFONT,
    pub dpi: u32,
    pub data_dir: PathBuf,
    pub is_fallback_dir: bool,
    pub config: AppConfig,
    pub store: ProfileStore,
    pub snapshot_history: SnapshotHistory,
}

pub struct AppState {
    pub hwnd_main: HWND,
    pub hmenu: HMENU,
    pub hfont: HFONT,
    pub dpi: u32,
    pub is_admin: bool,
    pub data_dir: PathBuf,
    pub is_fallback_dir: bool,
    pub config: AppConfig,
    pub store: ProfileStore,
    pub snapshot_history: SnapshotHistory,
    pub adapters: Vec<NetworkAdapterInfo>,
    pub selected_adapter_idx: Option<usize>,
    pub is_busy: bool,
    pub active_operation: Option<WorkerOperationKind>,
    pub worker_rx: Option<Receiver<WorkerUiEvent>>,
    pub adapter_rx: Option<Receiver<AdapterLoadEvent>>,
    pub adapter_loading: bool,
    pub pending_adapter_refresh: Option<PendingAdapterRefresh>,
    pub filter_query: String,
    pub filtered_indices: Vec<usize>,
    pub last_status_left: String,

    // 子コントロールハンドル
    pub hwnd_lbl_adapter: HWND,
    pub hwnd_combo_adapter: HWND,
    pub hwnd_btn_refresh: HWND,
    pub hwnd_lbl_current: HWND,
    pub hwnd_edit_current: HWND,
    pub hwnd_lbl_filter: HWND,
    pub hwnd_edit_filter: HWND,
    pub hwnd_btn_filter_clear: HWND,
    pub hwnd_lbl_profiles: HWND,
    pub hwnd_list_profiles: HWND,
    pub hwnd_btn_apply: HWND,
    pub hwnd_btn_new: HWND,
    pub hwnd_btn_from_current: HWND,
    pub hwnd_btn_edit: HWND,
    pub hwnd_btn_duplicate: HWND,
    pub hwnd_btn_delete: HWND,
    pub hwnd_btn_restore: HWND,
    pub hwnd_progress: HWND,
    pub hwnd_status: HWND,
    pub last_listview_auto_width: i32,
    pub last_focused_hwnd: HWND,
}

impl AppState {
    pub fn config_path(&self) -> PathBuf {
        self.data_dir.join("config.ini")
    }

    pub fn profiles_path(&self) -> PathBuf {
        self.data_dir.join("profiles.ini")
    }

    pub fn snapshot_path(&self) -> PathBuf {
        self.data_dir.join("last_snapshot.ini")
    }

    pub fn selected_adapter(&self) -> Option<&NetworkAdapterInfo> {
        self.selected_adapter_idx.and_then(|i| self.adapters.get(i))
    }

    pub fn is_filter_active(&self) -> bool {
        !self.filter_query.trim().is_empty()
    }

    pub fn recompute_filtered_indices(&mut self) {
        let q = self.filter_query.trim();
        if q.is_empty() {
            self.filtered_indices = (0..self.store.profiles.len()).collect();
            return;
        }
        self.filtered_indices = self
            .store
            .profiles
            .iter()
            .enumerate()
            .filter_map(|(idx, prof)| {
                let adapter_name = prof.preferred_adapter_guid.as_deref().and_then(|g| {
                    self.adapters
                        .iter()
                        .find(|a| a.adapter_guid.eq_ignore_ascii_case(g))
                        .map(|a| a.friendly_name.as_str())
                });
                if prof.matches_filter(q, adapter_name) {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();
    }

    pub fn selected_list_row(&self) -> Option<usize> {
        if self.hwnd_list_profiles == 0 {
            return None;
        }
        // SAFETY: ListView の表示上選択行インデックスを取得。
        let idx = unsafe {
            SendMessageW(
                self.hwnd_list_profiles,
                LVM_GETNEXTITEM,
                usize::MAX,
                LVNI_SELECTED as isize,
            )
        };
        if idx >= 0 && (idx as usize) < self.filtered_indices.len() {
            Some(idx as usize)
        } else {
            None
        }
    }

    pub fn selected_profile_index(&self) -> Option<usize> {
        self.selected_list_row()
            .and_then(|row| self.filtered_indices.get(row).copied())
            .filter(|&orig| orig < self.store.profiles.len())
    }

    /// ステータスバー左ペインを更新し、必要に応じて UIA 読み上げを発行する。
    pub fn set_status(&mut self, text: &str, announce_uia: bool) {
        if self.last_status_left != text {
            self.last_status_left = text.to_string();
            let w = to_wide(text);
            // SAFETY: StatusBar パーツ 0 にテキスト設定。
            unsafe {
                SendMessageW(self.hwnd_status, SB_SETTEXTW, 0, w.as_ptr() as isize);
            }
        }
        if announce_uia {
            notify_screen_reader(self.hwnd_main, text);
        }
    }

    /// ステータスバー右ペイン表示文字列を組み立てる。
    pub fn format_status_right_text(&self) -> String {
        let admin_str = if self.is_admin { "管理者" } else { "標準" };
        let busy_str = if self.is_busy { " / 処理中" } else { "" };
        let fb_str = if self.is_fallback_dir {
            " / LocalAppData"
        } else {
            ""
        };
        let count_label = if self.is_filter_active() {
            format!(
                "{}/{}",
                self.filtered_indices.len(),
                self.store.profiles.len()
            )
        } else {
            self.store.profiles.len().to_string()
        };
        format!("プロファイル: {count_label} 件 | 権限: {admin_str}{busy_str}{fb_str}")
    }

    /// ステータスバー右ペイン（件数・管理者状態・処理状態）を更新する。
    pub fn update_status_right(&self) {
        super::layout::update_statusbar_parts(self);
        let text = self.format_status_right_text();
        let w = to_wide(&text);
        // SAFETY: StatusBar パーツ 1 にテキスト設定。
        unsafe {
            SendMessageW(self.hwnd_status, SB_SETTEXTW, 1, w.as_ptr() as isize);
        }
    }

    /// ボタンおよびメニューの有効・チェック状態を同期する（無効化前のフォーカス退避を含む）。
    pub fn sync_controls_and_menu(&self) {
        let has_adapter = self.selected_adapter().is_some();
        let filter_active = self.is_filter_active();
        let list_row = self.selected_list_row();
        let sel = self.selected_profile_index();
        let has_sel = sel.is_some();
        let can_up = !filter_active && list_row.is_some_and(|i| i > 0);
        let can_down =
            !filter_active && list_row.is_some_and(|i| i + 1 < self.store.profiles.len());
        let has_snap = !self.snapshot_history.is_empty();

        let items = [
            (self.hwnd_combo_adapter, !self.is_busy),
            (self.hwnd_btn_refresh, !self.is_busy),
            (self.hwnd_edit_filter, !self.is_busy),
            (self.hwnd_btn_filter_clear, !self.is_busy && filter_active),
            (self.hwnd_btn_apply, !self.is_busy && has_adapter && has_sel),
            (self.hwnd_btn_new, !self.is_busy),
            (self.hwnd_btn_from_current, !self.is_busy && has_adapter),
            (self.hwnd_btn_edit, !self.is_busy && has_sel),
            (self.hwnd_btn_duplicate, !self.is_busy && has_sel),
            (self.hwnd_btn_delete, !self.is_busy && has_sel),
            (self.hwnd_btn_restore, !self.is_busy && has_snap),
        ];

        // SAFETY: 無効化されるコントロールにフォーカスがある場合、直前にリストビューへ退避する。
        unsafe {
            let focused = GetFocus();
            for (hwnd, enable) in items {
                if hwnd == 0 {
                    continue;
                }
                if !enable && focused == hwnd && self.hwnd_list_profiles != 0 {
                    SetFocus(self.hwnd_list_profiles);
                }
                EnableWindow(hwnd, if enable { 1 } else { 0 });
            }
        }

        sync_menu_states(
            self.hmenu,
            &MenuSyncState {
                is_busy: self.is_busy,
                has_adapter,
                has_selection: has_sel,
                can_move_up: can_up,
                can_move_down: can_down,
                has_snapshot: has_snap,
                show_all: self.config.show_all_adapters,
                sound_enabled: self.config.sound_enabled,
                confirm_before_apply: self.config.confirm_before_apply,
            },
        );
        self.update_status_right();
    }

    /// 進捗バー（通常進捗・非マーキー）の表示状態と進捗値を更新する。
    pub fn set_progress_visible(&self, visible: bool, pos: i32, max: i32) {
        if self.hwnd_progress == 0 {
            return;
        }
        // SAFETY: msctls_progress32 の範囲・現在値・可視状態を更新する。
        unsafe {
            if visible {
                SendMessageW(self.hwnd_progress, PBM_SETRANGE32, 0, max.max(1) as isize);
                SendMessageW(
                    self.hwnd_progress,
                    PBM_SETPOS,
                    pos.clamp(0, max.max(1)) as usize,
                    0,
                );
                ShowWindow(self.hwnd_progress, SW_SHOW);
            } else {
                ShowWindow(self.hwnd_progress, SW_HIDE);
            }
        }
    }

    /// アダプタコンボ変更時の設定保存を 300ms デバウンス予約する。
    pub fn schedule_config_save_debounced(&self) {
        if self.hwnd_main == 0 {
            return;
        }
        // SAFETY: 既存タイマーを上書きして 300ms 後に WM_TIMER を発火させる。
        unsafe {
            SetTimer(
                self.hwnd_main,
                TIMER_SAVE_CONFIG_DEBOUNCE,
                300,
                std::ptr::null(),
            );
        }
    }

    /// 全子コントロールの一覧ハンドルを返す（フォント更新用）。
    pub fn all_child_hwnds(&self) -> [HWND; 19] {
        [
            self.hwnd_lbl_adapter,
            self.hwnd_combo_adapter,
            self.hwnd_btn_refresh,
            self.hwnd_lbl_current,
            self.hwnd_edit_current,
            self.hwnd_lbl_filter,
            self.hwnd_edit_filter,
            self.hwnd_btn_filter_clear,
            self.hwnd_lbl_profiles,
            self.hwnd_list_profiles,
            self.hwnd_btn_apply,
            self.hwnd_btn_new,
            self.hwnd_btn_from_current,
            self.hwnd_btn_edit,
            self.hwnd_btn_duplicate,
            self.hwnd_btn_delete,
            self.hwnd_btn_restore,
            self.hwnd_progress,
            self.hwnd_status,
        ]
    }

    /// DPI 変更時に新フォントを全コントロールへ適用してから旧フォントを破棄する（win32-rust-gui.md §9 準拠）。
    pub fn on_dpi_changed(&mut self, new_dpi: u32) {
        self.dpi = new_dpi;
        self.last_listview_auto_width = 0;
        let new_font = create_ui_font(new_dpi);
        if new_font != 0 {
            let old_font = self.hfont;
            self.hfont = new_font;
            // SAFETY: 先に全子コントロールへ新フォントを割り当ててから旧フォントを DeleteObject する。
            unsafe {
                for hwnd in self.all_child_hwnds() {
                    if hwnd != 0 {
                        SendMessageW(hwnd, WM_SETFONT, new_font as usize, 1);
                    }
                }
                if old_font != 0 {
                    DeleteObject(old_font);
                }
            }
        }
    }

    /// システム設定・フォント変更時に現在 DPI で UI フォントを再生成する。
    pub fn refresh_ui_font(&mut self) {
        self.on_dpi_changed(self.dpi);
    }

    pub fn format_window_title(&self) -> String {
        format_window_title(self.is_admin).to_string()
    }

    pub fn new_initial(params: AppInitParams) -> Self {
        Self {
            hwnd_main: params.hwnd_main,
            hmenu: params.hmenu,
            hfont: params.hfont,
            dpi: params.dpi,
            is_admin: is_elevated_admin(),
            data_dir: params.data_dir,
            is_fallback_dir: params.is_fallback_dir,
            config: params.config,
            store: params.store,
            snapshot_history: params.snapshot_history,
            adapters: Vec::new(),
            selected_adapter_idx: None,
            is_busy: false,
            active_operation: None,
            worker_rx: None,
            adapter_rx: None,
            adapter_loading: false,
            pending_adapter_refresh: None,
            filter_query: String::new(),
            filtered_indices: Vec::new(),
            last_status_left: String::new(),
            hwnd_lbl_adapter: 0,
            hwnd_combo_adapter: 0,
            hwnd_btn_refresh: 0,
            hwnd_lbl_current: 0,
            hwnd_edit_current: 0,
            hwnd_lbl_filter: 0,
            hwnd_edit_filter: 0,
            hwnd_btn_filter_clear: 0,
            hwnd_lbl_profiles: 0,
            hwnd_list_profiles: 0,
            hwnd_btn_apply: 0,
            hwnd_btn_new: 0,
            hwnd_btn_from_current: 0,
            hwnd_btn_edit: 0,
            hwnd_btn_duplicate: 0,
            hwnd_btn_delete: 0,
            hwnd_btn_restore: 0,
            hwnd_progress: 0,
            hwnd_status: 0,
            last_listview_auto_width: 0,
            last_focused_hwnd: 0,
        }
    }

    /// `config.ini` を保存し、失敗時はエラーログ記録とステータスバー警告を行う。
    pub fn save_config_silently(&mut self) {
        if let Err(e) = self.config.save_to_path(&self.config_path()) {
            write_error_log(&format!("config.ini 保存失敗: {e}"));
            self.set_status(&format!("設定の保存に失敗しました: {e}"), false);
        }
    }

    pub fn format_apply_report_body(report: &ApplyReport) -> String {
        let mut out = report.summary.clone();
        if !report.details.is_empty() {
            out.push_str("\r\n\r\n詳細:\r\n");
            for line in &report.details {
                out.push_str("- ");
                out.push_str(line);
                out.push_str("\r\n");
            }
        }
        out
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

pub fn set_app_state(state: AppState) {
    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });
}

pub fn take_app_state() -> Option<AppState> {
    APP_STATE.with(|cell| cell.borrow_mut().take())
}

pub fn with_state<R>(f: impl FnOnce(&AppState) -> R) -> Option<R> {
    APP_STATE.with(|cell| cell.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
}

pub fn with_state_mut<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    APP_STATE.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut g| g.as_mut().map(f))
    })
}
