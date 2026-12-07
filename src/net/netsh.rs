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
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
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

    let deadline = Instant::now() + Duration::from_secs(NETSH_COMMAND_TIMEOUT_SECS);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    terminate_and_join(&mut child, stdout_handle, stderr_handle);
                    return Err(NetError::new(format!(
                        "netsh コマンドがタイムアウトしました ({NETSH_COMMAND_TIMEOUT_SECS}秒): {}",
                        args.join(" ")
                    )));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                terminate_and_join(&mut child, stdout_handle, stderr_handle);
                return Err(NetError::new(format!("netsh 終了待機に失敗しました: {e}")));
            }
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
        Err(NetError::new(format!(
            "netsh 失敗 [{}]: {}",
            args.join(" "),
            detail
        )))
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
}
