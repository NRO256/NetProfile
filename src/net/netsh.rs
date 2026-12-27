//! `%SystemRoot%\System32\netsh.exe` の絶対パス実行・安全引数構築・並列パイプ読取モジュール。

use std::io::Read;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::net::NetError;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PIPE_READ_CAP_BYTES: usize = 256 * 1024;
const NETSH_COMMAND_TIMEOUT_SECS: u64 = 20;
const CP_ACP: u32 = 0;
#[cfg(windows)]
const WAIT_OBJECT_0: u32 = 0;
#[cfg(windows)]
const WAIT_TIMEOUT: u32 = 0x0000_0102;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
    fn WaitForSingleObject(h_handle: isize, dw_milliseconds: u32) -> u32;
    fn MultiByteToWideChar(
        code_page: u32,
        dw_flags: u32,
        lp_multi_byte_str: *const u8,
        cb_multi_byte: i32,
        lp_wide_char_str: *mut u16,
        cch_wide_char: i32,
    ) -> i32;
}

/// `%SystemRoot%\System32\netsh.exe` の絶対パスを解決する。
pub fn resolve_netsh_path() -> Result<PathBuf, NetError> {
    #[cfg(windows)]
    {
        let mut buf = [0u16; 260];
        // SAFETY: 有効なバッファポインタと長さを渡す。
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
        if len == 0 || (len as usize) >= buf.len() {
            return Err(NetError::new("System32 ディレクトリの取得に失敗しました。"));
        }
        let sys_dir = String::from_utf16_lossy(&buf[..len as usize]);
        let path = PathBuf::from(sys_dir).join("netsh.exe");
        if !path.is_file() {
            return Err(NetError::new(format!(
                "netsh.exe が見つかりません: {}",
                path.display()
            )));
        }
        Ok(path)
    }
    #[cfg(not(windows))]
    {
        Err(NetError::new("Windows 専用機能です。"))
    }
}

/// 出力バイト列を UTF-8 優先、非 UTF-8 時は Win32 `CP_ACP`（日本語 CP932 等）でデコードする。
pub fn decode_console_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.trim().to_string();
    }
    #[cfg(windows)]
    {
        let len = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
        // SAFETY: 必要文字数の問い合わせ。
        let wide_len =
            unsafe { MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
        if wide_len > 0 {
            let mut wide = vec![0u16; wide_len as usize];
            // SAFETY: 確保済みバッファへの変換。
            let written = unsafe {
                MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), wide_len)
            };
            if written > 0 {
                return String::from_utf16_lossy(&wide[..written as usize])
                    .trim()
                    .to_string();
            }
        }
    }
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn read_capped<R: Read>(mut reader: R, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    while out.len() < cap {
        let to_read = chunk.len().min(cap - out.len());
        match reader.read(&mut chunk[..to_read]) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
        }
    }
    // 上限超過分もパイプ詰まり防止のため読み捨てる
    let mut sink = [0u8; 4096];
    while let Ok(n) = reader.read(&mut sink) {
        if n == 0 {
            break;
        }
    }
    out
}

fn terminate_and_join(
    child: &mut std::process::Child,
    stdout_handle: Option<std::thread::JoinHandle<Vec<u8>>>,
    stderr_handle: Option<std::thread::JoinHandle<Vec<u8>>>,
) {
    let _ = child.kill();
    let _ = child.wait();
    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    if let Some(h) = stderr_handle {
        let _ = h.join();
    }
}

