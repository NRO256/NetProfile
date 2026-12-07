//! `iphlpapi.dll`（`GetAdaptersAddresses`）を用いたネットワークアダプタ情報取得モジュール。
//! x64 Windows SDK（`iptypes.h`）準拠の ABI レイアウトを持ち、`size_of` / `offset_of` テストで検証する。

#![allow(clippy::upper_case_acronyms)]

use std::ffi::{CStr, c_void};
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::model::NetworkAdapterInfo;
use crate::net::NetError;
use crate::validation::is_ipv6_link_local;

const AF_UNSPEC: u32 = 0;
const AF_INET: u16 = 2;
const AF_INET6: u16 = 23;

const GAA_FLAG_INCLUDE_PREFIX: u32 = 0x0010;
const GAA_FLAG_INCLUDE_GATEWAYS: u32 = 0x0080;

const ERROR_SUCCESS: u32 = 0;
const ERROR_BUFFER_OVERFLOW: u32 = 111;
const ERROR_NO_DATA: u32 = 232;

const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_IEEE80211: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;

const IF_OPER_STATUS_UP: u32 = 1;
const IP_ADAPTER_DHCP_ENABLED: u32 = 0x0000_0004;
const IP_PREFIX_ORIGIN_MANUAL: i32 = 1;
const IP_SUFFIX_ORIGIN_MANUAL: i32 = 1;

#[repr(C)]
struct SOCKADDR {
    sa_family: u16,
    sa_data: [u8; 14],
}

#[repr(C)]
struct SOCKADDR_IN {
    sin_family: u16,
    sin_port: u16,
    sin_addr: [u8; 4],
    sin_zero: [u8; 8],
}

#[repr(C)]
struct SOCKADDR_IN6 {
    sin6_family: u16,
    sin6_port: u16,
    sin6_flowinfo: u32,
    sin6_addr: [u8; 16],
    sin6_scope_id: u32,
}

#[repr(C)]
struct SOCKET_ADDRESS {
    lp_sockaddr: *mut SOCKADDR,
    i_sockaddr_length: i32,
}

#[repr(C)]
struct IP_ADAPTER_UNICAST_ADDRESS_LH {
    length: u32,
    flags: u32,
    next: *mut IP_ADAPTER_UNICAST_ADDRESS_LH,
    address: SOCKET_ADDRESS,
    prefix_origin: i32,
    suffix_origin: i32,
    dad_state: i32,
    valid_lifetime: u32,
    preferred_lifetime: u32,
    lease_lifetime: u32,
    on_link_prefix_length: u8,
}

#[repr(C)]
struct IP_ADAPTER_DNS_SERVER_ADDRESS_XP {
    length: u32,
    reserved: u32,
    next: *mut IP_ADAPTER_DNS_SERVER_ADDRESS_XP,
    address: SOCKET_ADDRESS,
}

#[repr(C)]
struct IP_ADAPTER_GATEWAY_ADDRESS_LH {
    length: u32,
    reserved: u32,
    next: *mut IP_ADAPTER_GATEWAY_ADDRESS_LH,
    address: SOCKET_ADDRESS,
}

#[repr(C)]
struct IP_ADAPTER_ADDRESSES_LH {
    length: u32,
    if_index: u32,
    next: *mut IP_ADAPTER_ADDRESSES_LH,
    adapter_name: *mut i8,
    first_unicast_address: *mut IP_ADAPTER_UNICAST_ADDRESS_LH,
    first_anycast_address: *mut c_void,
    first_multicast_address: *mut c_void,
    first_dns_server_address: *mut IP_ADAPTER_DNS_SERVER_ADDRESS_XP,
    dns_suffix: *mut u16,
    description: *mut u16,
    friendly_name: *mut u16,
    physical_address: [u8; 8],
    physical_address_length: u32,
    flags: u32,
    mtu: u32,
    if_type: u32,
    oper_status: u32,
    ipv6_if_index: u32,
    zone_indices: [u32; 16],
    first_prefix: *mut c_void,
    transmit_link_speed: u64,
    receive_link_speed: u64,
    first_wins_server_address: *mut c_void,
    first_gateway_address: *mut IP_ADAPTER_GATEWAY_ADDRESS_LH,
    ipv4_metric: u32,
    ipv6_metric: u32,
    luid: u64,
}

