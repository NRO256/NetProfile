//! ネットワーク設定適用エンジン（プロファイル適用・途中失敗時自動ロールバック・マルチホームスナップショット復元）。

mod apply;
mod restore;
mod verify;

pub use apply::apply_profile;
pub use restore::restore_snapshot;
pub use verify::verify_applied_profile;

use std::net::Ipv4Addr;

use crate::model::{ApplyReport, NetworkAdapterInfo};
use crate::net::{NetError, NetworkBackend, netsh};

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
}
