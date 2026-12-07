//! ネットワークアダプタ情報およびマルチホーム対応スナップショット定義。

use std::net::{Ipv4Addr, Ipv6Addr};

/// Windows ネットワークアダプタの現在状態情報。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkAdapterInfo {
    pub interface_index: u32,
    pub ipv6_interface_index: u32,
    pub interface_luid: u64,
    pub adapter_guid: String,
    pub friendly_name: String,
    pub description: String,
    pub if_type: u32,
    pub oper_up: bool,
    pub ipv4_dhcp_enabled: bool,
    pub ipv4_addresses: Vec<(Ipv4Addr, u8)>,
    pub ipv4_gateways: Vec<Ipv4Addr>,
    pub ipv4_dns_servers: Vec<Ipv4Addr>,
    pub ipv6_addresses: Vec<(Ipv6Addr, u8)>,
    pub ipv6_link_local: Vec<Ipv6Addr>,
    pub ipv6_gateways: Vec<Ipv6Addr>,
    pub ipv6_dns_servers: Vec<Ipv6Addr>,
    /// 未接続時レジストリフォールバック等で取得したかどうか。
    pub from_offline_store: bool,
    /// レジストリ `Tcpip\...\NameServer` による静的 DNS 設定有無（`None`=未確認）。
    pub ipv4_static_dns_configured: Option<bool>,
    /// レジストリ `Tcpip6\...\NameServer` による静的 DNS 設定有無（`None`=未確認）。
    pub ipv6_static_dns_configured: Option<bool>,
    /// 非リンクローカル IPv6 アドレスに手動割当（`IpPrefixOriginManual` / `IpSuffixOriginManual`）が存在するか。
    pub ipv6_has_manual_address: bool,
}

impl NetworkAdapterInfo {
    /// ドロップダウン表示用の見やすいラベルを返す。
    pub fn display_label(&self) -> String {
        let status = if self.oper_up {
            "接続中"
        } else {
            "未接続"
        };
        if self.description.is_empty() {
            format!("{} [{}]", self.friendly_name, status)
        } else {
            format!("{} [{}] - {}", self.friendly_name, status, self.description)
        }
    }