#[cfg(windows)]
#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetAdaptersAddresses(
        family: u32,
        flags: u32,
        reserved: *mut c_void,
        adapter_addresses: *mut IP_ADAPTER_ADDRESSES_LH,
        size_pointer: *mut u32,
    ) -> u32;
}

/// ランタイム IP Helper API からネットワークアダプタ一覧を取得する。
pub fn list_adapters_runtime(include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
    #[cfg(not(windows))]
    {
        let _ = include_all;
        Ok(Vec::new())
    }

    #[cfg(windows)]
    {
        let Some((buf, _buf_len)) = query_adapters_buffer()? else {
            return Ok(Vec::new());
        };

        let mut results = Vec::new();
        let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();

        while !cur.is_null() {
            // SAFETY: GetAdaptersAddresses が構築した有効な連結リストノードを読み取る。
            let node = unsafe { &*cur };
            if should_include_adapter(node.if_type, include_all) {
                results.push(parse_adapter_node(node));
            }
            cur = node.next;
        }

        // 接続中を優先し、次いでフレンドリ名昇順で並べる
        results.sort_by(|a, b| {
            b.oper_up
                .cmp(&a.oper_up)
                .then_with(|| a.friendly_name.cmp(&b.friendly_name))
        });

        Ok(results)
    }
}

#[cfg(windows)]
fn query_adapters_buffer() -> Result<Option<(Vec<u64>, u32)>, NetError> {
    let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
    let word_bytes = std::mem::size_of::<u64>();
    let mut buf: Vec<u64> = vec![0u64; (32 * 1024usize).div_ceil(word_bytes)];
    let mut buf_len: u32 = (buf.len() * word_bytes) as u32;

    for _ in 0..4 {
        // SAFETY: Vec<u64> により 8 バイト境界アライメントを保証したまま GetAdaptersAddresses を呼び出す。
        let rc = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &raw mut buf_len,
            )
        };
        if rc == ERROR_SUCCESS {
            return Ok(if buf_len == 0 {
                None
            } else {
                Some((buf, buf_len))
            });
        }
        if rc == ERROR_NO_DATA {
            return Ok(None);
        }
        if rc == ERROR_BUFFER_OVERFLOW {
            let words = (buf_len as usize).div_ceil(word_bytes).max(1);
            buf.resize(words, 0);
            buf_len = (buf.len() * word_bytes) as u32;
            continue;
        }
        return Err(NetError::new(format!(
            "GetAdaptersAddresses に失敗しました (エラーコード: {rc})"
        )));
    }

    Err(NetError::new(
        "GetAdaptersAddresses のバッファ確保リトライ上限を超過しました。",
    ))
}

#[cfg(windows)]
fn should_include_adapter(if_type: u32, include_all: bool) -> bool {
    let is_standard_nic = if_type == IF_TYPE_ETHERNET_CSMACD || if_type == IF_TYPE_IEEE80211;
    include_all
        || !(if_type == IF_TYPE_SOFTWARE_LOOPBACK || if_type == IF_TYPE_TUNNEL || !is_standard_nic)
}

#[cfg(windows)]
struct UnicastAddresses {
    ipv4: Vec<(Ipv4Addr, u8)>,
    ipv6: Vec<(Ipv6Addr, u8)>,
    ipv6_link_local: Vec<Ipv6Addr>,
    ipv6_has_manual_address: bool,
}

