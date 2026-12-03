//! リンクダウン（`IfOperStatusDown`）時の構成ストア読み取り専用フォールバック。
//! `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip(6)\Parameters\Interfaces\{GUID}` を
//! `KEY_READ`（読み取り専用）で参照し、未接続アダプタの静的 IP/マスク/GW/DNS を補完する。

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::model::NetworkAdapterInfo;
use crate::validation::{ipv4_mask_to_prefix, validate_adapter_guid};

const HKEY_LOCAL_MACHINE: isize = -2147483646; // 0x80000002
const KEY_READ: u32 = 0x0002_0019;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;
const REG_MULTI_SZ: u32 = 7;

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        hkey: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegQueryValueExW(
        hkey: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    fn RegCloseKey(hkey: isize) -> i32;
}

struct RegKeyGuard(isize);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.0 != 0 {
            // SAFETY: RegOpenKeyExW で取得した有効な HKEY を閉じる。
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

/// 未接続アダプタの静的構成を OS の TCP/IP 構成ストアから読み取り専用で補完する。
pub fn enrich_disconnected_adapter(adapter: &mut NetworkAdapterInfo) {
    if validate_adapter_guid(&adapter.adapter_guid).is_err() {
        return;
    }

    let v4_subkey = format!(
        r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{}",
        adapter.adapter_guid
    );
    if let Some(key) = open_hklm_read(&v4_subkey) {
        let enable_dhcp = read_dword(key.0, "EnableDHCP");
        let ips = read_multi_sz(key.0, "IPAddress");
        let masks = read_multi_sz(key.0, "SubnetMask");
        let gateways = read_multi_sz(key.0, "DefaultGateway");
        let ns = read_sz(key.0, "NameServer");
        if apply_v4_registry_values(adapter, enable_dhcp, &ips, &masks, &gateways, ns.as_deref()) {
            adapter.from_offline_store = true;
        }
    }

    let v6_subkey = format!(
        r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\Interfaces\{}",
        adapter.adapter_guid
    );
    if let Some(key) = open_hklm_read(&v6_subkey) {
        let ns = read_sz(key.0, "NameServer");
        if apply_v6_registry_values(adapter, ns.as_deref()) {
            adapter.from_offline_store = true;
        }
    }
}

fn apply_v4_registry_values(
    adapter: &mut NetworkAdapterInfo,
    enable_dhcp: Option<u32>,
    ips: &[String],
    masks: &[String],
    gateways: &[String],
    name_server: Option<&str>,
) -> bool {
    let mut enriched = false;
    if let Some(v) = enable_dhcp {
        adapter.ipv4_dhcp_enabled = v != 0;
        enriched = true;
    }
    // 切断時に Windows が APIPA (169.254.x.x) のみ残す場合もレジストリの静的 IP を優先補完する
    let should_fill_static_v4 = !adapter.ipv4_dhcp_enabled
        && (adapter.ipv4_addresses.is_empty()
            || adapter
                .ipv4_addresses
                .iter()
                .all(|(ip, _)| ip.is_link_local()));
    if should_fill_static_v4 {
        let mut parsed = Vec::new();
        for (ip_s, mask_s) in ips.iter().zip(masks.iter()) {
            if let (Ok(ip), Ok(mask)) = (ip_s.parse::<Ipv4Addr>(), mask_s.parse::<Ipv4Addr>())
                && let Some(prefix) = ipv4_mask_to_prefix(mask)
                && (1..=30).contains(&prefix)
                && !ip.is_unspecified()
            {
                parsed.push((ip, prefix));
            }
        }
        if !parsed.is_empty() {
            adapter.ipv4_addresses = parsed;
            enriched = true;
        }
    }
    if adapter.ipv4_gateways.is_empty() {
        for gw_s in gateways {
            if let Ok(gw) = gw_s.parse::<Ipv4Addr>()
                && !gw.is_unspecified()
            {
                adapter.ipv4_gateways.push(gw);
                enriched = true;
            }
        }
    }
    if adapter.ipv4_dns_servers.is_empty()
        && let Some(ns) = name_server
    {
        for tok in ns.split([',', ' ']) {
            if let Ok(dns) = tok.trim().parse::<Ipv4Addr>()
                && !dns.is_unspecified()
            {
                adapter.ipv4_dns_servers.push(dns);
                enriched = true;
            }
        }
    }
    enriched
}

/// Windows の IPv6 静的アドレス／ゲートウェイ構成は NetIO 永続ストア側に保持され、
/// `Tcpip6\Parameters\Interfaces\{GUID}` レジストリキーには格納されないため `NameServer` のみを補完する。
fn apply_v6_registry_values(adapter: &mut NetworkAdapterInfo, name_server: Option<&str>) -> bool {
    let mut enriched = false;
    if adapter.ipv6_dns_servers.is_empty()
        && let Some(ns) = name_server
    {
        for tok in ns.split([',', ' ']) {
            if let Ok(dns) = tok.trim().parse::<Ipv6Addr>()
                && !dns.is_unspecified()
            {
                adapter.ipv6_dns_servers.push(dns);
                enriched = true;
            }
        }
    }
    enriched
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_hklm_read(subkey: &str) -> Option<RegKeyGuard> {
    #[cfg(not(windows))]
    {
        let _ = subkey;
        None
    }
    #[cfg(windows)]
    {
        let w = to_wide(subkey);
        let mut hkey: isize = 0;
        // SAFETY: KEY_READ のみで開き、成功時は RegKeyGuard で確実に閉じる。
        let rc =
            unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, w.as_ptr(), 0, KEY_READ, &raw mut hkey) };
        if rc == 0 && hkey != 0 {
            Some(RegKeyGuard(hkey))
        } else {
            None
        }
    }
}

