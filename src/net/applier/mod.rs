//! ネットワーク設定適用エンジン（プロファイル適用・途中失敗時自動ロールバック・マルチホームスナップショット復元）。

mod apply;
mod restore;
mod verify;

pub use apply::apply_profile;
pub use restore::restore_snapshot;
pub use verify::verify_applied_profile;

use std::net::Ipv4Addr;

use crate::model::{ApplyReport, DnsMode, Ipv4Mode, Ipv6Mode, NetworkAdapterInfo, NetworkProfile};
use crate::net::{NetError, NetworkBackend, netsh};
use crate::validation::ipv4_mask_to_prefix;

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
#[repr(C)]
struct SYSTEMTIME {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(lp_system_time: *mut SYSTEMTIME);
}

#[derive(Debug, Clone, Copy)]
pub(super) struct RestoreScope {
    pub(super) v4_ip: bool,
    pub(super) v4_dns: bool,
    pub(super) v6_ip: bool,
    pub(super) v6_dns: bool,
}

impl RestoreScope {
    pub(super) const fn all() -> Self {
        Self {
            v4_ip: true,
            v4_dns: true,
            v6_ip: true,
            v6_dns: true,
        }
    }
}

/// 指定 GUID に対応する最新アダプタ情報を再解決する。
pub(super) fn resolve_adapter<'a>(
    adapters: &'a [NetworkAdapterInfo],
    guid: &str,
) -> Result<&'a NetworkAdapterInfo, NetError> {
    adapters
        .iter()
        .find(|a| a.adapter_guid.eq_ignore_ascii_case(guid))
        .ok_or_else(|| {
            NetError::new(format!(
                "対象アダプタ ({guid}) が見つかりません。アダプタが取り外されたか無効化されています。"
            ))
        })
}

pub(super) fn resolve_if6_index(adapter: &NetworkAdapterInfo) -> u32 {
    if adapter.ipv6_interface_index != 0 {
        adapter.ipv6_interface_index
    } else {
        adapter.interface_index
    }
}

pub(super) fn clear_existing_ipv6_state<B: NetworkBackend>(
    backend: &B,
    if6: u32,
    adapter: &NetworkAdapterInfo,
) {
    for (existing_ip, _) in &adapter.ipv6_addresses {
        let _ = backend.run_netsh(&netsh::args_v6_delete_address(if6, *existing_ip));
    }
    for existing_gw in &adapter.ipv6_gateways {
        let _ = backend.run_netsh(&netsh::args_v6_delete_default_route(
            if6,
            Some(*existing_gw),
        ));
    }
}

pub(super) fn failure_report(summary: String, detail: String) -> ApplyReport {
    ApplyReport {
        success: false,
        rolled_back: false,
        summary,
        details: vec![detail],
        snapshot_ini: None,
    }
}

pub(super) fn apply_ipv4_static_primary<B: NetworkBackend>(
    backend: &B,
    if4: u32,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    gateway: Option<Ipv4Addr>,
) -> Result<(), NetError> {
    if let Some(gw) = gateway {
        return backend
            .run_netsh(&netsh::args_v4_static(if4, ip, mask, Some(gw), false))
            .map(|_| ());
    }
    // gateway=none で失敗する既存状態に備え、フォールバック（gateway 省略）を試行する
    let primary = netsh::args_v4_static(if4, ip, mask, None, true);
    if let Err(first_err) = backend.run_netsh(&primary) {
        let fallback = netsh::args_v4_static(if4, ip, mask, None, false);
        backend.run_netsh(&fallback).map_err(|fb_err| {
            NetError::new(format!(
                "IPv4 静的設定（GWなし）に失敗しました: {first_err} / フォールバック: {fb_err}"
            ))
        })?;
    }
    Ok(())
}

