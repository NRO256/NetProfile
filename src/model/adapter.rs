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
