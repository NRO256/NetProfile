//! メインウィンドウプロシージャ（`catch_unwind` ABI 境界保護・イベント処理）。

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::actions;
use super::controls::{
    IDC_BTN_APPLY, IDC_BTN_DELETE, IDC_BTN_DUPLICATE, IDC_BTN_EDIT, IDC_BTN_FILTER_CLEAR,
    IDC_BTN_FROM_CURRENT, IDC_BTN_NEW, IDC_BTN_REFRESH, IDC_BTN_RESTORE, IDC_COMBO_ADAPTER,
    IDC_EDIT_FILTER, IDC_LIST_PROFILES, IDM_EDIT_DELETE, IDM_EDIT_DUPLICATE, IDM_EDIT_EDIT,
    IDM_EDIT_FROM_CURRENT, IDM_EDIT_MOVE_DOWN, IDM_EDIT_MOVE_UP, IDM_EDIT_NEW, IDM_FILE_APPLY,
    IDM_FILE_COPY_APPLY_CMD, IDM_FILE_CREATE_SHORTCUT, IDM_FILE_EXIT, IDM_FILE_EXPORT,
    IDM_FILE_IMPORT, IDM_FILE_RESTORE, IDM_HELP_ABOUT, IDM_HELP_PORTAL, IDM_HELP_RELEASE,
    IDM_HELP_SHORTCUTS, IDM_NET_COPY_CURRENT, IDM_NET_REFRESH, IDM_NET_SHOW_ALL, IDM_TOOL_CONFIRM,
    IDM_TOOL_OPEN_DIR, IDM_TOOL_SOUND, build_context_menu,
};
use super::ffi::{
    BN_CLICKED, CBN_SELCHANGE, CDDS_POSTPAINT, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_NOTIFYPOSTPAINT,
    ClientToScreen, DC_HASDEFID, DM_GETDEFID, DT_CENTER, DT_NOPREFIX, DT_WORDBREAK, DefWindowProcW,
    DeleteObject, DestroyMenu, DestroyWindow, DrawTextW, EN_CHANGE, GetClientRect, GetCursorPos,
    GetFocus, GetMonitorInfoW, GetWindowPlacement, GetWindowRect, HWND, InvalidateRect, IsChild,
    IsIconic, IsWindow, IsWindowEnabled, IsWindowVisible, IsZoomed, KillTimer, LPARAM, LRESULT,
    LVIF_STATE, LVIR_BOUNDS, LVIS_SELECTED, LVM_ENSUREVISIBLE, LVM_GETHEADER, LVM_GETITEMCOUNT,
    LVM_GETITEMRECT, LVN_GETDISPINFOW, LVN_ITEMCHANGED, MB_ICONWARNING, MINMAXINFO,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow, NM_CUSTOMDRAW,
    NM_DBLCLK, NMCUSTOMDRAW, NMHDR, NMITEMACTIVATE, NMLISTVIEW, POINT, PostQuitMessage, RECT,
    SIZE_MINIMIZED, SW_SHOWMAXIMIZED, SWP_NOACTIVATE, SWP_NOZORDER, SelectObject, SendMessageW,
    SetBkMode, SetFocus, SetTextColor, SetTimer, SetWindowPos, TIMER_FILTER_DEBOUNCE,
    TIMER_SAVE_CONFIG_DEBOUNCE, TPM_LEFTALIGN, TPM_RIGHTBUTTON, TRANSPARENT, TrackPopupMenu, UINT,
    WA_INACTIVE, WINDOWPLACEMENT, WM_ACTIVATE, WM_APP_ADAPTERS_LOADED, WM_APP_APPLY_DONE,
    WM_APP_APPLY_PROGRESS, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_NOTIFY, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE,
    WM_TIMER, WPARAM, WPF_RESTORETOMAXIMIZED,
};
use super::helpers::{scale_dpi, show_message_box, stop_all_sounds, to_wide, unscale_dpi};
use super::layout::relayout;
use super::state::{take_app_state, with_state, with_state_mut};
use super::theme::{
    apply_control_theme, apply_explorer_theme, apply_window_dark_titlebar, cleanup_theme_brushes,
    current_theme_snapshot, handle_theme_ctlcolor, handle_theme_erase_bkgnd,
    is_relevant_setting_change, refresh_theme_snapshot,
};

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
        DM_GETDEFID => {
            // ListView フォーカス時のみ Enter 適用ボタンを既定ボタンとして応答する。
            let is_lv_focused = with_state(|s| {
                // SAFETY: 現在フォーカス先と ListView を比較する。
                unsafe { !s.is_busy && GetFocus() == s.hwnd_list_profiles }
            })
            .unwrap_or(false);
            if is_lv_focused {
                return ((DC_HASDEFID << 16) | (IDC_BTN_APPLY & 0xFFFF)) as LRESULT;
            }
            return 0;
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) == WA_INACTIVE {
                // SAFETY: 非アクティブ化直前の子コントロールフォーカスを退避する。
                let focused = unsafe { GetFocus() };
                if focused != 0 && unsafe { focused == hwnd || IsChild(hwnd, focused) != 0 } {
                    with_state_mut(|s| {
                        s.last_focused_hwnd = focused;
                    });
                }
            }
        }
        WM_SETFOCUS => {
            let target = with_state(|s| {
                let saved = s.last_focused_hwnd;
                // SAFETY: 退避先コントロールが現在も有効かつ表示中なら復元する。
                unsafe {
                    if saved != 0
                        && IsWindow(saved) != 0
                        && IsWindowEnabled(saved) != 0
                        && IsWindowVisible(saved) != 0
                    {
                        saved
                    } else {
                        s.hwnd_list_profiles
                    }
                }
            })
            .unwrap_or(0);
            if target != 0 {
                // SAFETY: 退避先またはリストビューへフォーカスを復元する。
                unsafe {
                    SetFocus(target);
                }
                return 0;
            }
        }
        WM_ERASEBKGND => {
            if let Some(r) = handle_theme_erase_bkgnd(hwnd, wparam) {
                return r;
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
            let is_ro_edit = msg == WM_CTLCOLORSTATIC
                && with_state(|s| s.hwnd_edit_current == lparam).unwrap_or(false);
            if let Some(r) = handle_theme_ctlcolor(msg, wparam, is_ro_edit) {
                return r;
            }
        }
        WM_GETMINMAXINFO => {
            on_get_min_max_info(hwnd, lparam);
            return 0;
        }
        WM_SIZE => {
            if wparam != SIZE_MINIMIZED {
                with_state_mut(relayout);
            }
            return 0;
        }
        WM_DPICHANGED => {
            on_dpi_changed(hwnd, wparam, lparam);
            return 0;
        }
        WM_SYSCOLORCHANGE => {
            on_theme_or_setting_changed(hwnd);
            // OS 標準コントロールのシステム色キャッシュ更新のため DefWindowProcW へも委譲する。
        }
        WM_SETTINGCHANGE => {
            if is_relevant_setting_change(lparam) {
                on_theme_or_setting_changed(hwnd);
            }
        }
        WM_COMMAND => {
            if on_command(hwnd, wparam, lparam) {
                return 0;
            }
        }
        WM_NOTIFY => {
            if let Some(r) = on_notify(lparam) {
                return r;
            }
            return 0;
        }
        WM_CONTEXTMENU => {
            if on_context_menu(wparam, lparam) {
                return 0;
            }
        }
        WM_TIMER => {
            if wparam == TIMER_SAVE_CONFIG_DEBOUNCE {
                // SAFETY: デバウンスタイマーを解除してから config.ini を保存する。
                unsafe {
                    KillTimer(hwnd, TIMER_SAVE_CONFIG_DEBOUNCE);
                }
                with_state_mut(|s| s.save_config_silently());
                return 0;
            }
            if wparam == TIMER_FILTER_DEBOUNCE {
                actions::apply_filter_from_edit(true);
                return 0;
            }
        }
        WM_APP_ADAPTERS_LOADED => {
            actions::drain_adapter_load_events();
            return 0;
        }
        WM_APP_APPLY_PROGRESS | WM_APP_APPLY_DONE => {
            actions::drain_worker_events();
            return 0;
        }
        WM_CLOSE => {
            on_close(hwnd);
            return 0;
        }
        WM_DESTROY => {
            on_destroy();
            return 0;
        }
        _ => {}
    }

    // SAFETY: 未処理メッセージは OS 既定へ委譲。
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn on_get_min_max_info(hwnd: HWND, lparam: LPARAM) {
    if lparam == 0 {
        return;
    }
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

fn on_dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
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
    with_state_mut(relayout);
}