fn read_dword(hkey: isize, name: &str) -> Option<u32> {
    #[cfg(not(windows))]
    {
        let _ = (hkey, name);
        None
    }
    #[cfg(windows)]
    {
        let w = to_wide(name);
        let mut ty: u32 = 0;
        let mut val: u32 = 0;
        let mut size: u32 = 4;
        // SAFETY: 4 バイトの val バッファへ REG_DWORD を読み取る。
        let rc = unsafe {
            RegQueryValueExW(
                hkey,
                w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut ty,
                (&raw mut val).cast::<u8>(),
                &raw mut size,
            )
        };
        if rc == 0 && ty == REG_DWORD && size == 4 {
            Some(val)
        } else {
            None
        }
    }
}

fn read_sz(hkey: isize, name: &str) -> Option<String> {
    #[cfg(not(windows))]
    {
        let _ = (hkey, name);
        None
    }
    #[cfg(windows)]
    {
        let w = to_wide(name);
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        // SAFETY: サイズ問い合わせ。
        let rc = unsafe {
            RegQueryValueExW(
                hkey,
                w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut ty,
                std::ptr::null_mut(),
                &raw mut size,
            )
        };
        if rc != 0 || ty != REG_SZ || size == 0 || size > 65536 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        // SAFETY: 確保済みバッファへ文字列を読み取る。
        let rc2 = unsafe {
            RegQueryValueExW(
                hkey,
                w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut ty,
                buf.as_mut_ptr(),
                &raw mut size,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let u16s: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&ch| ch != 0)
            .collect();
        Some(String::from_utf16_lossy(&u16s))
    }
}

fn read_multi_sz(hkey: isize, name: &str) -> Vec<String> {
    #[cfg(not(windows))]
    {
        let _ = (hkey, name);
        Vec::new()
    }
    #[cfg(windows)]
    {
        let w = to_wide(name);
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        // SAFETY: サイズ問い合わせ。
        let rc = unsafe {
            RegQueryValueExW(
                hkey,
                w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut ty,
                std::ptr::null_mut(),
                &raw mut size,
            )
        };
        if rc != 0 || (ty != REG_MULTI_SZ && ty != REG_SZ) || size == 0 || size > 65536 {
            return Vec::new();
        }
        let mut buf = vec![0u8; size as usize];
        // SAFETY: 確保済みバッファへ複数文字列を読み取る。
        let rc2 = unsafe {
            RegQueryValueExW(
                hkey,
                w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut ty,
                buf.as_mut_ptr(),
                &raw mut size,
            )
        };
        if rc2 != 0 {
            return Vec::new();
        }
        let u16s: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        u16s.split(|&ch| ch == 0)
            .filter(|slice| !slice.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_adapter() -> NetworkAdapterInfo {
        NetworkAdapterInfo {
            interface_index: 10,
            ipv6_interface_index: 10,
            interface_luid: 1,
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "NIC".to_string(),
            description: "Mock".to_string(),
            if_type: 6,
            oper_up: false,
            ipv4_dhcp_enabled: true,
            ipv4_addresses: Vec::new(),
            ipv4_gateways: Vec::new(),
            ipv4_dns_servers: Vec::new(),
            ipv6_addresses: Vec::new(),
            ipv6_link_local: Vec::new(),
            ipv6_gateways: Vec::new(),
            ipv6_dns_servers: Vec::new(),
            from_offline_store: false,
        }
    }

    #[test]
    fn test_apply_v4_registry_values_replaces_apipa_and_filters_invalid() {
        let mut adapter = blank_adapter();
        adapter.ipv4_addresses = vec![(Ipv4Addr::new(169, 254, 10, 20), 16)];
        let changed = apply_v4_registry_values(
            &mut adapter,
            Some(0),
            &["0.0.0.0".into(), "192.168.10.50".into(), "10.0.0.2".into()],
            &[
                "255.255.255.0".into(),
                "255.255.255.0".into(),
                "255.255.255.255".into(),
            ],
            &["0.0.0.0".into(), "192.168.10.1".into()],
            Some("1.1.1.1, 8.8.8.8"),
        );
        assert!(changed);
        assert!(!adapter.ipv4_dhcp_enabled);
        assert_eq!(
            adapter.ipv4_addresses,
            vec![(Ipv4Addr::new(192, 168, 10, 50), 24)]
        );
        assert_eq!(adapter.ipv4_gateways, vec![Ipv4Addr::new(192, 168, 10, 1)]);
        assert_eq!(
            adapter.ipv4_dns_servers,
            vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)]
        );
    }

    #[test]
    fn test_apply_v6_registry_values_parses_dns_list() {
        let mut adapter = blank_adapter();
        let changed = apply_v6_registry_values(
            &mut adapter,
            Some("::, 2001:4860:4860::8888 2606:4700:4700::1111"),
        );
        assert!(changed);
        assert_eq!(
            adapter.ipv6_dns_servers,
            vec![
                "2001:4860:4860::8888".parse::<Ipv6Addr>().unwrap(),
                "2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap(),
            ]
        );
    }
}
