//! 現ユーザー SID 限定 DACL・PID 検証・OVERLAPPED キャンセル対応の名前付きパイプ通信。

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::model::{ApplyReport, ApplyStepProgress};
use crate::net::NetError;

use super::protocol::{
    decode_progress_line, decode_report_line, encode_progress_line, encode_report_line,
};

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

struct RawHandleGuard(isize);

impl RawHandleGuard {
    #[cfg(windows)]
    fn new(handle: isize) -> Option<Self> {
        if handle == 0 || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle))
        }
    }

    #[cfg(windows)]
    fn raw(&self) -> isize {
        self.0
    }
}

impl Drop for RawHandleGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: 保持中の有効な Win32 HANDLE を閉じる。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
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
    let mut raw_token: isize = 0;
    // SAFETY: GetCurrentProcess は疑似ハンドルを返す。
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut raw_token) };
    if ok == 0 {
        return None;
    }
    let token = RawHandleGuard::new(raw_token)?;
    let mut needed: u32 = 0;
    // SAFETY: 必要サイズ取得。
    unsafe {
        GetTokenInformation(
            token.raw(),
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &raw mut needed,
        );
    }
    if needed == 0 || needed > 4096 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: 確保済みバッファへ TOKEN_USER を取得。
    let ok2 = unsafe {
        GetTokenInformation(
            token.raw(),
            TOKEN_USER_CLASS,
            buf.as_mut_ptr().cast::<c_void>(),
            needed,
            &raw mut needed,
        )
    };
    drop(token);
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

struct EventHandle(RawHandleGuard);

// SAFETY: Win32 Event ハンドルはスレッド間共有および SetEvent/WaitForMultipleObjects 呼び出しが安全。
unsafe impl Send for EventHandle {}
// SAFETY: 同上。
unsafe impl Sync for EventHandle {}

impl EventHandle {
    #[cfg(windows)]
    fn new_manual_reset() -> Result<Self, NetError> {
        // SAFETY: 無名手動リセット・初期非シグナル状態のイベントを生成する。
        let h = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        RawHandleGuard::new(h).map(Self).ok_or_else(|| {
            NetError::new(format!(
                "パイプ制御用イベントの生成に失敗しました: {}",
                std::io::Error::last_os_error()
            ))
        })
    }

    #[cfg(windows)]
    fn raw(&self) -> isize {
        self.0.raw()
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
            SetEvent(self.cancel_connect.raw());
        }
    }

    /// 接続待機・読み取り待機の双方を即座に中断する（タイムアウト時等）。
    pub fn cancel_all(&self) {
        #[cfg(windows)]
        // SAFETY: 有効なイベントハンドルへ SetEvent する。
        unsafe {
            SetEvent(self.cancel_connect.raw());
            SetEvent(self.cancel_all.raw());
        }
    }
}