fn on_theme_or_setting_changed(hwnd: HWND) {
    refresh_theme_snapshot();
    apply_window_dark_titlebar(hwnd);
    with_state_mut(|s| {
        apply_explorer_theme(s.hwnd_list_profiles);
        for ctrl in [
            s.hwnd_combo_adapter,
            s.hwnd_btn_refresh,
            s.hwnd_edit_current,
            s.hwnd_edit_filter,
            s.hwnd_btn_filter_clear,
            s.hwnd_btn_apply,
            s.hwnd_btn_new,
            s.hwnd_btn_from_current,
            s.hwnd_btn_edit,
            s.hwnd_btn_duplicate,
            s.hwnd_btn_delete,
            s.hwnd_btn_restore,
        ] {
            apply_control_theme(ctrl);
        }
        s.refresh_ui_font();
        relayout(s);
        if s.hwnd_status != 0 {
            // SAFETY: ダーク描画サブクラス付きステータスバーの再描画を促す。
            unsafe {
                InvalidateRect(s.hwnd_status, std::ptr::null(), 1);
            }
        }
    });
    // SAFETY: システム色・テーマ変更後にウィンドウ全体を再描画する。
    unsafe {
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

fn on_command(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> bool {
    let id = wparam & 0xFFFF;
    let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
    if lparam != 0 {
        if id == IDC_COMBO_ADAPTER && notify_code == CBN_SELCHANGE {
            actions::on_adapter_combo_changed();
            return true;
        }
        if id == IDC_EDIT_FILTER && notify_code == EN_CHANGE {
            // SAFETY: 120ms デバウンスタイマーで絞り込みを再評価する。
            unsafe {
                SetTimer(hwnd, TIMER_FILTER_DEBOUNCE, 120, std::ptr::null());
            }
            return true;
        }
        if notify_code == BN_CLICKED {
            dispatch_command(hwnd, id);
            return true;
        }
        false
    } else {
        dispatch_command(hwnd, id);
        true
    }
}

fn on_notify(lparam: LPARAM) -> Option<LRESULT> {
    if lparam == 0 {
        return None;
    }
    // SAFETY: WM_NOTIFY の lparam は NMHDR ポインタ。
    let hdr = unsafe { &*(lparam as *const NMHDR) };
    if hdr.id_from == IDC_LIST_PROFILES {
        match hdr.code {
            NM_CUSTOMDRAW => {
                // SAFETY: NM_CUSTOMDRAW の lparam は NMCUSTOMDRAW ポインタ。
                let cd = unsafe { &*(lparam as *const NMCUSTOMDRAW) };
                if cd.dw_draw_stage == CDDS_PREPAINT {
                    return Some(CDRF_NOTIFYPOSTPAINT);
                }
                if cd.dw_draw_stage == CDDS_POSTPAINT {
                    let count = unsafe { SendMessageW(hdr.hwnd_from, LVM_GETITEMCOUNT, 0, 0) };
                    if count == 0 {
                        draw_empty_profiles_guidance(hdr.hwnd_from, cd.hdc);
                    }
                    return Some(CDRF_DODEFAULT);
                }
            }
            LVN_GETDISPINFOW => {
                actions::fill_listview_dispinfo(lparam);
                return Some(0);
            }
            LVN_ITEMCHANGED => {
                // SAFETY: LVN_ITEMCHANGED の lparam は NMLISTVIEW ポインタ。
                let nmlv = unsafe { &*(lparam as *const NMLISTVIEW) };
                if (nmlv.u_changed & LVIF_STATE) != 0
                    && ((nmlv.u_new_state ^ nmlv.u_old_state) & LVIS_SELECTED) != 0
                {
                    with_state(|s| s.sync_controls_and_menu());
                }
            }
            NM_DBLCLK => {
                // SAFETY: ListView の NM_DBLCLK は NMITEMACTIVATE ポインタを渡す。
                let act = unsafe { &*(lparam as *const NMITEMACTIVATE) };
                if act.i_item >= 0 {
                    actions::action_edit_profile();
                }
            }
            _ => {}
        }
    }
    None
}

fn draw_empty_profiles_guidance(hwnd_list: HWND, hdc: isize) {
    let mut rc = RECT::default();
    // SAFETY: ListView クライアント領域のヘッダー下に空状態ガイダンスを描画する。
    unsafe {
        if GetClientRect(hwnd_list, &raw mut rc) == 0 {
            return;
        }
        let header = SendMessageW(hwnd_list, LVM_GETHEADER, 0, 0);
        if header != 0 {
            let mut hrc = RECT::default();
            if GetWindowRect(header, &raw mut hrc) != 0 {
                rc.top += (hrc.bottom - hrc.top).max(24);
            }
        }
        let dpi = with_state(|s| s.dpi).unwrap_or(96);
        let pad = scale_dpi(16, dpi);
        rc.left += pad;
        rc.right -= pad;
        rc.top += scale_dpi(28, dpi);
        if rc.right <= rc.left || rc.bottom <= rc.top {
            return;
        }
        let snap = current_theme_snapshot();
        let font = with_state(|s| s.hfont).unwrap_or(0);
        let old_font = if font != 0 {
            SelectObject(hdc, font)
        } else {
            0
        };
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, snap.muted_text_color);
        let (is_filtered, has_any) =
            with_state(|s| (s.is_filter_active(), !s.store.profiles.is_empty()))
                .unwrap_or((false, false));
        let msg = to_wide(if is_filtered && has_any {
            "条件に一致するプロファイルがありません。\r\n絞り込み条件を変更するか、「クリア(M)」または Esc キーで解除してください。"
        } else {
            "登録されているプロファイルはありません。\r\n「新規(N)」または「現在値から作成(C)」から追加してください。"
        });
        DrawTextW(
            hdc,
            msg.as_ptr(),
            (msg.len().saturating_sub(1)) as i32,
            &raw mut rc,
            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
        );
        if old_font != 0 {
            SelectObject(hdc, old_font);
        }
    }
}

fn on_context_menu(wparam: WPARAM, lparam: LPARAM) -> bool {
    let target_hwnd = wparam as isize;
    let info = with_state(|s| {
        if target_hwnd != s.hwnd_list_profiles || s.is_busy {
            return None;
        }
        let filter_active = s.is_filter_active();
        let list_row = s.selected_list_row();
        let sel = s.selected_profile_index();
        Some((
            s.hwnd_main,
            s.hwnd_list_profiles,
            sel.is_some(),
            list_row,
            s.selected_adapter().is_some(),
            !filter_active && list_row.is_some_and(|i| i > 0),
            !filter_active && list_row.is_some_and(|i| i + 1 < s.store.profiles.len()),
        ))
    })
    .flatten();

    let Some((main_hwnd, list_hwnd, has_sel, list_row, has_adapter, can_up, can_down)) = info
    else {
        return false;
    };

    let (mut x, mut y) = (
        (lparam & 0xFFFF) as i16 as i32,
        ((lparam >> 16) & 0xFFFF) as i16 as i32,
    );
    // キーボード起動（-1, -1）時は選択行を可視化してクライアント領域内へクランプ表示する。
    if x == -1 && y == -1 {
        let mut positioned = false;
        if let Some(idx) = list_row {
            let mut item_rc = RECT {
                left: LVIR_BOUNDS,
                ..Default::default()
            };
            let mut client_rc = RECT::default();
            // SAFETY: 選択行をスクロール可視化してからクライアント矩形を取得し、領域内へクランプしてスクリーン座標へ変換する。
            unsafe {
                SendMessageW(list_hwnd, LVM_ENSUREVISIBLE, idx, 0);
                if SendMessageW(list_hwnd, LVM_GETITEMRECT, idx, (&raw mut item_rc) as isize) != 0 {
                    let mut pt = if GetClientRect(list_hwnd, &raw mut client_rc) != 0 {
                        let min_x = client_rc.left + 4;
                        let max_x = (client_rc.right - 4).max(min_x);
                        let min_y = client_rc.top + 4;
                        let max_y = (client_rc.bottom - 4).max(min_y);
                        POINT {
                            x: (item_rc.left + 24).clamp(min_x, max_x),
                            y: ((item_rc.top + item_rc.bottom) / 2).clamp(min_y, max_y),
                        }
                    } else {
                        POINT {
                            x: item_rc.left + 24,
                            y: (item_rc.top + item_rc.bottom) / 2,
                        }
                    };
                    if ClientToScreen(list_hwnd, &raw mut pt) != 0 {
                        x = pt.x;
                        y = pt.y;
                        positioned = true;
                    }
                }
            }
        }
        if !positioned {
            let mut rc = RECT::default();
            // SAFETY: リストビュー矩形取得。
            unsafe {
                GetWindowRect(list_hwnd, &raw mut rc);
            }
            x = (rc.left + rc.right) / 2;
            y = (rc.top + rc.bottom) / 2;
        }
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
    let popup = build_context_menu(has_sel, has_adapter, can_up, can_down);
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
    true
}

fn on_close(hwnd: HWND) {
    let is_busy = with_state(|s| s.is_busy).unwrap_or(false);
    if is_busy {
        show_message_box(
            hwnd,
            "処理中",
            "ネットワーク設定の適用または復元を実行中です。完了してから終了してください。",
            MB_ICONWARNING,
        );
        return;
    }
    with_state_mut(|s| {
        // SAFETY: 最小化時にも通常サイズおよび最大化状態を失わないよう GetWindowPlacement を保存する。
        unsafe {
            let is_zoomed = IsZoomed(hwnd) != 0;
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &raw mut wp) != 0 {
                s.config.window_maximized =
                    should_save_as_maximized(is_zoomed, wp.flags, wp.show_cmd);
                let phys_w = wp.rc_normal_position.right - wp.rc_normal_position.left;
                let phys_h = wp.rc_normal_position.bottom - wp.rc_normal_position.top;
                let (screen_x, screen_y) = if IsIconic(hwnd) == 0 && !is_zoomed {
                    let mut wr = RECT::default();
                    if GetWindowRect(hwnd, &raw mut wr) != 0 {
                        (wr.left, wr.top)
                    } else {
                        work_area_rect_to_screen_pos(&wp.rc_normal_position)
                    }
                } else {
                    work_area_rect_to_screen_pos(&wp.rc_normal_position)
                };
                s.config.window_x = Some(screen_x);
                s.config.window_y = Some(screen_y);
                s.config.window_width = unscale_dpi(phys_w, s.dpi).max(780);
                s.config.window_height = unscale_dpi(phys_h, s.dpi).max(540);
            } else {
                s.config.window_maximized = is_zoomed;
            }
        }
        s.save_config_silently();
    });
    // SAFETY: ウィンドウ破棄。
    unsafe {
        DestroyWindow(hwnd);
    }
}

fn on_destroy() {
    stop_all_sounds();
    cleanup_theme_brushes();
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
}

fn dispatch_command(hwnd: HWND, id: usize) {
    match id {
        IDM_FILE_APPLY | IDC_BTN_APPLY => actions::action_apply_selected_profile(),
        IDM_FILE_RESTORE | IDC_BTN_RESTORE => actions::action_restore_last_snapshot(),
        IDM_FILE_COPY_APPLY_CMD => actions::action_copy_apply_command(),
        IDM_FILE_CREATE_SHORTCUT => actions::action_create_apply_shortcut(),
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
        IDC_BTN_FILTER_CLEAR => actions::clear_filter(false),
        IDM_NET_SHOW_ALL => actions::action_toggle_show_all_adapters(),
        IDM_NET_COPY_CURRENT => actions::action_copy_current_adapter(),
        IDM_TOOL_SOUND => actions::action_toggle_sound(),
        IDM_TOOL_CONFIRM => actions::action_toggle_confirm(),
        IDM_TOOL_OPEN_DIR => actions::action_open_data_dir(),
        IDM_HELP_PORTAL => actions::action_open_portal(),
        IDM_HELP_RELEASE => actions::action_open_releases(),
        IDM_HELP_SHORTCUTS => actions::action_show_shortcuts(),
        IDM_HELP_ABOUT => actions::action_show_about(),
        _ => {}
    }
}

/// 終了時の最大化保存フラグ判定（最大化状態からの最小化終了でも `WPF_RESTORETOMAXIMIZED` を保持する）。
fn should_save_as_maximized(is_zoomed: bool, wp_flags: u32, show_cmd: u32) -> bool {
    is_zoomed || show_cmd == SW_SHOWMAXIMIZED as u32 || (wp_flags & WPF_RESTORETOMAXIMIZED) != 0
}

/// `GetWindowPlacement` が返すワークエリア座標を、対象モニターの `rc_work - rc_monitor` でスクリーン座標へ変換する。
fn work_area_pos_to_screen_pos(
    normal_left: i32,
    normal_top: i32,
    rc_monitor: RECT,
    rc_work: RECT,
) -> (i32, i32) {
    let offset_x = rc_work.left - rc_monitor.left;
    let offset_y = rc_work.top - rc_monitor.top;
    (normal_left + offset_x, normal_top + offset_y)
}

fn work_area_rect_to_screen_pos(rc_normal: &RECT) -> (i32, i32) {
    // SAFETY: 最小化時にも通常位置の対象モニターを MonitorFromRect で特定し、ワークエリアオフセットを補正する。
    unsafe {
        let hmon = MonitorFromRect(rc_normal as *const RECT, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if hmon != 0 && GetMonitorInfoW(hmon, &raw mut mi) != 0 {
            return work_area_pos_to_screen_pos(
                rc_normal.left,
                rc_normal.top,
                mi.rc_monitor,
                mi.rc_work,
            );
        }
    }
    (rc_normal.left, rc_normal.top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_save_as_maximized_preserves_minimized_from_maximized() {
        assert!(!should_save_as_maximized(false, 0, 1));
        assert!(should_save_as_maximized(true, 0, 3));
        assert!(should_save_as_maximized(false, 0, SW_SHOWMAXIMIZED as u32));
        assert!(should_save_as_maximized(false, WPF_RESTORETOMAXIMIZED, 2));
    }

    #[test]
    fn test_work_area_pos_to_screen_pos_compensates_top_and_left_taskbar() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // 下タスクバー（オフセットなし）
        let work_bottom = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(
            work_area_pos_to_screen_pos(100, 120, mon, work_bottom),
            (100, 120)
        );

        // 上タスクバー（高さ 48px）
        let work_top = RECT {
            left: 0,
            top: 48,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(
            work_area_pos_to_screen_pos(100, 120, mon, work_top),
            (100, 168)
        );

        // 左タスクバー（幅 64px）
        let work_left = RECT {
            left: 64,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(
            work_area_pos_to_screen_pos(100, 120, mon, work_left),
            (164, 120)
        );

        // 負座標サブモニターでの左タスクバー（幅 64px）
        let mon_neg = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let work_neg_left = RECT {
            left: -1856,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert_eq!(
            work_area_pos_to_screen_pos(-1800, 80, mon_neg, work_neg_left),
            (-1736, 80)
        );
    }
}