/// 現在のローカル時刻を `YYYY-MM-DD HH:MM:SS` 形式で取得する（非 Windows 環境はフォールバック）。
pub fn format_current_local_timestamp() -> String {
    #[cfg(windows)]
    {
        let mut st = SYSTEMTIME {
            w_year: 0,
            w_month: 0,
            w_day_of_week: 0,
            w_day: 0,
            w_hour: 0,
            w_minute: 0,
            w_second: 0,
            w_milliseconds: 0,
        };
        // SAFETY: 有効なスタック上の SYSTEMTIME 構造体ポインタを渡す。
        unsafe {
            GetLocalTime(&raw mut st);
        }
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.w_year, st.w_month, st.w_day, st.w_hour, st.w_minute, st.w_second
        )
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("unix:{secs}")
    }
}

/// 現在のローカル時刻を簡易文字列で取得する。
pub(super) fn now_timestamp_string() -> String {
    format_current_local_timestamp()
}

/// 適用前確認ダイアログ（GUI・CLI 共通）向けに「現在 → 適用後」の差分プレビュー文字列を生成する。
pub fn format_apply_diff_preview(current: &NetworkAdapterInfo, profile: &NetworkProfile) -> String {
    let cur_v4_ip = format_current_v4_ip(current);
    let nxt_v4_ip = format_next_v4_ip(&profile.ipv4);
    let cur_v4_dns = format_current_dns(
        &current.ipv4_dns_servers,
        current.ipv4_static_dns_configured,
    );
    let nxt_v4_dns = format_next_dns(
        profile.ipv4.dns_mode,
        profile.ipv4.primary_dns,
        profile.ipv4.secondary_dns,
    );

    let cur_v6_ip = format_current_v6_ip(current);
    let nxt_v6_ip = format_next_v6_ip(&profile.ipv6);
    let cur_v6_dns = format_current_dns(
        &current.ipv6_dns_servers,
        current.ipv6_static_dns_configured,
    );
    let nxt_v6_dns = format_next_dns(
        profile.ipv6.dns_mode,
        profile.ipv6.primary_dns,
        profile.ipv6.secondary_dns,
    );

    let mut lines = vec![
        format!("IPv4 アドレス: {cur_v4_ip} → {nxt_v4_ip}"),
        format!("IPv4 DNS: {cur_v4_dns} → {nxt_v4_dns}"),
        format!("IPv6 アドレス: {cur_v6_ip} → {nxt_v6_ip}"),
        format!("IPv6 DNS: {cur_v6_dns} → {nxt_v6_dns}"),
    ];

    if profile.ipv6.ip_mode == Ipv6Mode::Static {
        lines.push(
            "注意: 固定 IPv6 適用時は既存の非リンクローカル IPv6 アドレス・静的ルートを削除し、ルーター探索 (RA) を無効化します。"
                .to_string(),
        );
    } else if profile.ipv6.ip_mode == Ipv6Mode::Auto
        && (!current.ipv6_addresses.is_empty() || !current.ipv6_gateways.is_empty())
    {
        lines.push(
            "注意: IPv6 自動取得への切替時は既存の静的 IPv6 アドレス・静的ルートを整理し、ルーター探索 (RA) を有効化します。"
                .to_string(),
        );
    }
    if !current.oper_up {
        lines.push(
            "注意: 対象アダプタは現在未接続のため、OS 構成ストアへオフライン反映します。"
                .to_string(),
        );
    }
    if profile.is_all_unchanged() {
        lines.push(
            "注意: すべての項目が「変更しない」のため、ネットワーク設定は変更されません。"
                .to_string(),
        );
    }

    lines.join("\n")
}

fn format_current_v4_ip(current: &NetworkAdapterInfo) -> String {
    let mode = if current.ipv4_dhcp_enabled {
        "DHCP"
    } else {
        "固定"
    };
    let addr_part = if let Some((ip, prefix)) = current.ipv4_addresses.first() {
        if current.ipv4_addresses.len() == 1 {
            format!("{ip}/{prefix}")
        } else {
            format!("{ip}/{prefix} (計{}件)", current.ipv4_addresses.len())
        }
    } else {
        "なし".to_string()
    };
    let gw_part = format_opt_gws(&current.ipv4_gateways);
    format!("{mode} {addr_part} (GW: {gw_part})")
}