#[cfg(windows)]
fn collect_unicast_addresses(first: *mut IP_ADAPTER_UNICAST_ADDRESS_LH) -> UnicastAddresses {
    let mut out = UnicastAddresses {
        ipv4: Vec::new(),
        ipv6: Vec::new(),
        ipv6_link_local: Vec::new(),
        ipv6_has_manual_address: false,
    };
    let mut u_ptr = first;
    while !u_ptr.is_null() {
        // SAFETY: 有効なユニキャストアドレス連結リストノード。
        let u_node = unsafe { &*u_ptr };
        if let Some(ip) = extract_sockaddr_ip(&u_node.address) {
            match ip {
                std::net::IpAddr::V4(v4) => {
                    out.ipv4.push((v4, u_node.on_link_prefix_length));
                }
                std::net::IpAddr::V6(v6) => {
                    if is_ipv6_link_local(v6) {
                        out.ipv6_link_local.push(v6);
                    } else {
                        if u_node.prefix_origin == IP_PREFIX_ORIGIN_MANUAL
                            || u_node.suffix_origin == IP_SUFFIX_ORIGIN_MANUAL
                        {
                            out.ipv6_has_manual_address = true;
                        }
                        out.ipv6.push((v6, u_node.on_link_prefix_length));
                    }
                }
            }
        }
        u_ptr = u_node.next;
    }
    out
}

#[cfg(windows)]
fn collect_gateway_addresses(
    first: *mut IP_ADAPTER_GATEWAY_ADDRESS_LH,
) -> (Vec<Ipv4Addr>, Vec<Ipv6Addr>) {
    let mut ipv4_gateways = Vec::new();
    let mut ipv6_gateways = Vec::new();
    let mut g_ptr = first;
    while !g_ptr.is_null() {
        // SAFETY: 有効なゲートウェイ連結リストノード。
        let g_node = unsafe { &*g_ptr };
        if let Some(ip) = extract_sockaddr_ip(&g_node.address) {
            match ip {
                std::net::IpAddr::V4(v4) => ipv4_gateways.push(v4),
                std::net::IpAddr::V6(v6) => ipv6_gateways.push(v6),
            }
        }
        g_ptr = g_node.next;
    }
    (ipv4_gateways, ipv6_gateways)
}

#[cfg(windows)]
fn collect_dns_addresses(
    first: *mut IP_ADAPTER_DNS_SERVER_ADDRESS_XP,
) -> (Vec<Ipv4Addr>, Vec<Ipv6Addr>) {
    let mut ipv4_dns_servers = Vec::new();
    let mut ipv6_dns_servers = Vec::new();
    let mut d_ptr = first;
    while !d_ptr.is_null() {
        // SAFETY: 有効な DNS サーバー連結リストノード。
        let d_node = unsafe { &*d_ptr };
        if let Some(ip) = extract_sockaddr_ip(&d_node.address) {
            match ip {
                std::net::IpAddr::V4(v4) => ipv4_dns_servers.push(v4),
                std::net::IpAddr::V6(v6) => ipv6_dns_servers.push(v6),
            }
        }
        d_ptr = d_node.next;
    }
    (ipv4_dns_servers, ipv6_dns_servers)
}

#[cfg(windows)]
fn parse_adapter_node(node: &IP_ADAPTER_ADDRESSES_LH) -> NetworkAdapterInfo {
    let unicast = collect_unicast_addresses(node.first_unicast_address);
    let (ipv4_gateways, ipv6_gateways) = collect_gateway_addresses(node.first_gateway_address);
    let (ipv4_dns_servers, ipv6_dns_servers) = collect_dns_addresses(node.first_dns_server_address);

    NetworkAdapterInfo {
        interface_index: node.if_index,
        ipv6_interface_index: node.ipv6_if_index,
        interface_luid: node.luid,
        adapter_guid: read_ansi_str(node.adapter_name),
        friendly_name: read_wide_str(node.friendly_name),
        description: read_wide_str(node.description),
        if_type: node.if_type,
        oper_up: node.oper_status == IF_OPER_STATUS_UP,
        ipv4_dhcp_enabled: (node.flags & IP_ADAPTER_DHCP_ENABLED) != 0,
        ipv4_addresses: unicast.ipv4,
        ipv4_gateways,
        ipv4_dns_servers,
        ipv6_addresses: unicast.ipv6,
        ipv6_link_local: unicast.ipv6_link_local,
        ipv6_gateways,
        ipv6_dns_servers,
        from_offline_store: false,
        ipv4_static_dns_configured: None,
        ipv6_static_dns_configured: None,
        ipv6_has_manual_address: unicast.ipv6_has_manual_address,
    }
}

