//! `netprofile.exe` ↔ `netprofile-apply.exe` 間の安全な IPC 層。
//! 一時ファイル媒介を完全廃止し、CLI 引数による指示渡し＋
//! 現ユーザー SID 限定 DACL・クライアント PID 検証付き名前付きパイプで進捗・結果を送受信する。

#![allow(clippy::upper_case_acronyms)]

use std::collections::HashSet;
use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::config::SnapshotStore;
use crate::model::{
    ApplyReport, ApplyStepProgress, ApplyTask, DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode,
    Ipv6Profile, NetworkProfile, SnapshotRecord,
};
use crate::net::NetError;
use crate::validation::{validate_adapter_guid, validate_profile};

static PIPE_SEQ: AtomicU64 = AtomicU64::new(1);

const INVALID_HANDLE_VALUE: isize = -1;
const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const ERROR_BROKEN_PIPE: u32 = 109;
const ERROR_PIPE_CONNECTED: u32 = 535;
const ERROR_OPERATION_ABORTED: u32 = 995;
const ERROR_IO_PENDING: u32 = 997;
const WAIT_OBJECT_0: u32 = 0;
const INFINITE: u32 = 0xFFFF_FFFF;
const MAX_PIPE_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const SDDL_REVISION_1: u32 = 1;

#[repr(C)]
#[derive(Default)]
struct OVERLAPPED {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: isize,
}

#[repr(C)]
struct SECURITY_ATTRIBUTES {
    n_length: u32,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: i32,
}

#[repr(C)]
struct SID_AND_ATTRIBUTES {
    sid: *mut c_void,
    attributes: u32,
}

#[repr(C)]
struct TOKEN_USER {
    user: SID_AND_ATTRIBUTES,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        lp_name: *const u16,
        dw_open_mode: u32,
        dw_pipe_mode: u32,
        n_max_instances: u32,
        n_out_buffer_size: u32,
        n_in_buffer_size: u32,
        n_default_time_out: u32,
        lp_security_attributes: *mut SECURITY_ATTRIBUTES,
    ) -> isize;
    fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut c_void) -> i32;
    fn GetNamedPipeClientProcessId(pipe: isize, client_process_id: *mut u32) -> i32;
    fn CreateFileW(
        lp_file_name: *const u16,
        dw_desired_access: u32,
        dw_share_mode: u32,
        lp_security_attributes: *mut c_void,
        dw_creation_disposition: u32,
        dw_flags_and_attributes: u32,
        h_template_file: isize,
    ) -> isize;
    fn ReadFile(
        h_file: isize,
        lp_buffer: *mut u8,
        n_number_of_bytes_to_read: u32,
        lp_number_of_bytes_read: *mut u32,
        lp_overlapped: *mut c_void,
    ) -> i32;
    fn WriteFile(
        h_file: isize,
        lp_buffer: *const u8,
        n_number_of_bytes_to_write: u32,
        lp_number_of_bytes_written: *mut u32,
        lp_overlapped: *mut c_void,
    ) -> i32;
    fn FlushFileBuffers(h_file: isize) -> i32;
    fn CloseHandle(h_object: isize) -> i32;
    fn CreateEventW(
        lp_event_attributes: *mut c_void,
        b_manual_reset: i32,
        b_initial_state: i32,
        lp_name: *const u16,
    ) -> isize;
    fn SetEvent(h_event: isize) -> i32;
    fn ResetEvent(h_event: isize) -> i32;
    fn WaitForMultipleObjects(
        n_count: u32,
        lp_handles: *const isize,
        b_wait_all: i32,
        dw_milliseconds: u32,
    ) -> u32;
    fn GetOverlappedResult(
        h_file: isize,
        lp_overlapped: *mut OVERLAPPED,
        lp_number_of_bytes_transferred: *mut u32,
        b_wait: i32,
    ) -> i32;
    fn CancelIoEx(h_file: isize, lp_overlapped: *mut OVERLAPPED) -> i32;
    fn GetCurrentProcess() -> isize;
    fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
}

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process_handle: isize,
        desired_access: u32,
        token_handle: *mut isize,
    ) -> i32;
    fn GetTokenInformation(
        token_handle: isize,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        string_sd_revision: u32,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut u32,
    ) -> i32;
}

/// ランダムナンス付きの一意な名前付きパイプパスを生成する。
pub fn generate_pipe_name() -> String {
    let seq = PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        r"\\.\pipe\netprofile_{}_{:x}_{}",
        std::process::id(),
        ts & 0xFFFF_FFFF_FFFF,
        seq
    )
}