fn format_next_v4_ip(v4: &crate::model::Ipv4Profile) -> String {
    match v4.ip_mode {
        Ipv4Mode::Unchanged => "変更なし".to_string(),
        Ipv4Mode::Dhcp => "DHCP (自動取得)".to_string(),
        Ipv4Mode::Static => {
            let addr = match (v4.address, v4.subnet_mask) {
                (Some(ip), Some(mask)) => match ipv4_mask_to_prefix(mask) {
                    Some(pref) => format!("{ip}/{pref}"),
                    None => format!("{ip}/{mask}"),
                },
                (Some(ip), None) => ip.to_string(),
                _ => "未設定".to_string(),
            };
            let gw = v4
                .gateway
                .map(|g| g.to_string())
                .unwrap_or_else(|| "なし".to_string());
            format!("固定 {addr} (GW: {gw})")
        }
    }
}

fn format_current_v6_ip(current: &NetworkAdapterInfo) -> String {
    let mode = if current.ipv6_has_manual_address {
        "手動含む"
    } else if !current.ipv6_addresses.is_empty() {
        "自動"
    } else {
        "なし"
    };
    let addr_part = if let Some((ip, prefix)) = current.ipv6_addresses.first() {
        if current.ipv6_addresses.len() == 1 {
            format!("{ip}/{prefix}")
        } else {
            format!("{ip}/{prefix} (計{}件)", current.ipv6_addresses.len())
        }
    } else {
        "なし".to_string()
    };
    let gw_part = format_opt_gws(&current.ipv6_gateways);
    format!("{mode} {addr_part} (GW: {gw_part})")
}

fn format_next_v6_ip(v6: &crate::model::Ipv6Profile) -> String {
    match v6.ip_mode {
        Ipv6Mode::Unchanged => "変更なし".to_string(),
        Ipv6Mode::Auto => "自動取得 (SLAAC/DHCPv6・RA有効化)".to_string(),
        Ipv6Mode::Static => {
            let addr = match (v6.address, v6.prefix_length) {
                (Some(ip), Some(pref)) => format!("{ip}/{pref}"),
                (Some(ip), None) => ip.to_string(),
                _ => "未設定".to_string(),
            };
            let gw = v6
                .gateway
                .map(|g| g.to_string())
                .unwrap_or_else(|| "なし".to_string());
            format!("固定 {addr} (GW: {gw})")
        }
    }
}

fn format_current_dns<T: std::fmt::Display>(
    servers: &[T],
    static_configured: Option<bool>,
) -> String {
    let origin = match static_configured {
        Some(true) => "手動",
        Some(false) => "自動",
        None => "不明",
    };
    if servers.is_empty() {
        format!("{origin} (なし)")
    } else {
        let joined = servers
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        format!("{origin} ({joined})")
    }
}

fn format_next_dns<T: std::fmt::Display>(
    mode: DnsMode,
    primary: Option<T>,
    secondary: Option<T>,
) -> String {
    match mode {
        DnsMode::Unchanged => "変更なし".to_string(),
        DnsMode::Auto => "自動取得".to_string(),
        DnsMode::Manual => match (primary, secondary) {
            (Some(d1), Some(d2)) => format!("手動 ({d1}, {d2})"),
            (Some(d1), None) => format!("手動 ({d1})"),
            _ => "手動 (未設定)".to_string(),
        },
    }
}

