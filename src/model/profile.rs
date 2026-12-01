//! ネットワークプロファイルおよび適用タスクのデータ型定義。

use std::net::{Ipv4Addr, Ipv6Addr};

/// IPv4 アドレスの設定モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ipv4Mode {
    #[default]
    Unchanged,
    Dhcp,
    Static,
}

impl Ipv4Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Dhcp => "dhcp",
            Self::Static => "static",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "unchanged" | "" => Some(Self::Unchanged),
            "dhcp" | "auto" => Some(Self::Dhcp),
            "static" | "manual" => Some(Self::Static),
            _ => None,
        }
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::Unchanged => "変更しない",
            Self::Dhcp => "DHCP (自動取得)",
            Self::Static => "固定 IP",
        }
    }
}

/// IPv6 アドレスの設定モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ipv6Mode {
    #[default]
    Unchanged,
    Auto,
    Static,
}

impl Ipv6Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Auto => "auto",
            Self::Static => "static",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "unchanged" | "" => Some(Self::Unchanged),
            "auto" | "dhcp" | "slaac" => Some(Self::Auto),
            "static" | "manual" => Some(Self::Static),
            _ => None,
        }
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::Unchanged => "変更しない",
            Self::Auto => "自動取得 (SLAAC/DHCPv6)",
            Self::Static => "固定 IP",
        }
    }
}

/// DNS サーバーの設定モード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DnsMode {
    #[default]
    Unchanged,
    Auto,
    Manual,
}

impl DnsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "unchanged" | "" => Some(Self::Unchanged),
            "auto" | "dhcp" => Some(Self::Auto),
            "manual" | "static" => Some(Self::Manual),
            _ => None,
        }
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::Unchanged => "変更しない",
            Self::Auto => "自動取得",
            Self::Manual => "手動指定",
        }
    }
}

/// プロファイル内の IPv4 設定。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ipv4Profile {
    pub ip_mode: Ipv4Mode,
    pub address: Option<Ipv4Addr>,
    pub subnet_mask: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub dns_mode: DnsMode,
    pub primary_dns: Option<Ipv4Addr>,
    pub secondary_dns: Option<Ipv4Addr>,
}

impl Ipv4Profile {
    /// 一覧表示用の短い要約文字列を生成する。
    pub fn summary(&self) -> String {
        let ip_part = match self.ip_mode {
            Ipv4Mode::Unchanged => "変更なし".to_string(),
            Ipv4Mode::Dhcp => "DHCP".to_string(),
            Ipv4Mode::Static => match (self.address, self.subnet_mask) {
                (Some(ip), Some(mask)) => {
                    if let Some(prefix) = crate::validation::ipv4_mask_to_prefix(mask) {
                        format!("{ip}/{prefix}")
                    } else {
                        format!("{ip} ({mask})")
                    }
                }
                (Some(ip), None) => ip.to_string(),
                _ => "固定(未設定)".to_string(),
            },
        };
        let dns_part = match self.dns_mode {
            DnsMode::Unchanged => String::new(),
            DnsMode::Auto => " / DNS:自動".to_string(),
            DnsMode::Manual => match (self.primary_dns, self.secondary_dns) {
                (Some(d1), Some(d2)) => format!(" / DNS:{d1},{d2}"),
                (Some(d1), None) => format!(" / DNS:{d1}"),
                _ => " / DNS:手動".to_string(),
            },
        };
        format!("{ip_part}{dns_part}")
    }
}

/// プロファイル内の IPv6 設定。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ipv6Profile {
    pub ip_mode: Ipv6Mode,
    pub address: Option<Ipv6Addr>,
    pub prefix_length: Option<u8>,
    pub gateway: Option<Ipv6Addr>,
    pub dns_mode: DnsMode,
    pub primary_dns: Option<Ipv6Addr>,
    pub secondary_dns: Option<Ipv6Addr>,
}

impl Ipv6Profile {
    /// 一覧表示用の短い要約文字列を生成する。
    pub fn summary(&self) -> String {
        let ip_part = match self.ip_mode {
            Ipv6Mode::Unchanged => "変更なし".to_string(),
            Ipv6Mode::Auto => "自動".to_string(),
            Ipv6Mode::Static => match (self.address, self.prefix_length) {
                (Some(ip), Some(prefix)) => format!("{ip}/{prefix}"),
                (Some(ip), None) => ip.to_string(),
                _ => "固定(未設定)".to_string(),
            },
        };
        let dns_part = match self.dns_mode {
            DnsMode::Unchanged => String::new(),
            DnsMode::Auto => " / DNS:自動".to_string(),
            DnsMode::Manual => match (self.primary_dns, self.secondary_dns) {
                (Some(d1), Some(d2)) => format!(" / DNS:{d1},{d2}"),
                (Some(d1), None) => format!(" / DNS:{d1}"),
                _ => " / DNS:手動".to_string(),
            },
        };
        format!("{ip_part}{dns_part}")
    }
}

/// 登録地点ごとのネットワークプロファイル。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkProfile {
    pub id: String,
    pub name: String,
    pub preferred_adapter_guid: Option<String>,
    pub memo: String,
    pub ipv4: Ipv4Profile,
    pub ipv6: Ipv6Profile,
}

/// 特権ワーカーへ渡す適用タスク。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyTask {
    pub adapter_guid: String,
    pub profile: NetworkProfile,
    pub auto_rollback: bool,
    pub pipe_name: Option<String>,
}

/// 名前付きパイプ経由で通知される進捗ステップ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyStepProgress {
    pub step_index: u32,
    pub total_steps: u32,
    pub message: String,
}

/// 特権ワーカーからの適用完了レポート。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub success: bool,
    pub rolled_back: bool,
    pub summary: String,
    pub details: Vec<String>,
    pub snapshot_ini: Option<String>,
}
