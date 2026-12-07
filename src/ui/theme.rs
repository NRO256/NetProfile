//! OS 標準メッセージフォント（`SPI_GETNONCLIENTMETRICS`）・ハイコントラスト判定・テーマ適用。

use std::ffi::c_void;

use super::ffi::{
    CreateFontIndirectW, HCF_HIGHCONTRASTON, HFONT, HIGHCONTRASTW, HWND, LOGFONTW,
    NONCLIENTMETRICSW, SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS, SetWindowTheme,
    SystemParametersInfoW,
};
use super::helpers::{scale_dpi, to_wide};

/// OS 標準メッセージフォント（取得失敗時は `BIZ UDPゴシック`）を指定 DPI で生成する。
pub fn create_ui_font(dpi: u32) -> HFONT {
    let mut ncm = NONCLIENTMETRICSW::default();
    // SAFETY: cb_size 初期化済み構造体を渡す。
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            ncm.cb_size,
            (&raw mut ncm).cast::<c_void>(),
            0,
        )
    };
    let mut lf = if ok != 0 && ncm.lf_message_font.lf_face_name[0] != 0 {
        ncm.lf_message_font
    } else {
        let mut fallback = LOGFONTW::default();
        let name: Vec<u16> = "BIZ UDPゴシック".encode_utf16().collect();
        for (dst, src) in fallback.lf_face_name.iter_mut().zip(name.iter()) {
            *dst = *src;
        }
        fallback
    };
    lf.lf_height = -scale_dpi(14, dpi);
    lf.lf_quality = 5; // CLEARTYPE_QUALITY
    // SAFETY: 有効な LOGFONTW 構造体からフォントを生成。
    unsafe { CreateFontIndirectW(&raw const lf) }
}

/// Windows のハイコントラストモードが有効か判定する。
pub fn is_high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cb_size: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: std::ptr::null_mut(),
    };
    // SAFETY: 有効な HIGHCONTRASTW 構造体を渡す。
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cb_size,
            (&raw mut hc).cast::<c_void>(),
            0,
        )
    };
    ok != 0 && (hc.dw_flags & HCF_HIGHCONTRASTON) != 0
}

/// ハイコントラスト有効時はテーマを解除し、無効時は Explorer テーマをコントロールへ適用する。
pub fn apply_explorer_theme(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    if is_high_contrast() {
        let empty = to_wide("");
        // SAFETY: ハイコントラスト時はテーマを明示解除して OS 配色に従わせる。
        unsafe {
            let _ = SetWindowTheme(hwnd, empty.as_ptr(), empty.as_ptr());
        }
        return;
    }
    let theme = to_wide("Explorer");
    // SAFETY: 有効な HWND へテーマを適用する。
    unsafe {
        let _ = SetWindowTheme(hwnd, theme.as_ptr(), std::ptr::null());
    }
}