fn wait_child_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
) -> Result<Option<std::process::ExitStatus>, std::io::Error> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;

        if let Some(st) = child.try_wait()? {
            return Ok(Some(st));
        }
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return child.try_wait();
            }
            let remaining_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .min((u32::MAX - 1) as u128)
                .max(1) as u32;
            let handle = child.as_raw_handle() as isize;
            // SAFETY: Child が生存している間、AsRawHandle が返すプロセスハンドルは有効。
            let rc = unsafe { WaitForSingleObject(handle, remaining_ms) };
            if rc == WAIT_OBJECT_0 {
                return child.wait().map(Some);
            }
            if rc == WAIT_TIMEOUT {
                if Instant::now() >= deadline {
                    return child.try_wait();
                }
                continue;
            }
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(not(windows))]
    {
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait()? {
                Some(st) => return Ok(Some(st)),
                None => {
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

/// `netsh` のエラー出力が「対象インターフェイスで DHCP がすでに有効」であるか判定する。
/// 英語 (`DHCP is already enabled`) および日本語の実語順
/// （例: `DHCP は既にこのインターフェイスで有効になっています。`）の両方に対応する。
pub fn is_dhcp_already_enabled_error(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("dhcp is already enabled") {
        return true;
    }
    lower.contains("dhcp")
        && (detail.contains("既に") || detail.contains("すでに"))
        && detail.contains("有効")
}

/// `netsh` のコマンド内容とエラー出力から、一般利用者向けの平易な説明メッセージを組み立てる。
pub fn format_netsh_error(args: &[String], detail: &str) -> String {
    let action = summarize_netsh_action(args);
    let lower = detail.to_ascii_lowercase();
    let reason = if lower.contains("access is denied")
        || lower.contains("requires elevation")
        || detail.contains("アクセスが拒否")
        || detail.contains("管理者")
        || detail.contains("昇格")
    {
        "管理者権限が不足しているか、セキュリティソフトによって設定変更が遮断されました。管理者権限の確認（UAC）を承認した上で再試行してください。"
    } else if lower.contains("element not found")
        || lower.contains("not found")
        || detail.contains("要素が見つかりません")
        || detail.contains("見つかりません")
        || detail.contains("指定されたインターフェイス")
    {
        "対象のアダプタまたは設定項目が見つかりません。アダプタが取り外されたか無効化されていないか確認し、一覧を更新（F5）してください。"
    } else if is_dhcp_already_enabled_error(detail) {
        "このアダプタでは DHCP（自動取得）がすでに有効になっています。"
    } else if lower.contains("object already exists")
        || detail.contains("既に存在します")
        || detail.contains("すでに存在します")
    {
        "同じ IP アドレスまたは DNS 設定がすでに登録されています。"
    } else if lower.contains("parameter is incorrect")
        || lower.contains("invalid")
        || detail.contains("パラメーターが間違っています")
        || detail.contains("パラメータが間違っています")
        || detail.contains("無効")
    {
        "指定された IP アドレス・サブネットマスク・ゲートウェイ・DNS の値がアダプタの状態と合いません。設定内容を見直してください。"
    } else {
        "Windows のネットワーク設定変更コマンドが失敗しました。アダプタの接続状態や他ソフトの干渉を確認してください。"
    };
    format!(
        "{action}に失敗しました。{reason}\n詳細: {detail} (実行内容: {})",
        args.join(" ")
    )
}

fn summarize_netsh_action(args: &[String]) -> &'static str {
    let joined = args.join(" ").to_ascii_lowercase();
    if joined.contains("ipv4 set address") {
        "IPv4 アドレス設定"
    } else if joined.contains("ipv4 add address") {
        "IPv4 追加アドレス・ゲートウェイ設定"
    } else if joined.contains("ipv4") && joined.contains("dnsservers") {
        "IPv4 DNS 設定"
    } else if joined.contains("ipv6 set interface") {
        "IPv6 自動取得設定"
    } else if joined.contains("ipv6") && joined.contains("address") {
        "IPv6 アドレス設定"
    } else if joined.contains("ipv6") && joined.contains("route") {
        "IPv6 デフォルトルート設定"
    } else if joined.contains("ipv6") && joined.contains("dnsservers") {
        "IPv6 DNS 設定"
    } else {
        "ネットワーク設定変更"
    }
}

/// `netsh.exe` を絶対パス・非表示・並列パイプ読取・20秒タイムアウトで実行する。
pub fn run_netsh_command(args: &[String]) -> Result<String, NetError> {
    let netsh = resolve_netsh_path()?;
    let mut child = Command::new(&netsh)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| NetError::new(format!("netsh.exe の起動に失敗しました: {e}")))?;

    let stdout_handle = child
        .stdout
        .take()
        .map(|r| std::thread::spawn(move || read_capped(r, PIPE_READ_CAP_BYTES)));
    let stderr_handle = child
        .stderr
        .take()
        .map(|r| std::thread::spawn(move || read_capped(r, PIPE_READ_CAP_BYTES)));

    let status = match wait_child_with_timeout(
        &mut child,
        Duration::from_secs(NETSH_COMMAND_TIMEOUT_SECS),
    ) {
        Ok(Some(st)) => st,
        Ok(None) => {
            terminate_and_join(&mut child, stdout_handle, stderr_handle);
            let action = summarize_netsh_action(args);
            return Err(NetError::new(format!(
                "{action}が制限時間 ({NETSH_COMMAND_TIMEOUT_SECS}秒) 内に完了しませんでした。ネットワーク状態を確認してください。(実行内容: {})",
                args.join(" ")
            )));
        }
        Err(e) => {
            terminate_and_join(&mut child, stdout_handle, stderr_handle);
            return Err(NetError::new(format!(
                "ネットワーク設定コマンドの終了待機に失敗しました: {e}"
            )));
        }
    };

    let out_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let err_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let out_str = decode_console_bytes(&out_bytes);
    let err_str = decode_console_bytes(&err_bytes);

    if status.success() {
        Ok(out_str)
    } else {
        let detail = if !err_str.is_empty() {
            err_str
        } else if !out_str.is_empty() {
            out_str
        } else {
            format!("終了コード {:?}", status.code())
        };
        Err(NetError::new(format_netsh_error(args, &detail)))
    }
}

// --- 検証済み型のみから構成する netsh 引数ビルダー群 ---

pub fn args_v4_dhcp(if_index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "set".into(),
        "address".into(),
        format!("name={if_index}"),
        "source=dhcp".into(),
    ]
}