/// パイプ名の安全性を検証する（`\\.\pipe\netprofile_` プレフィックス＋英数字・`_` のみ）。
pub fn is_valid_pipe_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix(r"\\.\pipe\netprofile_") else {
        return false;
    };
    !suffix.is_empty()
        && suffix.len() <= 96
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// 現プロセスユーザー SID 文字列を取得する（厳格 DACL 生成用）。
#[cfg(windows)]
fn current_user_sid_string() -> Option<String> {
    let mut token: isize = 0;
    // SAFETY: GetCurrentProcess は疑似ハンドルを返す。
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) };
    if ok == 0 || token == 0 {
        return None;
    }
    let mut needed: u32 = 0;
    // SAFETY: 必要サイズ取得。
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &raw mut needed,
        );
    }
    if needed == 0 || needed > 4096 {
        // SAFETY: token を閉じる。
        unsafe { CloseHandle(token) };
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: 確保済みバッファへ TOKEN_USER を取得。
    let ok2 = unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buf.as_mut_ptr().cast::<c_void>(),
            needed,
            &raw mut needed,
        )
    };
    // SAFETY: token を閉じる。
    unsafe { CloseHandle(token) };
    if ok2 == 0 {
        return None;
    }
    // SAFETY: buf 先頭に TOKEN_USER が格納されている。
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_w: *mut u16 = std::ptr::null_mut();
    // SAFETY: SID から文字列 SID へ変換。
    let ok3 = unsafe { ConvertSidToStringSidW(user.user.sid, &raw mut sid_w) };
    if ok3 == 0 || sid_w.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: NUL 終端 UTF-16。
    let s = unsafe {
        while len < 256 && *sid_w.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_w, len));
        LocalFree(sid_w.cast::<c_void>());
        s
    };
    Some(s)
}

struct EventHandle(isize);

// SAFETY: Win32 Event ハンドルはスレッド間共有および SetEvent/WaitForMultipleObjects 呼び出しが安全。
unsafe impl Send for EventHandle {}
// SAFETY: 同上。
unsafe impl Sync for EventHandle {}

