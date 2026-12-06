//! メインウィンドウプロシージャ（`catch_unwind` ABI 境界保護・レイアウト・イベント処理）。

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::actions;
use super::controls::{
    IDC_BTN_APPLY, IDC_BTN_DELETE, IDC_BTN_DUPLICATE, IDC_BTN_EDIT, IDC_BTN_FROM_CURRENT,
    IDC_BTN_NEW, IDC_BTN_REFRESH, IDC_BTN_RESTORE, IDC_COMBO_ADAPTER, IDC_LIST_PROFILES,
    IDM_EDIT_DELETE, IDM_EDIT_DUPLICATE, IDM_EDIT_EDIT, IDM_EDIT_FROM_CURRENT, IDM_EDIT_MOVE_DOWN,
    IDM_EDIT_MOVE_UP, IDM_EDIT_NEW, IDM_FILE_APPLY, IDM_FILE_EXIT, IDM_FILE_EXPORT,
    IDM_FILE_IMPORT, IDM_FILE_RESTORE, IDM_HELP_ABOUT, IDM_HELP_SHORTCUTS, IDM_NET_COPY_CURRENT,
    IDM_NET_REFRESH, IDM_NET_SHOW_ALL, IDM_TOOL_CONFIRM, IDM_TOOL_OPEN_DIR, IDM_TOOL_SOUND,
    build_context_menu,
};
use super::ffi::{
    BN_CLICKED, CBN_SELCHANGE, COLOR_BTNFACE, COLOR_WINDOWTEXT, DefWindowProcW, DeleteObject,
    DestroyMenu, DestroyWindow, GetCursorPos, GetMonitorInfoW, GetSysColor, GetSysColorBrush,
    GetWindowRect, HWND, IsZoomed, LPARAM, LRESULT, LVN_ITEMCHANGED, MB_ICONWARNING, MINMAXINFO,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, NM_DBLCLK, NMHDR, NMLISTVIEW, POINT,
    PostQuitMessage, RECT, SIZE_MINIMIZED, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetBkMode,
    SetTextColor, SetWindowPos, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TRANSPARENT, TrackPopupMenu, UINT,
    WM_APP_APPLY_DONE, WM_APP_APPLY_PROGRESS, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_GETMINMAXINFO, WM_NOTIFY, WM_SIZE, WPARAM,
};
use super::helpers::{scale_dpi, show_message_box};
use super::layout::relayout;
use super::state::{take_app_state, with_state, with_state_mut};