pub fn args_v4_static(
    if_index: u32,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Option<Ipv4Addr>,
    include_gateway_none: bool,
) -> Vec<String> {
    let mut args = vec![
        "interface".into(),
        "ipv4".into(),
        "set".into(),
        "address".into(),
        format!("name={if_index}"),
        "source=static".into(),
        format!("address={ip}"),
        format!("mask={mask}"),
    ];
    match gateway {
        Some(gw) => {
            args.push(format!("gateway={gw}"));
            args.push("gwmetric=1".into());
        }
        None if include_gateway_none => {
            args.push("gateway=none".into());
        }
        None => {}
    }
    args
}

pub fn args_v4_add_address(if_index: u32, ip: Ipv4Addr, mask: Ipv4Addr) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "add".into(),
        "address".into(),
        format!("name={if_index}"),
        format!("address={ip}"),
        format!("mask={mask}"),
    ]
}

pub fn args_v4_add_gateway(if_index: u32, gateway: Ipv4Addr, gwmetric: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "add".into(),
        "address".into(),
        format!("name={if_index}"),
        format!("gateway={gateway}"),
        format!("gwmetric={gwmetric}"),
    ]
}

pub fn args_v4_dns_auto(if_index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "set".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        "source=dhcp".into(),
    ]
}

pub fn args_v4_dns_primary(if_index: u32, dns: Ipv4Addr) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "set".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        "source=static".into(),
        format!("address={dns}"),
        "register=primary".into(),
        "validate=no".into(),
    ]
}

pub fn args_v4_dns_add(if_index: u32, dns: Ipv4Addr, index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv4".into(),
        "add".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        format!("address={dns}"),
        format!("index={index}"),
        "validate=no".into(),
    ]
}

pub fn args_v6_show_interface(if_index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "show".into(),
        "interface".into(),
        format!("interface={if_index}"),
    ]
}

/// `netsh interface ipv6 show interface` の出力からルーター探索 (SLAAC/RA) の有効状態を解析する。
pub fn parse_v6_router_discovery(output: &str) -> Option<bool> {
    for line in output.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        let matches_key = lower.contains("router discovery")
            || trimmed.contains("ルーター探索")
            || trimmed.contains("ルータ探索");
        if !matches_key {
            continue;
        }
        let val = trimmed
            .split_once(':')
            .or_else(|| trimmed.split_once('：'))
            .map(|(_, rhs)| rhs.trim())?;
        let val_lower = val.to_ascii_lowercase();
        if val_lower == "enabled" || val == "有効" {
            return Some(true);
        }
        if val_lower == "disabled" || val == "無効" {
            return Some(false);
        }
    }
    None
}

pub fn args_v6_router_discovery(if_index: u32, enabled: bool) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "set".into(),
        "interface".into(),
        format!("interface={if_index}"),
        format!(
            "routerdiscovery={}",
            if enabled { "enabled" } else { "disabled" }
        ),
    ]
}

pub fn args_v6_delete_address(if_index: u32, ip: Ipv6Addr) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "delete".into(),
        "address".into(),
        format!("interface={if_index}"),
        format!("address={ip}"),
    ]
}

pub fn args_v6_add_address(if_index: u32, ip: Ipv6Addr, prefix: u8) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "add".into(),
        "address".into(),
        format!("interface={if_index}"),
        format!("address={ip}/{prefix}"),
    ]
}

