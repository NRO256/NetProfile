//! System32 限定 `UIAutomationCore.dll` 遅延ロードによるスクリーンリーダー能動通知モジュール。

use std::ffi::c_void;
use std::sync::OnceLock;

use super::ffi::{
    BOOL, GetProcAddress, HWND, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW, SysAllocStringLen,
    SysFreeString,
};
use super::helpers::to_wide;

const NOTIFICATION_KIND_ACTION_COMPLETED: i32 = 2;
const NOTIFICATION_PROCESSING_MOST_RECENT: i32 = 3;

type UiaClientsAreListeningFn = unsafe extern "system" fn() -> BOOL;
type UiaHostProviderFromHwndFn =
    unsafe extern "system" fn(hwnd: HWND, pp_provider: *mut *mut c_void) -> i32;
type UiaRaiseNotificationEventFn = unsafe extern "system" fn(
    provider: *mut c_void,
    notification_kind: i32,
    notification_processing: i32,
    display_string: *mut u16,
    activity_id: *mut u16,
) -> i32;

struct UiaApi {
    clients_are_listening: UiaClientsAreListeningFn,
    host_provider_from_hwnd: UiaHostProviderFromHwndFn,
    raise_notification_event: UiaRaiseNotificationEventFn,
}

// SAFETY: 関数ポインタ群はプロセス寿命中不変。
unsafe impl Send for UiaApi {}
unsafe impl Sync for UiaApi {}

static UIA_API: OnceLock<Option<UiaApi>> = OnceLock::new();

fn load_uia() -> Option<&'static UiaApi> {
    UIA_API
        .get_or_init(|| {
            let dll = to_wide("UIAutomationCore.dll");
            // SAFETY: System32 限定で遅延ロードする。
            let hmod = unsafe { LoadLibraryExW(dll.as_ptr(), 0, LOAD_LIBRARY_SEARCH_SYSTEM32) };
            if hmod == 0 {
                return None;
            }
            // SAFETY: 公開エクスポート関数名でアドレス解決する。
            unsafe {
                let p_listen = GetProcAddress(hmod, c"UiaClientsAreListening".as_ptr());
                let p_host = GetProcAddress(hmod, c"UiaHostProviderFromHwnd".as_ptr());
                let p_raise = GetProcAddress(hmod, c"UiaRaiseNotificationEvent".as_ptr());
                if p_listen.is_null() || p_host.is_null() || p_raise.is_null() {
                    return None;
                }
                Some(UiaApi {
                    clients_are_listening: std::mem::transmute::<
                        *const c_void,
                        UiaClientsAreListeningFn,
                    >(p_listen),
                    host_provider_from_hwnd: std::mem::transmute::<
                        *const c_void,
                        UiaHostProviderFromHwndFn,
                    >(p_host),
                    raise_notification_event: std::mem::transmute::<
                        *const c_void,
                        UiaRaiseNotificationEventFn,
                    >(p_raise),
                })
            }
        })
        .as_ref()
}

struct Bstr(*mut u16);

impl Bstr {
    fn new(s: &str) -> Self {
        let u16s: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: SysAllocStringLen は有効な BSTR を返す。
        let ptr = unsafe { SysAllocStringLen(u16s.as_ptr(), u16s.len() as u32) };
        Self(ptr)
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: SysAllocStringLen で確保した BSTR を解放する。
            unsafe {
                SysFreeString(self.0);
            }
        }
    }
}

#[repr(C)]
struct IUnknownVtbl {
    query_interface: *const c_void,
    add_ref: *const c_void,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
}

#[repr(C)]
struct IUnknown {
    vtbl: *const IUnknownVtbl,
}

struct ProviderGuard(*mut c_void);

impl Drop for ProviderGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: COM インターフェースの Release を呼ぶ。
            unsafe {
                let unk = &*(self.0.cast::<IUnknown>());
                ((*unk.vtbl).release)(self.0);
            }
        }
    }
}

/// スクリーンリーダー等の UIA クライアント待機中のみ能動読み上げ通知を発行する。
pub fn notify_screen_reader(hwnd: HWND, text: &str) {
    if hwnd == 0 || text.trim().is_empty() {
        return;
    }
    let Some(api) = load_uia() else {
        return;
    };
    // SAFETY: UIA API 呼び出しと RAII 解放。
    unsafe {
        if (api.clients_are_listening)() == 0 {
            return;
        }
        let mut provider: *mut c_void = std::ptr::null_mut();
        if (api.host_provider_from_hwnd)(hwnd, &raw mut provider) < 0 || provider.is_null() {
            return;
        }
        let _guard = ProviderGuard(provider);
        let msg = Bstr::new(text);
        let act = Bstr::new("NetProfile.StatusNotice");
        if !msg.0.is_null() && !act.0.is_null() {
            let _ = (api.raise_notification_event)(
                provider,
                NOTIFICATION_KIND_ACTION_COMPLETED,
                NOTIFICATION_PROCESSING_MOST_RECENT,
                msg.0,
                act.0,
            );
        }
    }
}