    /// 読み取り専用 EDIT コントロール表示用の詳細テキストを生成する。
    pub fn format_detail_text(&self) -> String {
        let mut lines = Vec::new();
        let status = if self.oper_up {
            "接続中 (Up)"
        } else {
            "未接続 (Down)"
        };
        lines.push(format!(
            "アダプタ名: {} ({})",
            self.friendly_name, self.description
        ));
        lines.push(format!("状態: {} / GUID: {}", status, self.adapter_guid));
        if self.from_offline_store {
            lines.push("※未接続のため OS 構成ストアから静的設定を読み取りました。".to_string());
        }

        let v4_mode = if self.ipv4_dhcp_enabled {
            "DHCP (自動取得)"
        } else {
            "固定 IP"
        };
        let v4_ips = if self.ipv4_addresses.is_empty() {
            "なし".to_string()
        } else {
            self.ipv4_addresses
                .iter()
                .map(|(ip, prefix)| {
                    if let Some(mask) = crate::validation::prefix_to_ipv4_mask(*prefix) {
                        format!("{ip} / {mask} (/{prefix})")
                    } else {
                        format!("{ip}/{prefix}")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let v4_gws = format_addr_list(&self.ipv4_gateways);
        let v4_dns = format_addr_list(&self.ipv4_dns_servers);
        lines.push(format!("IPv4 ({v4_mode}): {v4_ips}"));
        lines.push(format!("IPv4 ゲートウェイ: {v4_gws} / DNS: {v4_dns}"));

        let v6_ips = if self.ipv6_addresses.is_empty() {
            "なし".to_string()
        } else {
            self.ipv6_addresses
                .iter()
                .map(|(ip, prefix)| format!("{ip}/{prefix}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let v6_gws = format_addr_list(&self.ipv6_gateways);
        let v6_dns = format_addr_list(&self.ipv6_dns_servers);
        lines.push(format!("IPv6: {v6_ips}"));
        if !self.ipv6_link_local.is_empty() {
            lines.push(format!(
                "IPv6 リンクローカル: {}",
                format_addr_list(&self.ipv6_link_local)
            ));
        }
        lines.push(format!("IPv6 ゲートウェイ: {v6_gws} / DNS: {v6_dns}"));

        lines.join("\r\n")
    }
}

fn format_addr_list<T: std::fmt::Display>(list: &[T]) -> String {
    if list.is_empty() {
        "なし".to_string()
    } else {
        list.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// マルチホーム構成（複数 IP・複数 GW・複数 DNS）を欠落なく保持する復元専用スナップショット。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SnapshotRecord {
    pub adapter_guid: String,
    pub adapter_name: String,
    pub captured_at: String,
    pub v4_dhcp: bool,
    pub v4_addresses: Vec<(Ipv4Addr, Ipv4Addr)>,
    pub v4_gateways: Vec<Ipv4Addr>,
    pub v4_dns_auto: bool,
    pub v4_dns: Vec<Ipv4Addr>,
    pub v6_router_discovery: Option<bool>,
    pub v6_addresses: Vec<(Ipv6Addr, u8)>,
    pub v6_gateways: Vec<Ipv6Addr>,
    pub v6_dns_auto: bool,
    pub v6_dns: Vec<Ipv6Addr>,
}

impl SnapshotRecord {
    /// 復元確認ダイアログ向けの簡潔な要約文字列を返す。
    pub fn format_summary(&self) -> String {
        let v4_ip_part = if self.v4_dhcp {
            "DHCP".to_string()
        } else if self.v4_addresses.is_empty() {
            "固定(アドレスなし)".to_string()
        } else {
            let (first_ip, first_mask) = self.v4_addresses[0];
            let first_str = if let Some(prefix) = crate::validation::ipv4_mask_to_prefix(first_mask)
            {
                format!("{first_ip}/{prefix}")
            } else {
                first_ip.to_string()
            };
            if self.v4_addresses.len() == 1 {
                first_str
            } else {
                format!("{first_str} (計{}件)", self.v4_addresses.len())
            }
        };
        let v4_dns_part = if self.v4_dns_auto {
            "DNS:自動".to_string()
        } else if !self.v4_dns.is_empty() {
            format!("DNS:{}", format_addr_list(&self.v4_dns))
        } else {
            "DNS:なし".to_string()
        };

        let v6_ip_part = if self.v6_router_discovery == Some(true)
            || (self.v6_router_discovery.is_none() && self.v6_addresses.is_empty())
        {
            "自動".to_string()
        } else if self.v6_addresses.is_empty() {
            "固定(アドレスなし)".to_string()
        } else {
            let (first_ip, first_pref) = self.v6_addresses[0];
            let first_str = format!("{first_ip}/{first_pref}");
            if self.v6_addresses.len() == 1 {
                first_str
            } else {
                format!("{first_str} (計{}件)", self.v6_addresses.len())
            }
        };
        let v6_dns_part = if self.v6_dns_auto {
            "DNS:自動".to_string()
        } else if !self.v6_dns.is_empty() {
            format!("DNS:{}", format_addr_list(&self.v6_dns))
        } else {
            "DNS:なし".to_string()
        };

        format!("IPv4: {v4_ip_part} / {v4_dns_part}\nIPv6: {v6_ip_part} / {v6_dns_part}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_record_format_summary() {
        let dhcp_snap = SnapshotRecord {
            v4_dhcp: true,
            v4_dns_auto: true,
            v6_router_discovery: Some(true),
            v6_dns_auto: true,
            ..Default::default()
        };
        assert_eq!(
            dhcp_snap.format_summary(),
            "IPv4: DHCP / DNS:自動\nIPv6: 自動 / DNS:自動"
        );

        let static_snap = SnapshotRecord {
            v4_dhcp: false,
            v4_addresses: vec![
                (
                    Ipv4Addr::new(192, 168, 1, 50),
                    Ipv4Addr::new(255, 255, 255, 0),
                ),
                (Ipv4Addr::new(10, 0, 0, 10), Ipv4Addr::new(255, 255, 0, 0)),
            ],
            v4_dns_auto: false,
            v4_dns: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            v6_router_discovery: Some(false),
            v6_addresses: vec![("fd00::50".parse().unwrap(), 64)],
            v6_dns_auto: false,
            v6_dns: vec!["2606:4700:4700::1111".parse().unwrap()],
            ..Default::default()
        };
        assert_eq!(
            static_snap.format_summary(),
            "IPv4: 192.168.1.50/24 (計2件) / DNS:1.1.1.1, 8.8.8.8\nIPv6: fd00::50/64 / DNS:2606:4700:4700::1111"
        );
    }
}
