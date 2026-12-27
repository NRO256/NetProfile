//! Win32 GUI アプリケーション初期化・メインウィンドウ構築・メッセージループ。

pub mod a11y;
pub mod actions;
pub mod cli_apply;
pub mod controls;
pub mod dialogs;
pub mod ffi;
pub mod helpers;
pub mod layout;
pub mod shortcuts;
pub mod state;
pub mod theme;
pub mod wndproc;

use netprofile_lib::config::{AppConfig, ProfileStore, SnapshotHistory, resolve_data_dir};

use controls::{
    IDC_BTN_APPLY, IDC_BTN_DELETE, IDC_BTN_DUPLICATE, IDC_BTN_EDIT, IDC_BTN_FILTER_CLEAR,
    IDC_BTN_FROM_CURRENT, IDC_BTN_NEW, IDC_BTN_REFRESH, IDC_BTN_RESTORE, IDC_COMBO_ADAPTER,
    IDC_EDIT_CURRENT, IDC_EDIT_FILTER, IDC_LBL_ADAPTER, IDC_LBL_CURRENT, IDC_LBL_FILTER,
    IDC_LBL_PROFILES, IDC_LIST_PROFILES, IDC_PROGRESS, IDC_STATUSBAR, build_main_menu,
};
use ffi::{
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CBS_DROPDOWNLIST, CBS_HASSTRINGS, COINIT_APARTMENTTHREADED,
    COLOR_BTNFACE, CS_HREDRAW, CS_VREDRAW, CloseHandle, CoInitializeEx, CoUninitialize,
    CreateMutexW, CreateWindowExW, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DispatchMessageW,
    EM_SETCUEBANNER, EM_SETLIMITTEXT, ERROR_ALREADY_EXISTS, ES_AUTOHSCROLL, ES_AUTOVSCROLL,
    ES_LEFT, ES_MULTILINE, ES_READONLY, FindWindowW, GetLastActivePopup, GetLastError, GetMessageW,
    GetModuleHandleW, GetMonitorInfoW, HANDLE, HWND, ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES,
    ICC_PROGRESS_CLASS, ICC_TAB_CLASSES, IDC_ARROW, INITCOMMONCONTROLSEX, InitCommonControlsEx,
    IsDialogMessageW, IsIconic, LOAD_LIBRARY_SEARCH_SYSTEM32, LVCF_FMT, LVCF_SUBITEM, LVCF_TEXT,
    LVCF_WIDTH, LVCFMT_LEFT, LVCOLUMNW, LVM_INSERTCOLUMNW, LVM_SETEXTENDEDLISTVIEWSTYLE,
    LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT, LVS_EX_GRIDLINES, LVS_OWNERDATA, LVS_REPORT,
    LVS_SHOWSELALWAYS, LVS_SINGLESEL, LoadCursorW, MB_ICONWARNING, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MSG, MonitorFromRect, MonitorFromWindow, RECT, RegisterClassExW, SBARS_SIZEGRIP,
    SS_LEFT, SW_HIDE, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SendMessageW,
    SetDefaultDllDirectories, SetFocus, SetForegroundWindow, SetProcessDpiAwarenessContext,
    ShowWindow, TranslateMessage, UpdateWindow, WM_SETFONT, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use helpers::{
    get_window_dpi, install_readonly_multiline_tab_subclass, scale_dpi, set_sound_enabled,
    show_message_box, to_wide,
};
use layout::relayout;
use shortcuts::handle_pre_translate_key;
use state::{AppInitParams, AppState, format_window_title, set_app_state, with_state_mut};
use theme::{
    apply_control_theme, apply_explorer_theme, apply_window_dark_titlebar, create_ui_font,
    install_listview_header_dark_subclass, install_statusbar_dark_subclass, load_app_icons,
    refresh_theme_snapshot,
};
use wndproc::main_wnd_proc;

const MAIN_WINDOW_CLASS: &str = "NetProfileMainWindowClass";
const SINGLE_INSTANCE_MUTEX: &str = r"Local\NetProfile_SingleInstance_Mutex";

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: CreateMutexW で確保した Mutex ハンドルを解放する。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// 名前付き Mutex による多重起動防止。既存インスタンスがある場合は既存ウィンドウを前面化して `None` を返す。
pub fn try_acquire_single_instance(allow_multi: bool) -> Option<SingleInstanceGuard> {
    if allow_multi {
        return Some(SingleInstanceGuard(0));
    }
    let mutex_w = to_wide(SINGLE_INSTANCE_MUTEX);
    // SAFETY: 現ユーザーセッションスコープの名前付き Mutex を取得する。
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 0, mutex_w.as_ptr()) };
    if handle == 0 {
        return Some(SingleInstanceGuard(0));
    }
    // SAFETY: 直前の CreateMutexW が既存 Mutex を開いたか確認する。
    let err = unsafe { GetLastError() };
    if err == ERROR_ALREADY_EXISTS {
        // SAFETY: 既存ウィンドウを復元・前面化してからハンドルを閉じて終了させる。
        unsafe {
            CloseHandle(handle);
            let cls_w = to_wide(MAIN_WINDOW_CLASS);
            let existing = FindWindowW(cls_w.as_ptr(), std::ptr::null());
            if existing != 0 {
                if IsIconic(existing) != 0 {
                    ShowWindow(existing, SW_RESTORE);
                }
                let popup = GetLastActivePopup(existing);
                let target = if popup != 0 { popup } else { existing };
                SetForegroundWindow(target);
            }
        }
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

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

/// プログラム開始直後のセキュリティ・DPI 初期化。
pub fn init_process_security_and_dpi() {
    // SAFETY: プロセス初期化時に DLL 検索パス制限と PerMonitorV2 DPI を有効化する。
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn run_app() -> Result<(), String> {
    // SAFETY: COM STA 初期化と Common Controls 初期化。
    let _com = unsafe {
        let hr = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        ComGuard(hr >= 0)
    };
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dw_size: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dw_icc: ICC_LISTVIEW_CLASSES | ICC_BAR_CLASSES | ICC_PROGRESS_CLASS | ICC_TAB_CLASSES,
        };
        InitCommonControlsEx(&raw const icc);
    }

    let (data_dir, is_fallback_dir) = resolve_data_dir();
    let config = AppConfig::load_from_path(&data_dir.join("config.ini"));
    let (store, startup_diag) = ProfileStore::load_from_path(&data_dir.join("profiles.ini"));
    let snapshot_history = SnapshotHistory::load_from_path(&data_dir.join("last_snapshot.ini"));
    set_sound_enabled(config.sound_enabled);
    refresh_theme_snapshot();

    let (app_icon_big, app_icon_sm) = load_app_icons();
    let cls = to_wide(MAIN_WINDOW_CLASS);
    // SAFETY: メインウィンドウクラスの登録。
    let hinst = unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSEXW {
            cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfn_wnd_proc: Some(main_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinst,
            h_icon: app_icon_big,
            h_cursor: LoadCursorW(0, IDC_ARROW as *const u16),
            hbr_background: (COLOR_BTNFACE + 1) as isize,
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: cls.as_ptr(),
            h_icon_sm: app_icon_sm,
        };
        if RegisterClassExW(&raw const wc) == 0 {
            return Err("メインウィンドウクラスの登録に失敗しました。".to_string());
        }
        hinst
    };

    let init_w = config.window_width;
    let init_h = config.window_height;
    let title_w = to_wide(format_window_title(helpers::is_elevated_admin()));

    // SAFETY: メインウィンドウ生成。
    let hwnd_main = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            0,
            0,
            init_w,
            init_h,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        )
    };
    if hwnd_main == 0 {
        return Err("メインウィンドウの生成に失敗しました。".to_string());
    }
    apply_window_dark_titlebar(hwnd_main);

    // DPI 取得後に 96 DPI 論理サイズをスケーリングし、保存座標またはモニター中央へクランプ配置する。
    let dpi = get_window_dpi(hwnd_main);
    let phys_w = scale_dpi(init_w, dpi);
    let phys_h = scale_dpi(init_h, dpi);
    // SAFETY: MonitorFromRect / MonitorFromWindow の作業領域内にクランプ配置する。
    unsafe {
        let hmon = if let (Some(sx), Some(sy)) = (config.window_x, config.window_y) {
            let probe = RECT {
                left: sx,
                top: sy,
                right: sx + phys_w,
                bottom: sy + phys_h,
            };
            MonitorFromRect(&raw const probe, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(hwnd_main, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if hmon != 0 && GetMonitorInfoW(hmon, &raw mut mi) != 0 {
            let work = mi.rc_work;
            let w = phys_w.min(work.right - work.left);
            let h = phys_h.min(work.bottom - work.top);
            let (x, y) = if let (Some(sx), Some(sy)) = (config.window_x, config.window_y) {
                (
                    sx.clamp(work.left, (work.right - w).max(work.left)),
                    sy.clamp(work.top, (work.bottom - h).max(work.top)),
                )
            } else {
                (
                    work.left + ((work.right - work.left) - w) / 2,
                    work.top + ((work.bottom - work.top) - h) / 2,
                )
            };
            ffi::MoveWindow(hwnd_main, x, y, w, h, 0);
        }
    }

    let dpi = get_window_dpi(hwnd_main);
    let hmenu = build_main_menu(hwnd_main);
    let hfont = create_ui_font(dpi);
    let maximized = config.window_maximized;

    let mut state = AppState::new_initial(AppInitParams {
        hwnd_main,
        hmenu,
        hfont,
        dpi,
        data_dir,
        is_fallback_dir,
        config,
        store,
        snapshot_history,
    });
    create_child_controls(&mut state, hinst);
    relayout(&mut state);
    set_app_state(state);

    // 初期表示（ShowWindow を先行させ、アダプタ列挙は非同期実行して起動ブロックを防ぐ）
    with_state_mut(|s| {
        let sel = if s.store.profiles.is_empty() {
            None
        } else {
            Some(0)
        };
        actions::rebuild_profile_list(s, sel);
        s.sync_controls_and_menu();
        helpers::set_window_text(s.hwnd_main, &s.format_window_title());
        // SAFETY: 起動直後にプロファイル一覧へ初期フォーカス設定。
        unsafe {
            ShowWindow(
                s.hwnd_main,
                if maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOWNORMAL
                },
            );
            UpdateWindow(s.hwnd_main);
            SetFocus(s.hwnd_list_profiles);
        }
    });
    actions::refresh_adapters(false);

    if !startup_diag.is_empty() {
        let diag_count = startup_diag.len();
        with_state_mut(|s| {
            s.set_status(
                &format!("profiles.ini に {diag_count} 件の読み込みエラーがあり一部除外しました。"),
                true,
            );
        });
        let body = format!(
            "profiles.ini の読み込み時に {diag_count} 件の不正な項目が見つかったため、該当プロファイルを除外して起動しました。\r\n\r\n{}",
            startup_diag.join("\r\n")
        );
        show_message_box(hwnd_main, "プロファイル読み込み警告", &body, MB_ICONWARNING);
    }

    // メッセージループ（先行キーボードショートカット＋IsDialogMessageW）
    // SAFETY: 標準 Win32 メッセージループ。
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, 0, 0, 0) > 0 {
            if handle_pre_translate_key(&msg) {
                continue;
            }
            if IsDialogMessageW(hwnd_main, &raw mut msg) == 0 {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
    }

    Ok(())
}

fn create_child_controls(state: &mut AppState, hinst: isize) {
    let make = |class: &str, text: &str, style: u32, ex: u32, id: usize| -> HWND {
        let cls = to_wide(class);
        let txt = to_wide(text);
        // SAFETY: メインウィンドウ上に子コントロールを生成。
        unsafe {
            let h = CreateWindowExW(
                ex,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                100,
                24,
                state.hwnd_main,
                id as isize,
                hinst,
                std::ptr::null_mut(),
            );
            if h != 0 && state.hfont != 0 {
                SendMessageW(h, WM_SETFONT, state.hfont as usize, 0);
            }
            h
        }
    };

    state.hwnd_lbl_adapter = make(
        "STATIC",
        "対象ネットワークアダプタ(&I):",
        SS_LEFT,
        0,
        IDC_LBL_ADAPTER,
    );
    state.hwnd_combo_adapter = make(
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_VSCROLL | WS_TABSTOP,
        0,
        IDC_COMBO_ADAPTER,
    );
    state.hwnd_btn_refresh = make(
        "BUTTON",
        "更新(&R)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_REFRESH,
    );
    state.hwnd_lbl_current = make(
        "STATIC",
        "現在のネットワーク設定(&S):",
        SS_LEFT,
        0,
        IDC_LBL_CURRENT,
    );
    state.hwnd_edit_current = make(
        "EDIT",
        "",
        ES_LEFT | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_EDIT_CURRENT,
    );
    // SAFETY: 読み取り専用 EDIT の 32KB 制限解除。
    unsafe {
        SendMessageW(state.hwnd_edit_current, EM_SETLIMITTEXT, 0x7FFF_FFFE, 0);
    }
    install_readonly_multiline_tab_subclass(state.hwnd_edit_current);

    state.hwnd_lbl_filter = make("STATIC", "絞り込み(&K):", SS_LEFT, 0, IDC_LBL_FILTER);
    state.hwnd_edit_filter = make(
        "EDIT",
        "",
        ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_EDIT_FILTER,
    );
    let filter_cue = to_wide("名前・IP・DNS・メモで絞り込み (Ctrl+F / Escでクリア)");
    // SAFETY: 絞り込み EDIT の文字数上限と Cue Banner を設定する。
    unsafe {
        SendMessageW(state.hwnd_edit_filter, EM_SETLIMITTEXT, 128, 0);
        SendMessageW(
            state.hwnd_edit_filter,
            EM_SETCUEBANNER,
            0,
            filter_cue.as_ptr() as isize,
        );
    }
    state.hwnd_btn_filter_clear = make(
        "BUTTON",
        "クリア(&M)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_FILTER_CLEAR,
    );

    state.hwnd_lbl_profiles = make(
        "STATIC",
        "登録プロファイル一覧(&L):",
        SS_LEFT,
        0,
        IDC_LBL_PROFILES,
    );
    state.hwnd_list_profiles = make(
        "SysListView32",
        "",
        LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_OWNERDATA | WS_TABSTOP,
        WS_EX_CLIENTEDGE,
        IDC_LIST_PROFILES,
    );
    install_listview_header_dark_subclass(state.hwnd_list_profiles);
    // SAFETY: ListView 拡張スタイルおよび 5 列ヘッダー追加。
    unsafe {
        let ex_lv = LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES | LVS_EX_DOUBLEBUFFER;
        SendMessageW(
            state.hwnd_list_profiles,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            ex_lv,
            ex_lv as isize,
        );
        let cols = [
            ("プロファイル名", 160),
            ("IPv4 設定", 210),
            ("IPv6 設定", 190),
            ("紐付けアダプタ", 140),
            ("メモ", 160),
        ];
        for (i, (title, w)) in cols.iter().enumerate() {
            let mut title_w = to_wide(title);
            let mut col = LVCOLUMNW {
                mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT | LVCF_SUBITEM,
                fmt: LVCFMT_LEFT,
                cx: scale_dpi(*w, state.dpi),
                psz_text: title_w.as_mut_ptr(),
                i_sub_item: i as i32,
                ..Default::default()
            };
            SendMessageW(
                state.hwnd_list_profiles,
                LVM_INSERTCOLUMNW,
                i,
                (&raw mut col) as isize,
            );
        }
    }
    apply_explorer_theme(state.hwnd_list_profiles);

    state.hwnd_btn_apply = make(
        "BUTTON",
        "適用(&A)",
        BS_DEFPUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_APPLY,
    );
    state.hwnd_btn_new = make(
        "BUTTON",
        "新規(&N)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_NEW,
    );
    state.hwnd_btn_from_current = make(
        "BUTTON",
        "現在値から作成(&C)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_FROM_CURRENT,
    );
    state.hwnd_btn_edit = make(
        "BUTTON",
        "編集(&E)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_EDIT,
    );
    state.hwnd_btn_duplicate = make(
        "BUTTON",
        "複製(&D)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_DUPLICATE,
    );
    state.hwnd_btn_delete = make(
        "BUTTON",
        "削除(&X)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_DELETE,
    );
    state.hwnd_btn_restore = make(
        "BUTTON",
        "直前へ戻す(&Z)",
        BS_PUSHBUTTON | WS_TABSTOP,
        0,
        IDC_BTN_RESTORE,
    );
    state.hwnd_progress = make("msctls_progress32", "", 0, 0, IDC_PROGRESS);
    // SAFETY: 進捗バーは適用・復元処理中のみ表示する。
    unsafe {
        ShowWindow(state.hwnd_progress, SW_HIDE);
    }
    state.hwnd_status = make("msctls_statusbar32", "", SBARS_SIZEGRIP, 0, IDC_STATUSBAR);
    install_statusbar_dark_subclass(state.hwnd_status);

    for hwnd in [
        state.hwnd_combo_adapter,
        state.hwnd_btn_refresh,
        state.hwnd_edit_current,
        state.hwnd_edit_filter,
        state.hwnd_btn_filter_clear,
        state.hwnd_btn_apply,
        state.hwnd_btn_new,
        state.hwnd_btn_from_current,
        state.hwnd_btn_edit,
        state.hwnd_btn_duplicate,
        state.hwnd_btn_delete,
        state.hwnd_btn_restore,
    ] {
        apply_control_theme(hwnd);
    }
}