pub unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let res = catch_unwind(AssertUnwindSafe(|| {
        handle_message(hwnd, msg, wparam, lparam)
    }));
    match res {
        Ok(r) => r,
        Err(_) => {
            // SAFETY: ABI 境界を越えるパニックを防ぎ既定プロシージャへ委譲。
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_message(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as isize;
            // SAFETY: 静的ラベル描画用システム色設定。
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
                return GetSysColorBrush(COLOR_BTNFACE);
            }
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = with_state(|s| s.dpi).unwrap_or(96);
                let mut min_w = scale_dpi(780, dpi);
                let mut min_h = scale_dpi(540, dpi);
                // SAFETY: ワークエリア寸法に収まるようクランプ。
                unsafe {
                    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cb_size: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if hmon != 0 && GetMonitorInfoW(hmon, &raw mut mi) != 0 {
                        let work_w = mi.rc_work.right - mi.rc_work.left;
                        let work_h = mi.rc_work.bottom - mi.rc_work.top;
                        min_w = min_w.min(work_w);
                        min_h = min_h.min(work_h);
                    }
                    let mmi = &mut *(lparam as *mut MINMAXINFO);
                    mmi.pt_min_track_size.x = min_w;
                    mmi.pt_min_track_size.y = min_h;
                }
            }
            return 0;
        }
        WM_SIZE => {
            if wparam != SIZE_MINIMIZED {
                with_state(relayout);
            }
            return 0;
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam & 0xFFFF) as u32;
            with_state_mut(|s| s.on_dpi_changed(new_dpi));
            if lparam != 0 {
                // SAFETY: Windows が提案する DPI 追従矩形を適用する。
                unsafe {
                    let rc = &*(lparam as *const RECT);
                    SetWindowPos(
                        hwnd,
                        0,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            with_state(relayout);
            return 0;
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
            if lparam != 0 {
                if id == IDC_COMBO_ADAPTER && notify_code == CBN_SELCHANGE {
                    actions::on_adapter_combo_changed();
                    return 0;
                }
                if notify_code == BN_CLICKED {
                    dispatch_command(hwnd, id);
                    return 0;
                }
            } else {
                dispatch_command(hwnd, id);
                return 0;
            }
        }
        WM_NOTIFY => {
            if lparam != 0 {
                // SAFETY: WM_NOTIFY の lparam は NMHDR ポインタ。
                let hdr = unsafe { &*(lparam as *const NMHDR) };
                if hdr.id_from == IDC_LIST_PROFILES {
                    match hdr.code {
                        LVN_ITEMCHANGED => {
                            let _ = unsafe { &*(lparam as *const NMLISTVIEW) };
                            with_state(|s| s.sync_controls_and_menu());
                        }
                        NM_DBLCLK => {
                            actions::action_edit_profile();
                        }
                        _ => {}
                    }
                }
            }
            return 0;
        }
        WM_CONTEXTMENU => {
            let target_hwnd = wparam as isize;
            let info = with_state(|s| {
                if target_hwnd != s.hwnd_list_profiles || s.is_busy {
                    return None;
                }
                let sel = s.selected_profile_index();
                Some((
                    s.hwnd_main,
                    s.hwnd_list_profiles,
                    sel.is_some(),
                    sel.is_some_and(|i| i > 0),
                    sel.is_some_and(|i| i + 1 < s.store.profiles.len()),
                ))
            })
            .flatten();

            if let Some((main_hwnd, list_hwnd, has_sel, can_up, can_down)) = info {
                let (mut x, mut y) = (
                    (lparam & 0xFFFF) as i16 as i32,
                    ((lparam >> 16) & 0xFFFF) as i16 as i32,
                );
                // キーボード起動（-1, -1）時はリストビュー中央付近に表示
                if x == -1 && y == -1 {
                    let mut rc = RECT::default();
                    // SAFETY: リストビュー矩形取得。
                    unsafe {
                        GetWindowRect(list_hwnd, &raw mut rc);
                    }
                    x = (rc.left + rc.right) / 2;
                    y = (rc.top + rc.bottom) / 2;
                } else {
                    let mut pt = POINT::default();
                    // SAFETY: カーソル座標確認。
                    unsafe {
                        if GetCursorPos(&raw mut pt) != 0 {
                            x = pt.x;
                            y = pt.y;
                        }
                    }
                }
                let popup = build_context_menu(has_sel, can_up, can_down);
                // SAFETY: ポップアップメニューを表示し直後に確実に破棄する。
                unsafe {
                    TrackPopupMenu(
                        popup,
                        TPM_LEFTALIGN | TPM_RIGHTBUTTON,
                        x,
                        y,
                        0,
                        main_hwnd,
                        std::ptr::null(),
                    );
                    DestroyMenu(popup);
                }
                return 0;
            }
        }
        WM_APP_APPLY_PROGRESS | WM_APP_APPLY_DONE => {
            actions::drain_worker_events();
            return 0;
        }
        WM_CLOSE => {
            let is_busy = with_state(|s| s.is_busy).unwrap_or(false);
            if is_busy {
                show_message_box(
                    hwnd,
                    "処理中",
                    "ネットワーク設定の適用または復元を実行中です。完了してから終了してください。",
                    MB_ICONWARNING,
                );
                return 0;
            }
            with_state_mut(|s| {
                // SAFETY: ウィンドウ位置・最大化状態を保存。
                unsafe {
                    s.config.window_maximized = IsZoomed(hwnd) != 0;
                    if !s.config.window_maximized {
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &raw mut rc) != 0 {
                            s.config.window_width = rc.right - rc.left;
                            s.config.window_height = rc.bottom - rc.top;
                        }
                    }
                }
                s.save_config_silently();
            });
            // SAFETY: ウィンドウ破棄。
            unsafe {
                DestroyWindow(hwnd);
            }
            return 0;
        }
        WM_DESTROY => {
            if let Some(state) = take_app_state()
                && state.hfont != 0
            {
                // SAFETY: 保持していた GDI フォントを破棄する。
                unsafe {
                    DeleteObject(state.hfont);
                }
            }
            // SAFETY: メッセージループ終了。
            unsafe {
                PostQuitMessage(0);
            }
            return 0;
        }
        _ => {}
    }

    // SAFETY: 未処理メッセージは OS 既定へ委譲。
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn dispatch_command(hwnd: HWND, id: usize) {
    match id {
        IDM_FILE_APPLY | IDC_BTN_APPLY => actions::action_apply_selected_profile(),
        IDM_FILE_RESTORE | IDC_BTN_RESTORE => actions::action_restore_last_snapshot(),
        IDM_FILE_IMPORT => actions::action_import_profiles(),
        IDM_FILE_EXPORT => actions::action_export_profiles(),
        IDM_FILE_EXIT => {
            // SAFETY: 終了要求。
            unsafe {
                SendMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        IDM_EDIT_NEW | IDC_BTN_NEW => actions::action_new_profile(false),
        IDM_EDIT_FROM_CURRENT | IDC_BTN_FROM_CURRENT => actions::action_new_profile(true),
        IDM_EDIT_EDIT | IDC_BTN_EDIT => actions::action_edit_profile(),
        IDM_EDIT_DUPLICATE | IDC_BTN_DUPLICATE => actions::action_duplicate_profile(),
        IDM_EDIT_MOVE_UP => actions::action_move_profile(true),
        IDM_EDIT_MOVE_DOWN => actions::action_move_profile(false),
        IDM_EDIT_DELETE | IDC_BTN_DELETE => actions::action_delete_profile(),
        IDM_NET_REFRESH | IDC_BTN_REFRESH => actions::refresh_adapters(true),
        IDM_NET_SHOW_ALL => actions::action_toggle_show_all_adapters(),
        IDM_NET_COPY_CURRENT => actions::action_copy_current_adapter(),
        IDM_TOOL_SOUND => actions::action_toggle_sound(),
        IDM_TOOL_CONFIRM => actions::action_toggle_confirm(),
        IDM_TOOL_OPEN_DIR => actions::action_open_data_dir(),
        IDM_HELP_SHORTCUTS => actions::action_show_shortcuts(),
        IDM_HELP_ABOUT => actions::action_show_about(),
        _ => {}
    }
}
