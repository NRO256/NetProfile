//! `netprofile.exe` ↔ `netprofile-apply.exe` 間の安全な IPC 層。
//! 一時ファイル媒介を完全廃止し、CLI 引数による指示渡し＋
//! 現ユーザー SID 限定 DACL・クライアント PID 検証付き名前付きパイプで進捗・結果を送受信する。

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};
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
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const ERROR_PIPE_CONNECTED: u32 = 535;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const SDDL_REVISION_1: u32 = 1;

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

/// 現ユーザー SID＋BUILTIN\Administrators のみに限定した名前付きパイプサーバー。
pub struct NamedPipeServer {
    handle: isize,
}

impl NamedPipeServer {
    #[cfg(windows)]
    pub fn create(pipe_name: &str) -> Result<Self, NetError> {
        if !is_valid_pipe_name(pipe_name) {
            return Err(NetError::new("不正な名前付きパイプ名です。"));
        }
        // 現ユーザー SID と Administrators のみアクセス許可する SDDL
        let sddl = if let Some(sid) = current_user_sid_string() {
            format!("D:(A;;GA;;;{sid})(A;;GA;;;BA)")
        } else {
            "D:(A;;GA;;;OW)(A;;GA;;;BA)".to_string()
        };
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
        // SAFETY: 厳格 DACL + PIPE_REJECT_REMOTE_CLIENTS で単一インスタンス作成。
        let handle = unsafe {
            CreateNamedPipeW(
                name_w.as_ptr(),
                PIPE_ACCESS_INBOUND,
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
        Ok(Self { handle })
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
        // SAFETY: 有効なパイプハンドルに対して接続待機する。
        let connected = unsafe { ConnectNamedPipe(self.handle, std::ptr::null_mut()) };
        if connected == 0 {
            let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
            if err != ERROR_PIPE_CONNECTED {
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

        let mut all = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut pending_line = String::new();
        let mut final_report: Option<ApplyReport> = None;

        while all.len() < 512 * 1024 {
            let mut read_bytes: u32 = 0;
            // SAFETY: 有効なバッファへ読み取る。
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    &raw mut read_bytes,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read_bytes == 0 {
                break;
            }
            all.extend_from_slice(&chunk[..read_bytes as usize]);
            pending_line.push_str(&String::from_utf8_lossy(&chunk[..read_bytes as usize]));
            while let Some(pos) = pending_line.find('\n') {
                let line = pending_line[..pos].trim_end_matches('\r').to_string();
                pending_line.drain(..=pos);
                if let Some(prog) = decode_progress_line(&line) {
                    on_progress(prog);
                } else if let Some(rep) = decode_report_line(&line) {
                    final_report = Some(rep);
                }
            }
        }
        if !pending_line.trim().is_empty()
            && let Some(rep) = decode_report_line(pending_line.trim())
        {
            final_report = Some(rep);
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

    pub fn send_progress(&self, prog: &ApplyStepProgress) {
        let line = encode_progress_line(prog);
        let _ = self.write_all(line.as_bytes());
    }

    pub fn send_report(&self, report: &ApplyReport) {
        let line = encode_report_line(report);
        let _ = self.write_all(line.as_bytes());
        #[cfg(windows)]
        // SAFETY: バッファを親側へフラッシュする。
        unsafe {
            FlushFileBuffers(self.handle);
        }
    }

    fn write_all(&self, mut data: &[u8]) -> Result<(), NetError> {
        #[cfg(windows)]
        {
            while !data.is_empty() {
                let mut written: u32 = 0;
                // SAFETY: 有効なパイプハンドルへ書き込む。
                let ok = unsafe {
                    WriteFile(
                        self.handle,
                        data.as_ptr(),
                        data.len() as u32,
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

    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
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
            "--auto-rollback" => auto_rollback = val == "1" || val.eq_ignore_ascii_case("true"),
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
                v6.prefix_length = Some(
                    val.parse::<u8>()
                        .map_err(|_| NetError::new("不正な --v6-prefix です。"))?,
                );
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
            client.send_progress(&ApplyStepProgress {
                step_index: 1,
                total_steps: 2,
                message: "IPv4|適用中\n確認".into(),
            });
            client.send_report(&ApplyReport {
                success: true,
                rolled_back: false,
                summary: "完了しました".into(),
                details: vec!["line1".into(), "line2".into()],
                snapshot_ini: Some(
                    "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\n".into(),
                ),
            });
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
}
