//! プロファイル適用後の実測状態検証ロジック。

use crate::model::{DnsMode, Ipv4Mode, Ipv6Mode, NetworkAdapterInfo, NetworkProfile};
use crate::validation::{ipv4_mask_to_prefix, prefix_to_ipv4_mask};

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
            if let Some(ip) = profile.ipv4.address {
                if let Some((_, actual_prefix)) =
                    after.ipv4_addresses.iter().find(|(a, _)| *a == ip)
                {
                    if let Some(expected_mask) = profile.ipv4.subnet_mask
                        && let Some(expected_prefix) = ipv4_mask_to_prefix(expected_mask)
                        && *actual_prefix != expected_prefix
                    {
                        let actual_desc = prefix_to_ipv4_mask(*actual_prefix)
                            .map(|m| m.to_string())
                            .unwrap_or_else(|| format!("/{actual_prefix}"));
                        warnings.push(format!(
                            "IPv4 サブネットマスク ({expected_mask}) が反映されていません (現在: {actual_desc})。"
                        ));
                    }
                } else {
                    warnings.push(format!("IPv4 アドレス ({ip}) が反映されていません。"));
                }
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
    if profile.ipv4.dns_mode == DnsMode::Manual {
        if let Some(d1) = profile.ipv4.primary_dns
            && !after.ipv4_dns_servers.contains(&d1)
        {
            warnings.push(format!("IPv4 優先 DNS ({d1}) が反映されていません。"));
        }
        if let Some(d2) = profile.ipv4.secondary_dns
            && !after.ipv4_dns_servers.contains(&d2)
        {
            warnings.push(format!("IPv4 代替 DNS ({d2}) が反映されていません。"));
        }
    }

    if profile.ipv6.ip_mode == Ipv6Mode::Static && after.oper_up {
        if let Some(ip) = profile.ipv6.address {
            if let Some((_, actual_prefix)) = after.ipv6_addresses.iter().find(|(a, _)| *a == ip) {
                if let Some(expected_prefix) = profile.ipv6.prefix_length
                    && *actual_prefix != expected_prefix
                {
                    warnings.push(format!(
                        "IPv6 プレフィックス長 (/{expected_prefix}) が反映されていません (現在: /{actual_prefix})。"
                    ));
                }
            } else {
                warnings.push(format!("IPv6 アドレス ({ip}) が反映されていません。"));
            }
        }
        if let Some(gw) = profile.ipv6.gateway
            && !after.ipv6_gateways.contains(&gw)
        {
            warnings.push(format!(
                "IPv6 デフォルトゲートウェイ ({gw}) が反映されていません。"
            ));
        }
    }
    if profile.ipv6.dns_mode == DnsMode::Manual {
        if let Some(d1) = profile.ipv6.primary_dns
            && !after.ipv6_dns_servers.contains(&d1)
        {
            warnings.push(format!("IPv6 優先 DNS ({d1}) が反映されていません。"));
        }
        if let Some(d2) = profile.ipv6.secondary_dns
            && !after.ipv6_dns_servers.contains(&d2)
        {
            warnings.push(format!("IPv6 代替 DNS ({d2}) が反映されていません。"));
        }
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

    #[test]
    fn test_verify_applied_profile_detects_mask_and_secondary_dns_mismatch() {
        let mut adapter = mock_adapter();
        adapter.ipv4_dhcp_enabled = false;
        adapter.ipv4_addresses = vec![(Ipv4Addr::new(10, 1, 1, 50), 16)];
        adapter.ipv4_gateways = vec![Ipv4Addr::new(10, 1, 1, 1)];
        adapter.ipv4_dns_servers = vec![Ipv4Addr::new(1, 1, 1, 1)];
        adapter.ipv6_dns_servers = vec!["2001:4860:4860::8888".parse().unwrap()];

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
                secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Unchanged,
                dns_mode: DnsMode::Manual,
                primary_dns: Some("2001:4860:4860::8888".parse().unwrap()),
                secondary_dns: Some("2606:4700:4700::1111".parse().unwrap()),
                ..Default::default()
            },
        };

        let warnings = verify_applied_profile(&adapter, &profile);
        assert_eq!(warnings.len(), 3);
        assert!(warnings.iter().any(|w| w.contains("サブネットマスク")));
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("IPv4 代替 DNS (8.8.8.8)"))
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("IPv6 代替 DNS (2606:4700:4700::1111)"))
        );

        adapter.ipv4_addresses = vec![(Ipv4Addr::new(10, 1, 1, 50), 24)];
        adapter.ipv4_dns_servers.push(Ipv4Addr::new(8, 8, 8, 8));
        adapter
            .ipv6_dns_servers
            .push("2606:4700:4700::1111".parse().unwrap());
        assert!(verify_applied_profile(&adapter, &profile).is_empty());
    }

    #[test]
    fn test_verify_applied_profile_detects_ipv6_prefix_and_gateway_mismatch() {
        let mut adapter = mock_adapter();
        adapter.ipv6_addresses = vec![("fd00::50".parse().unwrap(), 128)];
        adapter.ipv6_gateways = vec!["fe80::2".parse().unwrap()];

        let profile = NetworkProfile {
            id: "v6_static".into(),
            name: "IPv6固定".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile::default(),
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some("fd00::50".parse().unwrap()),
                prefix_length: Some(64),
                gateway: Some("fe80::1".parse().unwrap()),
                dns_mode: DnsMode::Unchanged,
                ..Default::default()
            },
        };

        let warnings = verify_applied_profile(&adapter, &profile);
        assert_eq!(warnings.len(), 2);
        assert!(warnings.iter().any(|w| w.contains("IPv6 プレフィックス長")));
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("IPv6 デフォルトゲートウェイ (fe80::1)"))
        );

        adapter.ipv6_addresses = vec![("fd00::50".parse().unwrap(), 64)];
        adapter.ipv6_gateways = vec!["fe80::1".parse().unwrap()];
        assert!(verify_applied_profile(&adapter, &profile).is_empty());
    }
}
