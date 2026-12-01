//! メインウィンドウの DPI スケーリング対応レイアウト計算と ListView 列幅配分。

use super::helpers::scale_dpi;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_listview_column_widths() {
        let cols = compute_listview_column_widths(940, 96);
        assert!(cols.iter().all(|&w| w >= 80));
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