/// 現ユーザー SID＋BUILTIN\Administrators のみに限定した名前付きパイプサーバー。
pub struct NamedPipeServer {
    handle: RawHandleGuard,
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
            NetError::new(
                "現在のユーザー情報を取得できないため、特権処理との通信路を作成できません。",
            )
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
                "特権処理との通信路のアクセス制御設定に失敗しました。",
            ));
        }

        let mut sa = SECURITY_ATTRIBUTES {
            n_length: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lp_security_descriptor: sd,
            b_inherit_handle: 0,
        };
        let name_w: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 厳格 DACL + OVERLAPPED + FIRST_PIPE_INSTANCE + PIPE_REJECT_REMOTE_CLIENTS で作成。
        let raw_handle = unsafe {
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
        let handle = RawHandleGuard::new(raw_handle).ok_or_else(|| {
            NetError::new(format!(
                "特権処理との通信路を作成できませんでした (エラー: {})",
                std::io::Error::last_os_error()
            ))
        })?;

        let io_event = EventHandle::new_manual_reset()?;
        let cancel_connect = Arc::new(EventHandle::new_manual_reset()?);
        let cancel_all = Arc::new(EventHandle::new_manual_reset()?);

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
        self.wait_for_connection()?;
        self.verify_client_pid(expected_pid)?;

        let mut total_bytes = 0usize;
        let mut chunk = [0u8; 4096];
        let mut pending_bytes: Vec<u8> = Vec::new();
        let mut final_report: Option<ApplyReport> = None;

        while let Some(read_bytes) = self.read_overlapped_chunk(&mut chunk)? {
            total_bytes = total_bytes.saturating_add(read_bytes);
            if total_bytes > MAX_PIPE_TOTAL_BYTES {
                return Err(NetError::new(
                    "特権処理からの受信データ量が上限 (4 MiB) を超えたため中止しました。",
                ));
            }
            // 生バイト列で改行位置まで蓄積し、UTF-8 多バイト文字のチャンク境界分断を防ぐ
            pending_bytes.extend_from_slice(&chunk[..read_bytes]);
            drain_complete_lines(&mut pending_bytes, &mut on_progress, &mut final_report);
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

        final_report.ok_or_else(|| NetError::new("特権処理から完了結果を受け取れませんでした。"))
    }

    #[cfg(windows)]
    fn wait_for_connection(&self) -> Result<(), NetError> {
        // SAFETY: オーバーラップ接続待機（キャンセルイベントによる即時解除対応）。
        unsafe {
            ResetEvent(self.io_event.raw());
        }
        let mut ov = OVERLAPPED {
            h_event: self.io_event.raw(),
            ..Default::default()
        };
        // SAFETY: 有効なパイプハンドルに対してオーバーラップ接続待機する。
        let connected =
            unsafe { ConnectNamedPipe(self.handle.raw(), (&raw mut ov).cast::<c_void>()) };
        if connected != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        if err == ERROR_PIPE_CONNECTED {
            return Ok(());
        }
        if err != ERROR_IO_PENDING {
            return Err(NetError::new(format!(
                "特権処理からの応答待機に失敗しました (エラー: {err})"
            )));
        }

        let handles = [
            self.io_event.raw(),
            self.cancel_connect.raw(),
            self.cancel_all.raw(),
        ];
        // SAFETY: 3 イベント（IO 完了 / 接続キャンセル / 全キャンセル）の待機。
        let wait_rc = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) };
        if wait_rc != WAIT_OBJECT_0 {
            cancel_overlapped_io(self.handle.raw(), &mut ov);
            return Err(NetError::new(
                "特権処理からの応答待機がキャンセルされました。",
            ));
        }

        let mut transferred: u32 = 0;
        // SAFETY: IO 完了後のステータス確定。
        let ok =
            unsafe { GetOverlappedResult(self.handle.raw(), &raw mut ov, &raw mut transferred, 1) };
        if ok == 0 {
            let ov_err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
            if ov_err != ERROR_PIPE_CONNECTED {
                return Err(NetError::new(format!(
                    "特権処理からの応答待機に失敗しました (エラー: {ov_err})"
                )));
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    fn verify_client_pid(&self, expected_pid: Option<u32>) -> Result<(), NetError> {
        let Some(exp_pid) = expected_pid else {
            return Ok(());
        };
        let mut client_pid: u32 = 0;
        // SAFETY: 接続済みパイプからクライアント PID を取得してなりすましを遮断する。
        let ok = unsafe { GetNamedPipeClientProcessId(self.handle.raw(), &raw mut client_pid) };
        if ok == 0 || client_pid != exp_pid {
            return Err(NetError::new(format!(
                "特権処理のプロセス検証に失敗したため通信を遮断しました (期待: {exp_pid}, 実際: {client_pid})"
            )));
        }
        Ok(())
    }

    #[cfg(windows)]
    fn read_overlapped_chunk(&self, chunk: &mut [u8]) -> Result<Option<usize>, NetError> {
        // SAFETY: オーバーラップ読み取り開始前にイベントをリセットする。
        unsafe {
            ResetEvent(self.io_event.raw());
        }
        let mut ov = OVERLAPPED {
            h_event: self.io_event.raw(),
            ..Default::default()
        };
        let mut read_bytes: u32 = 0;
        // SAFETY: 有効なバッファへオーバーラップ読み取りする。
        let ok = unsafe {
            ReadFile(
                self.handle.raw(),
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &raw mut read_bytes,
                (&raw mut ov).cast::<c_void>(),
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
            if err == ERROR_BROKEN_PIPE {
                return Ok(None);
            }
            if err != ERROR_IO_PENDING {
                return Err(NetError::new(format!(
                    "特権処理からの結果読み取りに失敗しました (エラー: {err})"
                )));
            }
            let handles = [self.io_event.raw(), self.cancel_all.raw()];
            // SAFETY: IO 完了または強制中断イベントを待機する。
            let wait_rc = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            if wait_rc != WAIT_OBJECT_0 {
                cancel_overlapped_io(self.handle.raw(), &mut ov);
                return Err(NetError::new(
                    "特権処理からの結果読み取りがキャンセルされました。",
                ));
            }
            // SAFETY: IO 完了後の読み取りバイト数を取得する。
            let ov_ok = unsafe {
                GetOverlappedResult(self.handle.raw(), &raw mut ov, &raw mut read_bytes, 1)
            };
            if ov_ok == 0 {
                let ov_err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
                if ov_err == ERROR_BROKEN_PIPE {
                    return Ok(None);
                }
                if ov_err == ERROR_OPERATION_ABORTED {
                    return Err(NetError::new(
                        "特権処理からの結果読み取りが中断されました。",
                    ));
                }
                return Err(NetError::new(format!(
                    "特権処理からの結果読み取りに失敗しました (エラー: {ov_err})"
                )));
            }
        }
        if read_bytes == 0 {
            Ok(None)
        } else {
            Ok(Some(read_bytes as usize))
        }
    }
}

#[cfg(windows)]
fn cancel_overlapped_io(handle: isize, ov: &mut OVERLAPPED) {
    let mut transferred: u32 = 0;
    // SAFETY: スタック上の ov / chunk が解放される前に必ず CancelIoEx 完了を待機する。
    unsafe {
        CancelIoEx(handle, &raw mut *ov);
        GetOverlappedResult(handle, &raw mut *ov, &raw mut transferred, 1);
    }
}

#[cfg(windows)]
fn drain_complete_lines<F>(
    pending_bytes: &mut Vec<u8>,
    on_progress: &mut F,
    final_report: &mut Option<ApplyReport>,
) where
    F: FnMut(ApplyStepProgress),
{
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
            *final_report = Some(rep);
        }
    }
}

/// 特権ワーカー側から親の名前付きパイプへ進捗・完了レポートを書き込むクライアント。
pub struct NamedPipeClient {
    handle: RawHandleGuard,
}

impl NamedPipeClient {
    #[cfg(windows)]
    pub fn connect(pipe_name: &str) -> Result<Self, NetError> {
        if !is_valid_pipe_name(pipe_name) {
            return Err(NetError::new("不正な名前付きパイプ名です。"));
        }
        let name_w: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 親サーバーが開いた名前付きパイプへ書き込み専用で接続する。
        let raw_handle = unsafe {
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
        let handle = RawHandleGuard::new(raw_handle).ok_or_else(|| {
            NetError::new(format!(
                "親プロセスとの通信路への接続に失敗しました: {}",
                std::io::Error::last_os_error()
            ))
        })?;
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
            FlushFileBuffers(self.handle.raw());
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
                        self.handle.raw(),
                        data.as_ptr(),
                        chunk_len,
                        &raw mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 || written == 0 {
                    return Err(NetError::new("親プロセスへの結果送信に失敗しました。"));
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