fn read_ansi_str(ptr: *const i8) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: Windows API が返す NUL 終端 ANSI 文字列。
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn read_wide_str(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: Windows API が返す NUL 終端 UTF-16 文字列（安全上限 4096 文字）。
    unsafe {
        while len < 4096 && *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

fn extract_sockaddr_ip(sa: &SOCKET_ADDRESS) -> Option<std::net::IpAddr> {
    if sa.lp_sockaddr.is_null() || sa.i_sockaddr_length < 2 {
        return None;
    }
    // SAFETY: lp_sockaddr は i_sockaddr_length バイト以上の有効な SOCKADDR。
    let family = unsafe { (*sa.lp_sockaddr).sa_family };
    match family {
        AF_INET if sa.i_sockaddr_length >= std::mem::size_of::<SOCKADDR_IN>() as i32 => {
            // SAFETY: サイズ確認済みの SOCKADDR_IN。
            let sin = unsafe { &*(sa.lp_sockaddr.cast::<SOCKADDR_IN>()) };
            Some(std::net::IpAddr::V4(Ipv4Addr::from(sin.sin_addr)))
        }
        AF_INET6 if sa.i_sockaddr_length >= std::mem::size_of::<SOCKADDR_IN6>() as i32 => {
            // SAFETY: サイズ確認済みの SOCKADDR_IN6。
            let sin6 = unsafe { &*(sa.lp_sockaddr.cast::<SOCKADDR_IN6>()) };
            Some(std::net::IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// 仕様書 §2.1 必須要件: x64 Windows SDK (`iptypes.h`) との構造体サイズ・主要オフセット一致検証。
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn test_iphlpapi_x64_abi_layout() {
        assert!(std::mem::align_of::<IP_ADAPTER_ADDRESSES_LH>() <= std::mem::align_of::<u64>());
        assert_eq!(size_of::<SOCKADDR_IN>(), 16);
        assert_eq!(size_of::<SOCKADDR_IN6>(), 28);
        assert_eq!(size_of::<SOCKET_ADDRESS>(), 16);

        assert_eq!(size_of::<IP_ADAPTER_DNS_SERVER_ADDRESS_XP>(), 32);
        assert_eq!(offset_of!(IP_ADAPTER_DNS_SERVER_ADDRESS_XP, next), 8);
        assert_eq!(offset_of!(IP_ADAPTER_DNS_SERVER_ADDRESS_XP, address), 16);

        assert_eq!(size_of::<IP_ADAPTER_GATEWAY_ADDRESS_LH>(), 32);
        assert_eq!(offset_of!(IP_ADAPTER_GATEWAY_ADDRESS_LH, next), 8);
        assert_eq!(offset_of!(IP_ADAPTER_GATEWAY_ADDRESS_LH, address), 16);

        assert_eq!(offset_of!(IP_ADAPTER_UNICAST_ADDRESS_LH, next), 8);
        assert_eq!(offset_of!(IP_ADAPTER_UNICAST_ADDRESS_LH, address), 16);
        assert_eq!(offset_of!(IP_ADAPTER_UNICAST_ADDRESS_LH, prefix_origin), 32);
        assert_eq!(offset_of!(IP_ADAPTER_UNICAST_ADDRESS_LH, suffix_origin), 36);
        assert_eq!(
            offset_of!(IP_ADAPTER_UNICAST_ADDRESS_LH, on_link_prefix_length),
            56
        );

        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, if_index), 4);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, next), 8);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, adapter_name), 16);
        assert_eq!(
            offset_of!(IP_ADAPTER_ADDRESSES_LH, first_unicast_address),
            24
        );
        assert_eq!(
            offset_of!(IP_ADAPTER_ADDRESSES_LH, first_dns_server_address),
            48
        );
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, description), 64);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, friendly_name), 72);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, flags), 92);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, if_type), 100);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, oper_status), 104);
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, ipv6_if_index), 108);
        assert_eq!(
            offset_of!(IP_ADAPTER_ADDRESSES_LH, first_gateway_address),
            208
        );
        assert_eq!(offset_of!(IP_ADAPTER_ADDRESSES_LH, luid), 224);
    }

    #[test]
    fn test_list_adapters_runtime_smoke() {
        let adapters = list_adapters_runtime(true).expect("GetAdaptersAddresses should succeed");
        assert!(!adapters.is_empty());
    }
}
