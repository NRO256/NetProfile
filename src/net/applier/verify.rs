//! プロファイル適用後の実測状態検証ロジック。

use crate::model::{DnsMode, Ipv4Mode, Ipv6Mode, NetworkAdapterInfo, NetworkProfile};

/// 適用後のアダプタ実測状態がプロファイル要求と整合しているか検証し、不一致項目を返す。
pub fn verify_applied_profile(after: &NetworkAdapterInfo, profile: &NetworkProfile) -> Vec<String> {
    let mut warnings = Vec::new();
    match profile.ipv4.ip_mode {
        Ipv4Mode::Unchanged => {}
        Ipv4Mode::Dhcp => {
            if !after.ipv4_dhcp_enabled {
                warnings.push("IPv4 DHCP が有効になっていません。".to_string());
            }
        }
        Ipv4Mode::Static => {
            if after.ipv4_dhcp_enabled {
                warnings.push("IPv4 DHCP が無効化されていません。".to_string());
            }
            if let Some(ip) = profile.ipv4.address
                && !after.ipv4_addresses.iter().any(|(a, _)| *a == ip)
            {
                warnings.push(format!("IPv4 アドレス ({ip}) が反映されていません。"));
            }
            if let Some(gw) = profile.ipv4.gateway
                && !after.ipv4_gateways.contains(&gw)
            {
                warnings.push(format!(
                    "IPv4 デフォルトゲートウェイ ({gw}) が反映されていません。"
                ));
            }
        }
    }
    if profile.ipv4.dns_mode == DnsMode::Manual
        && let Some(d1) = profile.ipv4.primary_dns
        && !after.ipv4_dns_servers.contains(&d1)
    {
        warnings.push(format!("IPv4 優先 DNS ({d1}) が反映されていません。"));
    }

    if profile.ipv6.ip_mode == Ipv6Mode::Static
        && after.oper_up
        && let Some(ip) = profile.ipv6.address
        && !after.ipv6_addresses.iter().any(|(a, _)| *a == ip)
    {
        warnings.push(format!("IPv6 アドレス ({ip}) が反映されていません。"));
    }
    if profile.ipv6.dns_mode == DnsMode::Manual
        && let Some(d1) = profile.ipv6.primary_dns
        && !after.ipv6_dns_servers.contains(&d1)
    {
        warnings.push(format!("IPv6 優先 DNS ({d1}) が反映されていません。"));
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ipv4Profile, Ipv6Profile};
    use crate::net::applier::test_support::mock_adapter;
    use std::net::Ipv4Addr;

    #[test]
    fn test_verify_applied_profile_detects_mismatches_and_matches() {
        let mut adapter = mock_adapter();
        adapter.ipv4_dhcp_enabled = false;
        adapter.ipv4_addresses = vec![(Ipv4Addr::new(10, 1, 1, 50), 24)];
        adapter.ipv4_gateways = vec![Ipv4Addr::new(10, 1, 1, 1)];
        adapter.ipv4_dns_servers = vec![Ipv4Addr::new(1, 1, 1, 1)];

        let profile = NetworkProfile {
            id: "office".into(),
            name: "職場".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(10, 1, 1, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: Some(Ipv4Addr::new(10, 1, 1, 1)),
                dns_mode: DnsMode::Manual,
                primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                secondary_dns: None,
            },
            ipv6: Ipv6Profile::default(),
        };
        assert!(verify_applied_profile(&adapter, &profile).is_empty());

        adapter.ipv4_addresses = vec![(Ipv4Addr::new(192, 168, 1, 20), 24)];
        let warnings = verify_applied_profile(&adapter, &profile);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("10.1.1.50"));
    }
}