impl EventHandle {
    #[cfg(windows)]
    fn new_manual_reset() -> Result<Self, NetError> {
        // SAFETY: 無名手動リセット・初期非シグナル状態のイベントを生成する。
        let h = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if h == 0 || h == INVALID_HANDLE_VALUE {
            return Err(NetError::new(format!(
                "パイプ制御用イベントの生成に失敗しました: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(Self(h))
    }
}

impl Drop for EventHandle {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: CreateEventW で取得したハンドルを閉じる。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// 名前付きパイプ待機を別スレッドから安全に中断するキャンセルトークン。
#[derive(Clone)]
pub struct PipeCancelToken {
    cancel_connect: Arc<EventHandle>,
    cancel_all: Arc<EventHandle>,
}

impl PipeCancelToken {
    /// 未接続の `ConnectNamedPipe` のみを解除する（既接続の読み切りは継続する）。
    pub fn cancel_connect(&self) {
        #[cfg(windows)]
        // SAFETY: 有効なイベントハンドルへ SetEvent する。
        unsafe {
            SetEvent(self.cancel_connect.0);
        }
    }

    /// 接続待機・読み取り待機の双方を即座に中断する（タイムアウト時等）。
    pub fn cancel_all(&self) {
        #[cfg(windows)]
        // SAFETY: 有効なイベントハンドルへ SetEvent する。
        unsafe {
            SetEvent(self.cancel_connect.0);
            SetEvent(self.cancel_all.0);
        }
    }
}

/// 現ユーザー SID＋BUILTIN\Administrators のみに限定した名前付きパイプサーバー。
pub struct NamedPipeServer {
    handle: isize,
    io_event: EventHandle,
    cancel_connect: Arc<EventHandle>,
    cancel_all: Arc<EventHandle>,
}

impl NamedPipeServer {
    #[cfg(windows)]
    pub fn create(pipe_name: &str) -> Result<Self, NetError> {
        if !is_valid_pipe_name(pipe_name) {
            return Err(NetError::new("不正な名前付きパイプ名です。"));
        }
        // 現ユーザー SID と Administrators のみアクセス許可する SDDL（SID 取得失敗時はフェイルクローズド）
        let sid = current_user_sid_string().ok_or_else(|| {
            NetError::new("現在のユーザー SID を取得できないため名前付きパイプを作成できません。")
        })?;
        let sddl = format!("D:(A;;GA;;;{sid})(A;;GA;;;BA)");
        let sddl_w: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: *mut c_void = std::ptr::null_mut();
        // SAFETY: SDDL からセキュリティ記述子を生成。
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                SDDL_REVISION_1,
                &raw mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return Err(NetError::new(
                "名前付きパイプ用セキュリティ記述子の生成に失敗しました。",
            ));
        }

        let mut sa = SECURITY_ATTRIBUTES {
            n_length: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lp_security_descriptor: sd,
            b_inherit_handle: 0,
        };
        let name_w: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 厳格 DACL + OVERLAPPED + FIRST_PIPE_INSTANCE + PIPE_REJECT_REMOTE_CLIENTS で作成。
        let handle = unsafe {
            CreateNamedPipeW(
                name_w.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                64 * 1024,
                0,
                &raw mut sa,
            )
        };
        // SAFETY: 生成したセキュリティ記述子を解放。
        unsafe {
            LocalFree(sd);
        }
        if handle == INVALID_HANDLE_VALUE || handle == 0 {
            return Err(NetError::new(format!(
                "名前付きパイプの作成に失敗しました: {}",
                std::io::Error::last_os_error()
            )));
        }

        let io_event = match EventHandle::new_manual_reset() {
            Ok(ev) => ev,
            Err(e) => {
                // SAFETY: 作成済みパイプハンドルを閉じる。
                unsafe {
                    CloseHandle(handle);
                }
                return Err(e);
            }
        };
        let cancel_connect = match EventHandle::new_manual_reset() {
            Ok(ev) => Arc::new(ev),
            Err(e) => {
                // SAFETY: 作成済みパイプハンドルを閉じる。
                unsafe {
                    CloseHandle(handle);
                }
                return Err(e);
            }
        };
        let cancel_all = match EventHandle::new_manual_reset() {
            Ok(ev) => Arc::new(ev),
            Err(e) => {
                // SAFETY: 作成済みパイプハンドルを閉じる。
                unsafe {
                    CloseHandle(handle);
                }
                return Err(e);
            }
        };

        Ok(Self {
            handle,
            io_event,
            cancel_connect,
            cancel_all,
        })
    }

    pub fn cancel_token(&self) -> PipeCancelToken {
        PipeCancelToken {
            cancel_connect: Arc::clone(&self.cancel_connect),
            cancel_all: Arc::clone(&self.cancel_all),
        }
    }

    /// 接続を待機し、クライアント PID が `expected_pid` と一致する場合のみメッセージを読み取る。
    #[cfg(windows)]
    pub fn accept_and_read<F>(
        &self,
        expected_pid: Option<u32>,
        mut on_progress: F,
    ) -> Result<ApplyReport, NetError>
    where
        F: FnMut(ApplyStepProgress),
    {
        // SAFETY: オーバーラップ接続待機（キャンセルイベントによる即時解除対応）。
        unsafe {
            ResetEvent(self.io_event.0);
        }
        let mut ov = OVERLAPPED {
            h_event: self.io_event.0,
            ..Default::default()
        };
        // SAFETY: 有効なパイプハンドルに対してオーバーラップ接続待機する。
        let connected = unsafe { ConnectNamedPipe(self.handle, (&raw mut ov).cast::<c_void>()) };
        if connected == 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
            if err == ERROR_IO_PENDING {
                let handles = [self.io_event.0, self.cancel_connect.0, self.cancel_all.0];
                // SAFETY: 3 イベント（IO 完了 / 接続キャンセル / 全キャンセル）の待機。
                let wait_rc = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) };
                if wait_rc == WAIT_OBJECT_0 {
                    let mut transferred: u32 = 0;
                    // SAFETY: IO 完了後のステータス確定。
                    let ok = unsafe {
                        GetOverlappedResult(self.handle, &raw mut ov, &raw mut transferred, 1)
                    };
                    if ok == 0 {
                        let ov_err =
                            std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
                        if ov_err != ERROR_PIPE_CONNECTED {
                            return Err(NetError::new(format!(
                                "名前付きパイプ接続待機に失敗しました (エラー: {ov_err})"
                            )));
                        }
                    }
                } else {
                    let mut transferred: u32 = 0;
                    // SAFETY: スタック上の ov が破棄される前に必ず CancelIoEx 完了を待機する。
                    unsafe {
                        CancelIoEx(self.handle, &raw mut ov);
                        GetOverlappedResult(self.handle, &raw mut ov, &raw mut transferred, 1);
                    }
                    return Err(NetError::new(
                        "名前付きパイプの接続待機がキャンセルされました。",
                    ));
                }
            } else if err != ERROR_PIPE_CONNECTED {
                return Err(NetError::new(format!(
                    "名前付きパイプ接続待機に失敗しました (エラー: {err})"
                )));
            }
        }

        if let Some(exp_pid) = expected_pid {
            let mut client_pid: u32 = 0;
            // SAFETY: 接続済みパイプからクライアント PID を取得してなりすましを遮断する。
            let ok = unsafe { GetNamedPipeClientProcessId(self.handle, &raw mut client_pid) };
            if ok == 0 || client_pid != exp_pid {
                return Err(NetError::new(format!(
                    "名前付きパイプのクライアント PID が一致しません (期待: {exp_pid}, 実際: {client_pid})"
                )));
            }
        }

        let mut total_bytes = 0usize;
        let mut chunk = [0u8; 4096];
        let mut pending_bytes: Vec<u8> = Vec::new();
        let mut final_report: Option<ApplyReport> = None;

        loop {
            // SAFETY: オーバーラップ読み取り開始前にイベントをリセットする。
            unsafe {
                ResetEvent(self.io_event.0);
            }
            let mut ov = OVERLAPPED {
                h_event: self.io_event.0,
                ..Default::default()
            };
            let mut read_bytes: u32 = 0;
            // SAFETY: 有効なバッファへオーバーラップ読み取りする。
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    &raw mut read_bytes,
                    (&raw mut ov).cast::<c_void>(),
                )
            };
            if ok == 0 {
                let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
                if err == ERROR_IO_PENDING {
                    let handles = [self.io_event.0, self.cancel_all.0];
                    // SAFETY: IO 完了または強制中断イベントを待機する。
                    let wait_rc =
                        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if wait_rc == WAIT_OBJECT_0 {
                        // SAFETY: IO 完了後の読み取りバイト数を取得する。
                        let ov_ok = unsafe {
                            GetOverlappedResult(self.handle, &raw mut ov, &raw mut read_bytes, 1)
                        };
                        if ov_ok == 0 {
                            let ov_err =
                                std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
                            if ov_err == ERROR_BROKEN_PIPE {
                                break;
                            }
                            if ov_err == ERROR_OPERATION_ABORTED {
                                return Err(NetError::new(
                                    "名前付きパイプの読み取りが中断されました。",
                                ));
                            }
                            return Err(NetError::new(format!(
                                "名前付きパイプの読み取りに失敗しました (エラー: {ov_err})"
                            )));
                        }
                    } else {
                        let mut transferred: u32 = 0;
                        // SAFETY: スタック上の ov / chunk が解放される前に必ずキャンセル完了を待つ。
                        unsafe {
                            CancelIoEx(self.handle, &raw mut ov);
                            GetOverlappedResult(self.handle, &raw mut ov, &raw mut transferred, 1);
                        }
                        return Err(NetError::new(
                            "名前付きパイプの読み取りがキャンセルされました。",
                        ));
                    }
                } else if err == ERROR_BROKEN_PIPE {
                    break;
                } else {
                    return Err(NetError::new(format!(
                        "名前付きパイプの読み取りに失敗しました (エラー: {err})"
                    )));
                }
            }

            if read_bytes == 0 {
                break;
            }
            total_bytes = total_bytes.saturating_add(read_bytes as usize);
            if total_bytes > MAX_PIPE_TOTAL_BYTES {
                return Err(NetError::new(
                    "名前付きパイプの受信データ量が上限 (4 MiB) を超過しました。",
                ));
            }
            // 生バイト列で改行位置まで蓄積し、UTF-8 多バイト文字のチャンク境界分断を防ぐ
            pending_bytes.extend_from_slice(&chunk[..read_bytes as usize]);
            while let Some(pos) = pending_bytes.iter().position(|&b| b == b'\n') {
                let mut line_bytes: Vec<u8> = pending_bytes.drain(..=pos).collect();
                if line_bytes.last() == Some(&b'\n') {
                    line_bytes.pop();
                }
                if line_bytes.last() == Some(&b'\r') {
                    line_bytes.pop();
                }
                let line = match String::from_utf8(line_bytes) {
                    Ok(s) => s,
                    Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
                };
                if let Some(prog) = decode_progress_line(&line) {
                    on_progress(prog);
                } else if let Some(rep) = decode_report_line(&line) {
                    final_report = Some(rep);
                }
            }
        }
        if !pending_bytes.is_empty() {
            let tail = String::from_utf8_lossy(&pending_bytes);
            let trimmed = tail.trim();
            if !trimmed.is_empty()
                && let Some(rep) = decode_report_line(trimmed)
            {
                final_report = Some(rep);
            }
        }