fn format_opt_gws<T: std::fmt::Display>(gws: &[T]) -> String {
    if gws.is_empty() {
        "なし".to_string()
    } else {
        gws.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
pub(super) mod test_support {
    use super::*;
    use std::cell::RefCell;
    use std::net::Ipv4Addr;

    pub(in crate::net::applier) struct MockBackend {
        pub(in crate::net::applier) adapters: Vec<NetworkAdapterInfo>,
        pub(in crate::net::applier) fail_on_contains: Option<String>,
        pub(in crate::net::applier) commands: RefCell<Vec<Vec<String>>>,
    }

    impl NetworkBackend for MockBackend {
        fn list_adapters(&self, _include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
            Ok(self.adapters.clone())
        }

        fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
            self.commands.borrow_mut().push(args.to_vec());
            let joined = args.join(" ");
            if let Some(needle) = &self.fail_on_contains
                && joined.contains(needle)
            {
                return Err(NetError::new(format!("mock failure on {needle}")));
            }
            Ok(String::new())
        }
    }

    pub(in crate::net::applier) fn mock_adapter() -> NetworkAdapterInfo {
        NetworkAdapterInfo {
            interface_index: 12,
            ipv6_interface_index: 12,
            interface_luid: 100,
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "イーサネット".to_string(),
            description: "Mock NIC".to_string(),
            if_type: 6,
            oper_up: true,
            ipv4_dhcp_enabled: true,
            ipv4_addresses: vec![(Ipv4Addr::new(192, 168, 1, 20), 24)],
            ipv4_gateways: vec![Ipv4Addr::new(192, 168, 1, 1)],
            ipv4_dns_servers: vec![],
            ipv6_addresses: vec![("fd00::20".parse().unwrap(), 64)],
            ipv6_link_local: vec!["fe80::1".parse().unwrap()],
            ipv6_gateways: vec!["fe80::1".parse().unwrap()],
            ipv6_dns_servers: vec![],
            from_offline_store: false,
            ipv4_static_dns_configured: None,
            ipv6_static_dns_configured: None,
            ipv6_has_manual_address: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_now_timestamp_string_local_format() {
        let ts = now_timestamp_string();
        assert_eq!(ts.len(), 19);
        let bytes = ts.as_bytes();
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert_eq!(bytes[10], b' ');
        assert_eq!(bytes[13], b':');
        assert_eq!(bytes[16], b':');
        for (idx, b) in bytes.iter().enumerate() {
            if !matches!(idx, 4 | 7 | 10 | 13 | 16) {
                assert!(b.is_ascii_digit(), "unexpected char at {idx}: {ts}");
            }
        }
    }

    #[test]
    fn test_format_apply_diff_preview_covers_modes_and_warnings() {
        use crate::model::{Ipv4Profile, Ipv6Profile};
        let mut current = test_support::mock_adapter();
        current.ipv4_static_dns_configured = Some(false);
        current.ipv6_static_dns_configured = Some(false);

        let prof_static = NetworkProfile {
            id: "static_all".into(),
            name: "固定切替".into(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(10, 0, 0, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
                dns_mode: DnsMode::Manual,
                primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some("fd00::99".parse().unwrap()),
                prefix_length: Some(64),
                gateway: Some("fe80::1".parse().unwrap()),
                dns_mode: DnsMode::Manual,
                primary_dns: Some("2606:4700:4700::1111".parse().unwrap()),
                secondary_dns: None,
            },
            ..Default::default()
        };
        let preview = format_apply_diff_preview(&current, &prof_static);
        assert!(preview.contains("DHCP 192.168.1.20/24"));
        assert!(preview.contains("固定 10.0.0.50/24 (GW: 10.0.0.1)"));
        assert!(preview.contains("手動 (1.1.1.1, 8.8.8.8)"));
        assert!(preview.contains("ルーター探索 (RA) を無効化します"));

        let mut offline_cur = current.clone();
        offline_cur.oper_up = false;
        let prof_auto = NetworkProfile {
            id: "auto".into(),
            name: "自動".into(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Dhcp,
                dns_mode: DnsMode::Auto,
                ..Default::default()
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Auto,
                dns_mode: DnsMode::Auto,
                ..Default::default()
            },
            ..Default::default()
        };
        let preview_auto = format_apply_diff_preview(&offline_cur, &prof_auto);
        assert!(preview_auto.contains("DHCP (自動取得)"));
        assert!(preview_auto.contains("ルーター探索 (RA) を有効化します"));
        assert!(preview_auto.contains("オフライン反映します"));

        let preview_unchanged = format_apply_diff_preview(&current, &NetworkProfile::default());
        assert!(preview_unchanged.contains("ネットワーク設定は変更されません"));
    }
}
