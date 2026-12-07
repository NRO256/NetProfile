//! Windows ネットワーク情報取得・設定適用・特権 IPC 層。

pub mod applier;
pub mod ipc;
pub mod iphlpapi;
pub mod netsh;
pub mod reg_fallback;

use crate::model::{NetworkAdapterInfo, SnapshotRecord};

/// ネットワーク層で発生するエラー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetError {
    pub message: String,
}

impl NetError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for NetError {}

/// ネットワーク取得および `netsh` コマンド実行の抽象化トレイト（テスト用モック差し替え可能）。
pub trait NetworkBackend {
    fn list_adapters(&self, include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError>;
    fn run_netsh(&self, args: &[String]) -> Result<String, NetError>;
}

/// 実環境向け Windows バックエンド。
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsNetworkBackend;

impl NetworkBackend for WindowsNetworkBackend {
    fn list_adapters(&self, include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
        let mut adapters = iphlpapi::list_adapters_runtime(include_all)?;
        for adapter in &mut adapters {
            if !adapter.oper_up {
                reg_fallback::enrich_disconnected_adapter(adapter);
            }
            reg_fallback::enrich_dns_origin_flags(adapter);
        }
        Ok(adapters)
    }

    fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
        netsh::run_netsh_command(args)
    }
}

/// 現在のアダプタ情報からマルチホーム対応スナップショットを構築する。
pub fn snapshot_from_adapter(adapter: &NetworkAdapterInfo, captured_at: String) -> SnapshotRecord {
    let v4_addresses = adapter
        .ipv4_addresses
        .iter()
        .filter_map(|(ip, prefix)| {
            crate::validation::prefix_to_ipv4_mask(*prefix).map(|mask| (*ip, mask))
        })
        .collect();
    let v4_dns_auto = match adapter.ipv4_static_dns_configured {
        Some(is_static) => !is_static,
        None => adapter.ipv4_dhcp_enabled && adapter.ipv4_dns_servers.is_empty(),
    };
    let v6_dns_auto = match adapter.ipv6_static_dns_configured {
        Some(is_static) => !is_static,
        None => adapter.ipv6_dns_servers.is_empty(),
    };
    SnapshotRecord {
        adapter_guid: adapter.adapter_guid.clone(),
        adapter_name: adapter.friendly_name.clone(),
        captured_at,
        v4_dhcp: adapter.ipv4_dhcp_enabled,
        v4_addresses,
        v4_gateways: adapter.ipv4_gateways.clone(),
        v4_dns_auto,
        v4_dns: adapter.ipv4_dns_servers.clone(),
        v6_router_discovery: None,
        v6_addresses: adapter.ipv6_addresses.clone(),
        v6_gateways: adapter.ipv6_gateways.clone(),
        v6_dns_auto,
        v6_dns: adapter.ipv6_dns_servers.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn test_snapshot_from_adapter_uses_dns_origin_flags() {
        let mut adapter = NetworkAdapterInfo {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "イーサネット".to_string(),
            oper_up: true,
            ipv4_dhcp_enabled: true,
            ipv4_dns_servers: vec![Ipv4Addr::new(192, 168, 1, 1)],
            ipv4_static_dns_configured: Some(false),
            ipv6_dns_servers: vec!["fe80::1".parse::<Ipv6Addr>().unwrap()],
            ipv6_static_dns_configured: Some(false),
            ..Default::default()
        };

        let snap_auto = snapshot_from_adapter(&adapter, "2026-12-07 09:30:00".to_string());
        assert!(snap_auto.v4_dns_auto);
        assert!(snap_auto.v6_dns_auto);

        adapter.ipv4_static_dns_configured = Some(true);
        adapter.ipv6_static_dns_configured = Some(true);
        let snap_static = snapshot_from_adapter(&adapter, "2026-12-07 09:30:00".to_string());
        assert!(!snap_static.v4_dns_auto);
        assert!(!snap_static.v6_dns_auto);
    }
}
