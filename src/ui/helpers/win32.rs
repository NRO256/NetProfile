//! 汎用 Win32 UI ヘルパー（UTF-16 変換・DPI 計算・テキスト測定・MessageBox・クリップボード・シェル起動）。

use super::super::ffi::{
    CF_UNICODETEXT, CloseClipboard, EmptyClipboard, GMEM_MOVEABLE, GetDC, GetDpiForWindow,
    GetTextExtentPoint32W, GetWindowTextLengthW, GetWindowTextW, GlobalAlloc, GlobalFree,
    GlobalLock, GlobalUnlock, HFONT, HWND, IDYES, IsUserAnAdmin, MB_DEFBUTTON2, MB_ICONQUESTION,
    MB_YESNO, MessageBoxW, OpenClipboard, ReleaseDC, SIZE, SW_SHOWNORMAL, SelectObject,
    SetClipboardData, SetWindowTextW, ShellExecuteW, UINT,
};

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn scale_dpi(px_at_96: i32, dpi: u32) -> i32 {
    let d = if dpi == 0 { 96 } else { dpi } as i64;
    ((px_at_96 as i64 * d + 48) / 96) as i32
}

pub fn get_window_dpi(hwnd: HWND) -> u32 {
    if hwnd == 0 {
        return 96;
    }
    // SAFETY: 有効な HWND の DPI を取得する。
    let d = unsafe { GetDpiForWindow(hwnd) };
    if d == 0 { 96 } else { d }
}

pub fn is_elevated_admin() -> bool {
    // SAFETY: Win32 shell32 管理者判定。
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn set_window_text(hwnd: HWND, text: &str) {
    if hwnd == 0 {
        return;
    }
    let w = to_wide(text);
    // SAFETY: NUL 終端 UTF-16 文字列を渡す。
    unsafe {
        SetWindowTextW(hwnd, w.as_ptr());
    }
}

pub fn get_window_text(hwnd: HWND) -> String {
    if hwnd == 0 {
        return String::new();
    }
    // SAFETY: テキスト長を取得して読み出す。
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let written = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if written <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

pub fn measure_text_width(hwnd: HWND, font: HFONT, text: &str) -> i32 {
    if hwnd == 0 {
        return 80;
    }
    let u16s: Vec<u16> = text.encode_utf16().collect();
    if u16s.is_empty() {
        return 20;
    }
    // SAFETY: DC を取得し旧フォントを必ず復元してから解放する。
    unsafe {
        let hdc = GetDC(hwnd);
        if hdc == 0 {
            return 80;
        }
        let old = if font != 0 {
            SelectObject(hdc, font)
        } else {
            0
        };
        let mut sz = SIZE::default();
        let ok = GetTextExtentPoint32W(hdc, u16s.as_ptr(), u16s.len() as i32, &raw mut sz);
        if old != 0 {
            SelectObject(hdc, old);
        }
        ReleaseDC(hwnd, hdc);
        if ok != 0 { sz.cx } else { 80 }
    }
}

pub fn show_message_box(hwnd: HWND, title: &str, body: &str, flags: UINT) -> i32 {
    let t = to_wide(title);
    let b = to_wide(body);
    // SAFETY: NUL 終端 UTF-16 文字列を渡す。
    unsafe { MessageBoxW(hwnd, b.as_ptr(), t.as_ptr(), flags) }
}

pub fn ask_confirm_default_no(hwnd: HWND, title: &str, body: &str) -> bool {
    show_message_box(
        hwnd,
        title,
        body,
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}

pub fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: Win32 クリップボード標準手順。他アプリ占有時は 15ms 間隔で最大 3 回リトライする。
    unsafe {
        if !retry_open_clipboard(hwnd) {
            return false;
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return false;
        }
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem == 0 {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            GlobalFree(hmem);
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast::<u8>(), byte_len);
        GlobalUnlock(hmem);
        if SetClipboardData(CF_UNICODETEXT, hmem) == 0 {
            GlobalFree(hmem);
            CloseClipboard();
            return false;
        }
        CloseClipboard();
        true
    }
}

fn retry_open_clipboard(hwnd: HWND) -> bool {
    retry_open_clipboard_with(
        || {
            // SAFETY: Win32 OpenClipboard 呼び出し。
            unsafe { OpenClipboard(hwnd) != 0 }
        },
        3,
        std::time::Duration::from_millis(15),
    )
}

fn retry_open_clipboard_with<F>(
    mut try_open: F,
    max_retries: usize,
    delay: std::time::Duration,
) -> bool
where
    F: FnMut() -> bool,
{
    for attempt in 0..=max_retries {
        if try_open() {
            return true;
        }
        if attempt < max_retries && !delay.is_zero() {
            std::thread::sleep(delay);
        }
    }
    false
}

pub fn open_with_shell(hwnd: HWND, target: &str) {
    let op = to_wide("open");
    let f = to_wide(target);
    // SAFETY: 検証済みローカルフォルダパスまたは固定 HTTPS URL を開く。
    unsafe {
        ShellExecuteW(
            hwnd,
            op.as_ptr(),
            f.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale_dpi() {
        assert_eq!(scale_dpi(100, 96), 100);
        assert_eq!(scale_dpi(100, 144), 150);
        assert_eq!(scale_dpi(100, 192), 200);
    }

    #[test]
    fn test_retry_open_clipboard_with_succeeds_and_exhausts() {
        let mut calls = 0usize;
        let ok = retry_open_clipboard_with(
            || {
                calls += 1;
                calls == 3
            },
            3,
            std::time::Duration::ZERO,
        );
        assert!(ok);
        assert_eq!(calls, 3);

        let mut fail_calls = 0usize;
        let ng = retry_open_clipboard_with(
            || {
                fail_calls += 1;
                false
            },
            3,
            std::time::Duration::ZERO,
        );
        assert!(!ng);
        assert_eq!(fail_calls, 4);
    }
}
