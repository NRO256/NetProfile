//! メインウィンドウの DPI スケーリング対応レイアウト計算・再配置・ListView 列幅配分。

use super::ffi::{
    GetClientRect, GetWindowRect, LVM_SETCOLUMNWIDTH, MoveWindow, RECT, SB_SETPARTS, SendMessageW,
};
use super::helpers::{measure_text_width, scale_dpi};
use super::state::AppState;

/// ListView の 5 列（プロファイル名・IPv4・IPv6・紐付けアダプタ・メモ）の幅を算出する。
pub fn compute_listview_column_widths(client_width: i32, dpi: u32) -> [i32; 5] {
    let usable = (client_width - scale_dpi(24, dpi)).max(scale_dpi(480, dpi));
    let w_name = ((usable as f64) * 0.20) as i32;
    let w_v4 = ((usable as f64) * 0.24) as i32;
    let w_v6 = ((usable as f64) * 0.22) as i32;
    let w_adapter = ((usable as f64) * 0.16) as i32;
    let w_memo = (usable - w_name - w_v4 - w_v6 - w_adapter).max(scale_dpi(80, dpi));
    [w_name, w_v4, w_v6, w_adapter, w_memo]
}

/// アクセスキー記号 `&`（`&&` は `&` 1 文字へ）を除去し、実表示文字列を返す。
pub fn strip_accelerator_prefix(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 下部アクションボタン行の幅配分（必要幅の合計が利用幅を超える場合は比例縮小）。
pub fn distribute_button_widths(required: &[i32], total_avail: i32, gap: i32) -> Vec<i32> {
    if required.is_empty() {
        return Vec::new();
    }
    let total_gaps = gap * (required.len().saturating_sub(1) as i32);
    let usable = (total_avail - total_gaps).max(required.len() as i32 * 40);
    let sum_req: i32 = required.iter().sum();
    if sum_req <= usable || sum_req <= 0 {
        return required.to_vec();
    }
    required
        .iter()
        .map(|&r| ((r as i64 * usable as i64) / sum_req as i64).max(40) as i32)
        .collect()
}

/// ステータスバー右ペインの幅を実測テキスト幅から更新する。
pub fn update_statusbar_parts(state: &AppState) {
    if state.hwnd_main == 0 || state.hwnd_status == 0 {
        return;
    }
    let mut rc = RECT::default();
    // SAFETY: クライアント矩形取得。
    unsafe {
        if GetClientRect(state.hwnd_main, &raw mut rc) == 0 {
            return;
        }
    }
    let cw = rc.right - rc.left;
    if cw <= 0 {
        return;
    }
    let dpi = state.dpi;
    let s = |v: i32| scale_dpi(v, dpi);
    let right_text = state.format_status_right_text();
    let measured = measure_text_width(state.hwnd_main, state.hfont, &right_text) + s(28);
    let max_right = (cw - s(140)).max(s(220));
    let right_w = measured
        .max(s(220))
        .min((cw / 2).max(s(220)))
        .min(max_right);
    let parts = [(cw - right_w).max(s(140)), -1];
    // SAFETY: ステータスバー 2 ペイン幅設定。
    unsafe {
        SendMessageW(state.hwnd_status, SB_SETPARTS, 2, parts.as_ptr() as isize);
    }
}

/// クライアント領域サイズと DPI に応じて全子コントロールを再配置する。
pub fn relayout(state: &mut AppState) {
    let mut rc = RECT::default();
    // SAFETY: クライアント矩形取得。
    unsafe {
        if GetClientRect(state.hwnd_main, &raw mut rc) == 0 {
            return;
        }
    }
    let cw = rc.right - rc.left;
    let ch = rc.bottom - rc.top;
    if cw <= 0 || ch <= 0 {
        return;
    }

    let dpi = state.dpi;
    let s = |v: i32| scale_dpi(v, dpi);
    let m = s(10);
    let gap = s(8);
    let lbl_gap = s(2);
    let lbl_h = s(20);
    let row_h = s(30);
    let btn_h = s(30);
    let status_h = {
        let mut src = RECT::default();
        // SAFETY: ステータスバーの実測高さを取得し、未取得時のみ DPI 換算値を使う。
        let measured = if state.hwnd_status != 0
            && unsafe { GetWindowRect(state.hwnd_status, &raw mut src) != 0 }
        {
            src.bottom - src.top
        } else {
            0
        };
        if measured > 0 { measured } else { s(24) }
    };
    let cur_info_h = if ch >= s(580) { s(152) } else { s(128) };

    // 1. アダプタ選択行
    let lbl_w = s(182);
    let refresh_w = s(96);
    let combo_w = (cw - m * 2 - lbl_w - refresh_w - gap * 2).max(s(120));
    // SAFETY: 各子コントロールの座標更新。
    unsafe {
        MoveWindow(state.hwnd_lbl_adapter, m, m + s(5), lbl_w, s(22), 1);
        MoveWindow(
            state.hwnd_combo_adapter,
            m + lbl_w + gap,
            m,
            combo_w,
            s(240),
            1,
        );
        MoveWindow(
            state.hwnd_btn_refresh,
            cw - m - refresh_w,
            m,
            refresh_w,
            row_h,
            1,
        );

        // 2. 現在のネットワーク設定パネル（見出し + 読み取り専用 EDIT）
        let cur_lbl_y = m + row_h + gap;
        MoveWindow(state.hwnd_lbl_current, m, cur_lbl_y, cw - m * 2, lbl_h, 1);
        let cur_y = cur_lbl_y + lbl_h + lbl_gap;
        MoveWindow(state.hwnd_edit_current, m, cur_y, cw - m * 2, cur_info_h, 1);

        // 3. 絞り込みバー（ラベル + 入力欄 + クリアボタン）
        let filter_y = cur_y + cur_info_h + gap;
        let filter_h = s(26);
        let filter_lbl_w = s(96);
        let clear_label = strip_accelerator_prefix("クリア(&M)");
        let clear_w =
            (measure_text_width(state.hwnd_main, state.hfont, &clear_label) + s(24)).max(s(80));
        let filter_edit_w = (cw - m * 2 - filter_lbl_w - clear_w - gap * 2).max(s(120));
        MoveWindow(
            state.hwnd_lbl_filter,
            m,
            filter_y + s(4),
            filter_lbl_w,
            s(20),
            1,
        );
        MoveWindow(
            state.hwnd_edit_filter,
            m + filter_lbl_w + gap,
            filter_y,
            filter_edit_w,
            filter_h,
            1,
        );
        MoveWindow(
            state.hwnd_btn_filter_clear,
            cw - m - clear_w,
            filter_y,
            clear_w,
            filter_h,
            1,
        );

        // 4. プロファイル一覧 ListView（見出し + ListView）
        let list_lbl_y = filter_y + filter_h + gap;
        MoveWindow(state.hwnd_lbl_profiles, m, list_lbl_y, cw - m * 2, lbl_h, 1);
        let list_y = list_lbl_y + lbl_h + lbl_gap;
        let prog_h = if state.is_busy { s(10) } else { 0 };
        let prog_gap = if state.is_busy { s(6) } else { 0 };
        let btn_y = ch - status_h - m - btn_h - prog_h - prog_gap;
        let list_h = (btn_y - gap - list_y).max(s(120));
        let list_w = cw - m * 2;
        MoveWindow(state.hwnd_list_profiles, m, list_y, list_w, list_h, 1);
        if state.hwnd_progress != 0 && state.is_busy {
            MoveWindow(
                state.hwnd_progress,
                m,
                btn_y + btn_h + prog_gap,
                cw - m * 2,
                prog_h,
                1,
            );
        }

        // ウィンドウ幅や DPI が変化したときのみ自動列幅を再配分し、手動調整幅を保護する
        if state.last_listview_auto_width != list_w {
            state.last_listview_auto_width = list_w;
            let col_widths = compute_listview_column_widths(list_w, dpi);
            for (idx, w) in col_widths.iter().enumerate() {
                SendMessageW(
                    state.hwnd_list_profiles,
                    LVM_SETCOLUMNWIDTH,
                    idx,
                    *w as isize,
                );
            }
        }

        // 4. 下部アクションボタン行（実測文字幅ベース配分）
        let btns = [
            (state.hwnd_btn_apply, "適用(&A)"),
            (state.hwnd_btn_new, "新規(&N)"),
            (state.hwnd_btn_from_current, "現在値から作成(&C)"),
            (state.hwnd_btn_edit, "編集(&E)"),
            (state.hwnd_btn_duplicate, "複製(&D)"),
            (state.hwnd_btn_delete, "削除(&X)"),
            (state.hwnd_btn_restore, "直前へ戻す(&Z)"),
        ];
        let pad = s(22);
        let req: Vec<i32> = btns
            .iter()
            .map(|(_, label)| {
                let visible = strip_accelerator_prefix(label);
                measure_text_width(state.hwnd_main, state.hfont, &visible) + pad
            })
            .collect();
        let widths = distribute_button_widths(&req, cw - m * 2, gap);
        let mut bx = m;
        for ((hbtn, _), bw) in btns.iter().zip(widths.iter()) {
            MoveWindow(*hbtn, bx, btn_y, *bw, btn_h, 1);
            bx += *bw + gap;
        }

        // 5. ステータスバー（2ペイン実測幅対応）
        MoveWindow(state.hwnd_status, 0, ch - status_h, cw, status_h, 1);
    }
    update_statusbar_parts(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_listview_column_widths() {
        let cols = compute_listview_column_widths(940, 96);
        assert!(cols.iter().all(|&w| w >= 80));
    }

    #[test]
    fn test_strip_accelerator_prefix() {
        assert_eq!(
            strip_accelerator_prefix("現在値から作成(&C)"),
            "現在値から作成(C)"
        );
        assert_eq!(strip_accelerator_prefix("A && B (&X)"), "A & B (X)");
    }

    #[test]
    fn test_distribute_button_widths_scales_when_narrow() {
        let req = [120, 120, 140, 100];
        let wide = distribute_button_widths(&req, 700, 8);
        assert_eq!(wide, req.to_vec());
        let narrow = distribute_button_widths(&req, 360, 8);
        assert!(narrow.iter().sum::<i32>() <= 360);
    }
}