        final_report
            .ok_or_else(|| NetError::new("特権ワーカーから完了レポートを受信できませんでした。"))
    }
}

impl Drop for NamedPipeServer {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.handle != 0 && self.handle != INVALID_HANDLE_VALUE {
            // SAFETY: CreateNamedPipeW で取得したハンドルを閉じる。
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// 特権ワーカー側から親の名前付きパイプへ進捗・完了レポートを書き込むクライアント。
pub struct NamedPipeClient {
    handle: isize,
}

impl NamedPipeClient {
    #[cfg(windows)]
    pub fn connect(pipe_name: &str) -> Result<Self, NetError> {
        if !is_valid_pipe_name(pipe_name) {
            return Err(NetError::new("不正な名前付きパイプ名です。"));
        }
        let name_w: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 親サーバーが開いた名前付きパイプへ書き込み専用で接続する。
        let handle = unsafe {
            CreateFileW(
                name_w.as_ptr(),
                GENERIC_WRITE,
                0,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                0,
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle == 0 {
            return Err(NetError::new(format!(
                "名前付きパイプへの接続に失敗しました: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(Self { handle })
    }

    pub fn send_progress(&self, prog: &ApplyStepProgress) -> Result<(), NetError> {
        let line = encode_progress_line(prog);
        self.write_all(line.as_bytes())
    }

    pub fn send_report(&self, report: &ApplyReport) -> Result<(), NetError> {
        let line = encode_report_line(report);
        self.write_all(line.as_bytes())?;
        #[cfg(windows)]
        // SAFETY: バッファを親側へフラッシュする。
        unsafe {
            FlushFileBuffers(self.handle);
        }
        Ok(())
    }

    fn write_all(&self, mut data: &[u8]) -> Result<(), NetError> {
        #[cfg(windows)]
        {
            while !data.is_empty() {
                let chunk_len = data.len().min(64 * 1024) as u32;
                let mut written: u32 = 0;
                // SAFETY: 有効なパイプハンドルへ 64 KiB 以下の安全なサイズで書き込む。
                let ok = unsafe {
                    WriteFile(
                        self.handle,
                        data.as_ptr(),
                        chunk_len,
                        &raw mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 || written == 0 {
                    return Err(NetError::new("パイプ書き込みに失敗しました。"));
                }
                data = &data[written as usize..];
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = data;
            Ok(())
        }
    }
}

impl Drop for NamedPipeClient {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.handle != 0 && self.handle != INVALID_HANDLE_VALUE {
            // SAFETY: CreateFileW で取得したハンドルを閉じる。
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

// --- 進捗・レポートの単一行エスケープエンコード／デコード ---

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '|' => out.push_str("%7C"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            match &s[i..i + 3] {
                "%25" => {
                    out.push('%');
                    i += 3;
                    continue;
                }
                "%7C" => {
                    out.push('|');
                    i += 3;
                    continue;
                }
                "%0D" => {
                    out.push('\r');
                    i += 3;
                    continue;
                }
                "%0A" => {
                    out.push('\n');
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn encode_progress_line(p: &ApplyStepProgress) -> String {
    format!(
        "PROGRESS|{}|{}|{}\n",
        p.step_index,
        p.total_steps,
        escape_field(&p.message)
    )
}

pub fn decode_progress_line(line: &str) -> Option<ApplyStepProgress> {
    let mut parts = line.splitn(4, '|');
    if parts.next()? != "PROGRESS" {
        return None;
    }
    let step_index = parts.next()?.parse().ok()?;
    let total_steps = parts.next()?.parse().ok()?;
    let message = unescape_field(parts.next()?);
    Some(ApplyStepProgress {
        step_index,
        total_steps,
        message,
    })
}

pub fn encode_report_line(r: &ApplyReport) -> String {
    let details_joined = r.details.join("\n");
    let snap = r.snapshot_ini.as_deref().unwrap_or("");
    format!(
        "REPORT|{}|{}|{}|{}|{}\n",
        if r.success { "1" } else { "0" },
        if r.rolled_back { "1" } else { "0" },
        escape_field(&r.summary),
        escape_field(&details_joined),
        escape_field(snap)
    )
}

pub fn decode_report_line(line: &str) -> Option<ApplyReport> {
    let mut parts = line.splitn(6, '|');
    if parts.next()? != "REPORT" {
        return None;
    }
    let success = parts.next()? == "1";
    let rolled_back = parts.next()? == "1";
    let summary = unescape_field(parts.next()?);
    let details_raw = unescape_field(parts.next()?);
    let details = if details_raw.is_empty() {
        Vec::new()
    } else {
        details_raw.lines().map(ToString::to_string).collect()
    };
    let snap_raw = unescape_field(parts.next()?);
    let snapshot_ini = if snap_raw.is_empty() {
        None
    } else {
        Some(snap_raw)
    };
    Some(ApplyReport {
        success,
        rolled_back,
        summary,
        details,
        snapshot_ini,
    })
}

// --- CLI 引数エンコード・デコード（一時ファイル不使用） ---

/// 特権ワーカーへ渡すコマンドライン操作種別。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerCommand {
    Apply(ApplyTask),
    Restore {
        snapshot: SnapshotRecord,
        pipe_name: Option<String>,
    },
}

/// `ApplyTask` を `netprofile-apply.exe` 向け CLI 引数配列へエンコードする。
pub fn encode_apply_args(task: &ApplyTask) -> Vec<String> {
    let mut args = vec![
        "--mode".into(),
        "apply".into(),
        "--adapter-guid".into(),
        task.adapter_guid.clone(),
        "--profile-id".into(),
        task.profile.id.clone(),
        "--profile-name".into(),
        task.profile.name.clone(),
        "--auto-rollback".into(),
        if task.auto_rollback { "1" } else { "0" }.into(),
        "--v4-mode".into(),
        task.profile.ipv4.ip_mode.as_str().into(),
        "--v4-dns-mode".into(),
        task.profile.ipv4.dns_mode.as_str().into(),
        "--v6-mode".into(),
        task.profile.ipv6.ip_mode.as_str().into(),
        "--v6-dns-mode".into(),
        task.profile.ipv6.dns_mode.as_str().into(),
    ];
    if let Some(p) = &task.pipe_name {
        args.push("--pipe".into());
        args.push(p.clone());
    }
    if let Some(a) = task.profile.ipv4.address {
        args.push("--v4-addr".into());
        args.push(a.to_string());
    }
    if let Some(m) = task.profile.ipv4.subnet_mask {
        args.push("--v4-mask".into());
        args.push(m.to_string());
    }
    if let Some(g) = task.profile.ipv4.gateway {
        args.push("--v4-gw".into());
        args.push(g.to_string());
    }
    if let Some(d1) = task.profile.ipv4.primary_dns {
        args.push("--v4-dns1".into());
        args.push(d1.to_string());
    }
    if let Some(d2) = task.profile.ipv4.secondary_dns {
        args.push("--v4-dns2".into());
        args.push(d2.to_string());
    }
    if let Some(a) = task.profile.ipv6.address {
        args.push("--v6-addr".into());
        args.push(a.to_string());
    }
    if let Some(pref) = task.profile.ipv6.prefix_length {
        args.push("--v6-prefix".into());
        args.push(pref.to_string());
    }
    if let Some(g) = task.profile.ipv6.gateway {
        args.push("--v6-gw".into());
        args.push(g.to_string());
    }
    if let Some(d1) = task.profile.ipv6.primary_dns {
        args.push("--v6-dns1".into());
        args.push(d1.to_string());
    }
    if let Some(d2) = task.profile.ipv6.secondary_dns {
        args.push("--v6-dns2".into());
        args.push(d2.to_string());
    }
    args
}

/// `SnapshotRecord` 復元用の CLI 引数配列へエンコードする。
pub fn encode_restore_args(snap: &SnapshotRecord, pipe_name: Option<&str>) -> Vec<String> {
    let serialized = escape_field(&SnapshotStore::serialize(snap));
    let mut args = vec![
        "--mode".into(),
        "restore".into(),
        "--snapshot-data".into(),
        serialized,
    ];
    if let Some(p) = pipe_name {
        args.push("--pipe".into());
        args.push(p.to_string());
    }
    args
}

/// Windows コマンドライン引数文字列として安全にクォート結合する（`ShellExecuteExW` 用）。
pub fn join_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_windows_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// CLI 引数ペアから `--pipe` の値を抽出する。重複指定または不正名の場合は `None` を返す。
pub fn extract_unique_valid_pipe_name(args: &[String]) -> Option<String> {
    let mut found: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--pipe" {
            let val = args.get(i + 1)?;
            if found.is_some() || !is_valid_pipe_name(val) {
                return None;
            }
            found = Some(val.clone());
            i += 2;
        } else if args[i].starts_with("--") {
            i += 2;
        } else {
            i += 1;
        }
    }
    found
}

/// `netprofile-apply.exe` の CLI 引数をパースし、全入力を再検証する。
pub fn decode_worker_args(args: &[String]) -> Result<WorkerCommand, NetError> {
    let mut mode = String::new();
    let mut pipe_name: Option<String> = None;
    let mut adapter_guid = String::new();
    let mut profile_id = "cli_task".to_string();
    let mut profile_name = "CLIプロファイル".to_string();
    let mut auto_rollback = true;
    let mut v4 = Ipv4Profile::default();
    let mut v6 = Ipv6Profile::default();
    let mut snapshot_data: Option<String> = None;
    let mut seen_keys = HashSet::new();

    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if !seen_keys.insert(key) {
            return Err(NetError::new(format!(
                "引数 {key} が重複指定されています。"
            )));
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| NetError::new(format!("引数 {key} の値が不足しています。")))?;
        match key {
            "--mode" => mode = val.clone(),
            "--pipe" => {
                if !is_valid_pipe_name(val) {
                    return Err(NetError::new("不正なパイプ名が指定されました。"));
                }
                pipe_name = Some(val.clone());
            }
            "--adapter-guid" => adapter_guid = val.clone(),
            "--profile-id" => profile_id = val.clone(),
            "--profile-name" => profile_name = val.clone(),
            "--auto-rollback" => {
                auto_rollback = if val == "1" || val.eq_ignore_ascii_case("true") {
                    true
                } else if val == "0" || val.eq_ignore_ascii_case("false") {
                    false
                } else {
                    return Err(NetError::new(
                        "不正な --auto-rollback です（1/0/true/false を指定してください）。",
                    ));
                };
            }
            "--v4-mode" => {
                v4.ip_mode =
                    Ipv4Mode::parse(val).ok_or_else(|| NetError::new("不正な --v4-mode です。"))?;
            }
            "--v4-addr" => {
                v4.address = Some(
                    val.parse::<Ipv4Addr>()
                        .map_err(|_| NetError::new("不正な --v4-addr です。"))?,
                );
            }
            "--v4-mask" => {
                v4.subnet_mask = Some(
                    val.parse::<Ipv4Addr>()
                        .map_err(|_| NetError::new("不正な --v4-mask です。"))?,
                );
            }
            "--v4-gw" => {
                v4.gateway = Some(
                    val.parse::<Ipv4Addr>()
                        .map_err(|_| NetError::new("不正な --v4-gw です。"))?,
                );
            }
            "--v4-dns-mode" => {
                v4.dns_mode = DnsMode::parse(val)
                    .ok_or_else(|| NetError::new("不正な --v4-dns-mode です。"))?;
            }
            "--v4-dns1" => {
                v4.primary_dns = Some(
                    val.parse::<Ipv4Addr>()
                        .map_err(|_| NetError::new("不正な --v4-dns1 です。"))?,
                );
            }
            "--v4-dns2" => {
                v4.secondary_dns = Some(
                    val.parse::<Ipv4Addr>()
                        .map_err(|_| NetError::new("不正な --v4-dns2 です。"))?,
                );
            }
            "--v6-mode" => {
                v6.ip_mode =
                    Ipv6Mode::parse(val).ok_or_else(|| NetError::new("不正な --v6-mode です。"))?;
            }
            "--v6-addr" => {
                v6.address = Some(
                    val.parse::<Ipv6Addr>()
                        .map_err(|_| NetError::new("不正な --v6-addr です。"))?,
                );
            }
            "--v6-prefix" => {
                let p = val
                    .parse::<u8>()
                    .map_err(|_| NetError::new("不正な --v6-prefix です。"))?;
                if !(1..=128).contains(&p) {
                    return Err(NetError::new(
                        "不正な --v6-prefix です（1〜128 を指定してください）。",
                    ));
                }
                v6.prefix_length = Some(p);
            }
            "--v6-gw" => {
                v6.gateway = Some(
                    val.parse::<Ipv6Addr>()
                        .map_err(|_| NetError::new("不正な --v6-gw です。"))?,
                );
            }
            "--v6-dns-mode" => {
                v6.dns_mode = DnsMode::parse(val)
                    .ok_or_else(|| NetError::new("不正な --v6-dns-mode です。"))?;
            }
            "--v6-dns1" => {
                v6.primary_dns = Some(
                    val.parse::<Ipv6Addr>()
                        .map_err(|_| NetError::new("不正な --v6-dns1 です。"))?,
                );
            }
            "--v6-dns2" => {
                v6.secondary_dns = Some(
                    val.parse::<Ipv6Addr>()
                        .map_err(|_| NetError::new("不正な --v6-dns2 です。"))?,
                );
            }
            "--snapshot-data" => snapshot_data = Some(val.clone()),
            _ => return Err(NetError::new(format!("未知の引数です: {key}"))),
        }
        i += 2;
    }

    match mode.as_str() {
        "apply" => {
            validate_adapter_guid(&adapter_guid).map_err(|e| NetError::new(e.message))?;
            let profile = NetworkProfile {
                id: profile_id,
                name: profile_name,
                preferred_adapter_guid: None,
                memo: String::new(),
                ipv4: v4,
                ipv6: v6,
            };
            validate_profile(&profile).map_err(|e| NetError::new(e.message))?;
            Ok(WorkerCommand::Apply(ApplyTask {
                adapter_guid,
                profile,
                auto_rollback,
                pipe_name,
            }))
        }
        "restore" => {
            let raw = snapshot_data
                .ok_or_else(|| NetError::new("--snapshot-data が指定されていません。"))?;
            let decoded = unescape_field(&raw);
            let snapshot = SnapshotStore::parse(&decoded)
                .ok_or_else(|| NetError::new("スナップショットデータの解析に失敗しました。"))?;
            Ok(WorkerCommand::Restore {
                snapshot,
                pipe_name,
            })
        }
        _ => Err(NetError::new(
            "--mode には apply または restore を指定してください。",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_apply_args_roundtrip() {
        let task = ApplyTask {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            profile: NetworkProfile {
                id: "office_1".into(),
                name: "職場 LAN".into(),
                preferred_adapter_guid: None,
                memo: String::new(),
                ipv4: Ipv4Profile {
                    ip_mode: Ipv4Mode::Static,
                    address: Some(Ipv4Addr::new(192, 168, 10, 50)),
                    subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                    gateway: Some(Ipv4Addr::new(192, 168, 10, 1)),
                    dns_mode: DnsMode::Manual,
                    primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                    secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
                },
                ipv6: Ipv6Profile {
                    ip_mode: Ipv6Mode::Auto,
                    dns_mode: DnsMode::Auto,
                    ..Default::default()
                },
            },
            auto_rollback: true,
            pipe_name: Some(r"\\.\pipe\netprofile_1234_abcd_1".into()),
        };
        let encoded = encode_apply_args(&task);
        let decoded = decode_worker_args(&encoded).unwrap();
        assert_eq!(decoded, WorkerCommand::Apply(task));
    }

    #[test]
    fn test_named_pipe_dacl_and_pid_verified_roundtrip() {
        let pipe_name = generate_pipe_name();
        assert!(is_valid_pipe_name(&pipe_name));
        let server = NamedPipeServer::create(&pipe_name).unwrap();
        let name_clone = pipe_name.clone();
        let client_thread = std::thread::spawn(move || {
            let client = NamedPipeClient::connect(&name_clone).unwrap();
            client
                .send_progress(&ApplyStepProgress {
                    step_index: 1,
                    total_steps: 2,
                    message: "IPv4|適用中\n確認".into(),
                })
                .unwrap();
            client
                .send_report(&ApplyReport {
                    success: true,
                    rolled_back: false,
                    summary: "完了しました".into(),
                    details: vec!["line1".into(), "line2".into()],
                    snapshot_ini: Some(
                        "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\n"
                            .into(),
                    ),
                })
                .unwrap();
        });

        let mut progress_msgs = Vec::new();
        let rep = server
            .accept_and_read(Some(std::process::id()), |p| progress_msgs.push(p))
            .unwrap();
        client_thread.join().unwrap();
        assert_eq!(progress_msgs.len(), 1);
        assert_eq!(progress_msgs[0].message, "IPv4|適用中\n確認");
        assert!(rep.success);
        assert_eq!(rep.details, vec!["line1", "line2"]);
        assert!(rep.snapshot_ini.unwrap().contains("adapter_guid="));
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn test_overlapped_x64_size() {
        assert_eq!(std::mem::size_of::<OVERLAPPED>(), 32);
    }

    #[test]
    fn test_named_pipe_utf8_across_4096_boundary() {
        let pipe_name = generate_pipe_name();
        let server = NamedPipeServer::create(&pipe_name).unwrap();
        let name_clone = pipe_name.clone();
        let long_jp = "あいうえおかきくけこ".repeat(250);
        let expected_jp = long_jp.clone();

        let client_thread = std::thread::spawn(move || {
            let client = NamedPipeClient::connect(&name_clone).unwrap();
            client
                .send_report(&ApplyReport {
                    success: true,
                    rolled_back: false,
                    summary: "境界テスト完了".into(),
                    details: vec![long_jp],
                    snapshot_ini: None,
                })
                .unwrap();
        });

        let rep = server
            .accept_and_read(Some(std::process::id()), |_| {})
            .unwrap();
        client_thread.join().unwrap();
        assert_eq!(rep.details, vec![expected_jp]);
        assert!(!rep.details[0].contains('\u{FFFD}'));
    }

    #[test]
    fn test_named_pipe_cancel_without_client_returns_promptly() {
        let pipe_name = generate_pipe_name();
        let server = NamedPipeServer::create(&pipe_name).unwrap();
        let token = server.cancel_token();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            token.cancel_connect();
        });
        let res = server.accept_and_read(Some(std::process::id()), |_| {});
        canceller.join().unwrap();
        assert!(res.is_err());
    }

    #[test]
    fn test_decode_worker_args_rejects_duplicate_pipe() {
        let pipe_name = r"\\.\pipe\netprofile_1234_abcd_1".to_string();
        let args = vec![
            "--mode".into(),
            "restore".into(),
            "--pipe".into(),
            pipe_name.clone(),
            "--pipe".into(),
            r"\\.\pipe\netprofile_1234_abcd_2".into(),
            "--snapshot-data".into(),
            "[Snapshot]".into(),
        ];
        assert!(decode_worker_args(&args).is_err());
        assert_eq!(extract_unique_valid_pipe_name(&args), None);

        let single_args = vec!["--pipe".into(), pipe_name.clone()];
        assert_eq!(
            extract_unique_valid_pipe_name(&single_args),
            Some(pipe_name)
        );
    }

    #[test]
    fn test_decode_worker_args_rejects_invalid_auto_rollback_and_v6_prefix() {
        let base_ok = vec![
            "--mode".into(),
            "apply".into(),
            "--adapter-guid".into(),
            "{12345678-1234-1234-1234-123456789ABC}".into(),
        ];

        let mut bad_rb = base_ok.clone();
        bad_rb.extend(["--auto-rollback".into(), "yes".into()]);
        assert!(decode_worker_args(&bad_rb).is_err());

        let mut bad_pref = base_ok;
        bad_pref.extend(["--v6-prefix".into(), "129".into()]);
        assert!(decode_worker_args(&bad_pref).is_err());
    }
}