pub fn args_v6_delete_default_route(if_index: u32, nexthop: Option<Ipv6Addr>) -> Vec<String> {
    let mut args = vec![
        "interface".into(),
        "ipv6".into(),
        "delete".into(),
        "route".into(),
        "prefix=::/0".into(),
        format!("interface={if_index}"),
    ];
    if let Some(gw) = nexthop {
        args.push(format!("nexthop={gw}"));
    }
    args
}

pub fn args_v6_add_default_route(if_index: u32, nexthop: Ipv6Addr) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "add".into(),
        "route".into(),
        "prefix=::/0".into(),
        format!("interface={if_index}"),
        format!("nexthop={nexthop}"),
    ]
}

pub fn args_v6_dns_auto(if_index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "set".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        "source=dhcp".into(),
    ]
}

pub fn args_v6_dns_primary(if_index: u32, dns: Ipv6Addr) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "set".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        "source=static".into(),
        format!("address={dns}"),
        "validate=no".into(),
    ]
}

pub fn args_v6_dns_add(if_index: u32, dns: Ipv6Addr, index: u32) -> Vec<String> {
    vec![
        "interface".into(),
        "ipv6".into(),
        "add".into(),
        "dnsservers".into(),
        format!("name={if_index}"),
        format!("address={dns}"),
        format!("index={index}"),
        "validate=no".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_netsh_path_points_to_system32() {
        let p = resolve_netsh_path().expect("netsh.exe must exist");
        let s = p.to_string_lossy().to_ascii_lowercase();
        assert!(s.contains("system32") && s.ends_with("netsh.exe"));
    }

    #[test]
    fn test_netsh_arg_builders() {
        let a1 = args_v4_static(
            12,
            Ipv4Addr::new(192, 168, 1, 50),
            Ipv4Addr::new(255, 255, 255, 0),
            None,
            true,
        );
        assert_eq!(
            a1,
            vec![
                "interface",
                "ipv4",
                "set",
                "address",
                "name=12",
                "source=static",
                "address=192.168.1.50",
                "mask=255.255.255.0",
                "gateway=none",
            ]
        );
        let a2 = args_v6_router_discovery(12, false);
        assert_eq!(a2[5], "routerdiscovery=disabled");
    }

    #[test]
    fn test_parse_v6_router_discovery_en_and_ja() {
        let ja = "インタフェース イーサネット パラメーター\r\nルーター探索                             : 有効\r\n";
        assert_eq!(parse_v6_router_discovery(ja), Some(true));

        let en =
            "Interface Ethernet Parameters\r\nRouter Discovery                    : disabled\r\n";
        assert_eq!(parse_v6_router_discovery(en), Some(false));

        assert_eq!(parse_v6_router_discovery("unknown output"), None);
    }

    #[test]
    fn test_format_netsh_error_produces_plain_japanese_explanations() {
        let args = args_v4_static(
            12,
            Ipv4Addr::new(192, 168, 1, 50),
            Ipv4Addr::new(255, 255, 255, 0),
            None,
            true,
        );
        let denied = format_netsh_error(&args, "The requested operation requires elevation.");
        assert!(denied.starts_with("IPv4 アドレス設定に失敗しました。"));
        assert!(denied.contains("管理者権限"));
        assert!(denied.contains("詳細:"));

        let not_found = format_netsh_error(&args_v4_dns_auto(12), "要素が見つかりません。");
        assert!(not_found.starts_with("IPv4 DNS 設定に失敗しました。"));
        assert!(not_found.contains("一覧を更新（F5）"));

        let invalid = format_netsh_error(&args, "パラメーターが間違っています。");
        assert!(invalid.contains("設定内容を見直してください"));

        let fallback = format_netsh_error(&args_v6_router_discovery(12, true), "unknown err");
        assert!(fallback.starts_with("IPv6 自動取得設定に失敗しました。"));
    }

    #[test]
    fn test_is_dhcp_already_enabled_error_en_and_ja() {
        assert!(is_dhcp_already_enabled_error(
            "DHCP is already enabled on this interface."
        ));
        assert!(is_dhcp_already_enabled_error(
            "DHCP は既にこのインターフェイスで有効になっています。"
        ));
        assert!(is_dhcp_already_enabled_error(
            "dhcp はすでにこのインターフェイスで有効です。"
        ));
        assert!(!is_dhcp_already_enabled_error("要素が見つかりません。"));
        assert!(!is_dhcp_already_enabled_error("Access is denied."));

        let formatted = format_netsh_error(
            &args_v4_dhcp(12),
            "DHCP は既にこのインターフェイスで有効になっています。",
        );
        assert!(formatted.contains("DHCP（自動取得）がすでに有効になっています。"));
    }
}
