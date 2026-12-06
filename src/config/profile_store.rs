//! プロファイル一覧（`profiles.ini`）の永続化モジュール。

use std::collections::HashSet;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::atomic_write_file;
use crate::config::ini::{IniLine, parse_ini_line, sanitize_ini_value};
use crate::model::{DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkProfile};
use crate::validation::{validate_profile, validate_profile_id};

/// プロファイル一覧ストア（出現順をそのまま並び順として保持）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileStore {
    pub profiles: Vec<NetworkProfile>,
}

impl ProfileStore {
    /// 一意なプロファイル ID を自動生成する。
    pub fn generate_unique_id(&self, prefix: &str) -> String {
        let existing: HashSet<&str> = self.profiles.iter().map(|p| p.id.as_str()).collect();
        let base_prefix: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(24)
            .collect();
        let base_prefix = if base_prefix.is_empty() {
            "prof".to_string()
        } else {
            base_prefix
        };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        for seq in 1u32..=9999 {
            let candidate = format!("{base_prefix}_{ts:x}_{seq}");
            if !existing.contains(candidate.as_str()) {
                return candidate;
            }
        }
        format!("{base_prefix}_{ts:x}_overflow")
    }

    /// 既存 ID との衝突を回避して一意 ID を返す（インポート用 `_2`, `_3` 自動採番）。
    pub fn resolve_non_conflicting_id(&self, desired: &str) -> String {
        let existing: HashSet<&str> = self.profiles.iter().map(|p| p.id.as_str()).collect();
        if validate_profile_id(desired).is_ok() && !existing.contains(desired) {
            return desired.to_string();
        }
        let clean: String = desired
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(56)
            .collect();
        let clean = if clean.is_empty() {
            "imported".to_string()
        } else {
            clean
        };
        for n in 2u32..=9999 {
            let candidate = format!("{clean}_{n}");
            if !existing.contains(candidate.as_str()) {
                return candidate;
            }
        }
        self.generate_unique_id("imported")
    }

    /// 指定インデックスのプロファイルを 1 つ上へ移動する。移動後のインデックスを返す。
    pub fn move_up(&mut self, idx: usize) -> Option<usize> {
        if idx == 0 || idx >= self.profiles.len() {
            return None;
        }
        self.profiles.swap(idx, idx - 1);
        Some(idx - 1)
    }

    /// 指定インデックスのプロファイルを 1 つ下へ移動する。移動後のインデックスを返す。
    pub fn move_down(&mut self, idx: usize) -> Option<usize> {
        if idx + 1 >= self.profiles.len() {
            return None;
        }
        self.profiles.swap(idx, idx + 1);
        Some(idx + 1)
    }

    /// 外部 INI からプロファイルを取り込み、不正レコードを隔離しつつ追加する。
    /// 戻り値: `(追加件数, スキップされたエラーメッセージ一覧)`。
    pub fn import_from_str(&mut self, content: &str) -> (usize, Vec<String>) {
        let (parsed, mut errors) = Self::parse_with_diagnostics(content);
        let mut added = 0usize;
        for mut prof in parsed.profiles {
            prof.id = self.resolve_non_conflicting_id(&prof.id);
            match validate_profile(&prof) {
                Ok(()) => {
                    self.profiles.push(prof);
                    added += 1;
                }
                Err(e) => {
                    errors.push(format!("プロファイル「{}」: {}", prof.name, e.message));
                }
            }
        }
        (added, errors)
    }

    /// `profiles.ini` テキストをパースする（不正セクションは診断メッセージとして分離）。
    pub fn parse_with_diagnostics(content: &str) -> (Self, Vec<String>) {
        let mut store = Self::default();
        let mut errors = Vec::new();
        let mut current: Option<NetworkProfile> = None;

        let flush =
            |cur: &mut Option<NetworkProfile>, store: &mut Self, errors: &mut Vec<String>| {
                if let Some(p) = cur.take() {
                    match validate_profile(&p) {
                        Ok(()) => store.profiles.push(p),
                        Err(e) => errors.push(format!("[profile.{}] {}", p.id, e.message)),
                    }
                }
            };

        for entry in content.lines().filter_map(parse_ini_line) {
            match entry {
                IniLine::Section(inner) => {
                    flush(&mut current, &mut store, &mut errors);
                    if let Some(id) = inner.strip_prefix("profile.") {
                        current = Some(NetworkProfile {
                            id: id.trim().to_string(),
                            ..Default::default()
                        });
                    }
                }
                IniLine::KeyValue { key, value: val } => {
                    let Some(prof) = current.as_mut() else {
                        continue;
                    };
                    match key.as_str() {
                        "name" => prof.name = val.to_string(),
                        "preferred_adapter_guid" => {
                            if !val.is_empty() {
                                prof.preferred_adapter_guid = Some(val.to_string());
                            }
                        }
                        "memo" => prof.memo = val.to_string(),
                        "v4_ip_mode" => {
                            if let Some(m) = Ipv4Mode::parse(val) {
                                prof.ipv4.ip_mode = m;
                            }
                        }
                        "v4_addr" => prof.ipv4.address = val.parse::<Ipv4Addr>().ok(),
                        "v4_mask" => prof.ipv4.subnet_mask = val.parse::<Ipv4Addr>().ok(),
                        "v4_gw" => prof.ipv4.gateway = val.parse::<Ipv4Addr>().ok(),
                        "v4_dns_mode" => {
                            if let Some(m) = DnsMode::parse(val) {
                                prof.ipv4.dns_mode = m;
                            }
                        }
                        "v4_dns1" => prof.ipv4.primary_dns = val.parse::<Ipv4Addr>().ok(),
                        "v4_dns2" => prof.ipv4.secondary_dns = val.parse::<Ipv4Addr>().ok(),
                        "v6_ip_mode" => {
                            if let Some(m) = Ipv6Mode::parse(val) {
                                prof.ipv6.ip_mode = m;
                            }
                        }
                        "v6_addr" => prof.ipv6.address = val.parse::<Ipv6Addr>().ok(),
                        "v6_prefix" => prof.ipv6.prefix_length = val.parse::<u8>().ok(),
                        "v6_gw" => prof.ipv6.gateway = val.parse::<Ipv6Addr>().ok(),
                        "v6_dns_mode" => {
                            if let Some(m) = DnsMode::parse(val) {
                                prof.ipv6.dns_mode = m;
                            }
                        }
                        "v6_dns1" => prof.ipv6.primary_dns = val.parse::<Ipv6Addr>().ok(),
                        "v6_dns2" => prof.ipv6.secondary_dns = val.parse::<Ipv6Addr>().ok(),
                        _ => {}
                    }
                }
            }
        }
        flush(&mut current, &mut store, &mut errors);
        (store, errors)
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from("# NetProfile Profiles Store\r\n");
        for p in &self.profiles {
            if validate_profile(p).is_err() {
                continue;
            }
            out.push_str(&format!("\r\n[profile.{}]\r\n", p.id));
            out.push_str(&format!("name={}\r\n", sanitize_ini_value(&p.name)));
            if let Some(guid) = &p.preferred_adapter_guid {
                out.push_str(&format!("preferred_adapter_guid={guid}\r\n"));
            }
            if !p.memo.is_empty() {
                out.push_str(&format!("memo={}\r\n", sanitize_ini_value(&p.memo)));
            }
            out.push_str(&format!("v4_ip_mode={}\r\n", p.ipv4.ip_mode.as_str()));
            if let Some(a) = p.ipv4.address {
                out.push_str(&format!("v4_addr={a}\r\n"));
            }
            if let Some(m) = p.ipv4.subnet_mask {
                out.push_str(&format!("v4_mask={m}\r\n"));
            }
            if let Some(g) = p.ipv4.gateway {
                out.push_str(&format!("v4_gw={g}\r\n"));
            }
            out.push_str(&format!("v4_dns_mode={}\r\n", p.ipv4.dns_mode.as_str()));
            if let Some(d1) = p.ipv4.primary_dns {
                out.push_str(&format!("v4_dns1={d1}\r\n"));
            }
            if let Some(d2) = p.ipv4.secondary_dns {
                out.push_str(&format!("v4_dns2={d2}\r\n"));
            }
            out.push_str(&format!("v6_ip_mode={}\r\n", p.ipv6.ip_mode.as_str()));
            if let Some(a) = p.ipv6.address {
                out.push_str(&format!("v6_addr={a}\r\n"));
            }
            if let Some(pref) = p.ipv6.prefix_length {
                out.push_str(&format!("v6_prefix={pref}\r\n"));
            }
            if let Some(g) = p.ipv6.gateway {
                out.push_str(&format!("v6_gw={g}\r\n"));
            }
            out.push_str(&format!("v6_dns_mode={}\r\n", p.ipv6.dns_mode.as_str()));
            if let Some(d1) = p.ipv6.primary_dns {
                out.push_str(&format!("v6_dns1={d1}\r\n"));
            }
            if let Some(d2) = p.ipv6.secondary_dns {
                out.push_str(&format!("v6_dns2={d2}\r\n"));
            }
        }
        out
    }

    pub fn load_from_path(path: &Path) -> (Self, Vec<String>) {
        match fs::read_to_string(path) {
            Ok(s) => Self::parse_with_diagnostics(&s),
            Err(_) => (Self::default(), Vec::new()),
        }
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        atomic_write_file(path, self.serialize().as_bytes())
    }
}

/// 現在のアダプタ状態から新規プロファイルの初期値を作成する。
pub fn profile_from_adapter(
    id: String,
    name: String,
    adapter: &crate::model::NetworkAdapterInfo,
) -> NetworkProfile {
    let ipv4 = if adapter.ipv4_dhcp_enabled {
        Ipv4Profile {
            ip_mode: Ipv4Mode::Dhcp,
            dns_mode: DnsMode::Auto,
            ..Default::default()
        }
    } else {
        let (addr, mask) = adapter
            .ipv4_addresses
            .first()
            .map(|(ip, pref)| (Some(*ip), crate::validation::prefix_to_ipv4_mask(*pref)))
            .unwrap_or((None, None));
        let (dns_mode, d1, d2) = if adapter.ipv4_dns_servers.is_empty() {
            (DnsMode::Unchanged, None, None)
        } else {
            (
                DnsMode::Manual,
                adapter.ipv4_dns_servers.first().copied(),
                adapter.ipv4_dns_servers.get(1).copied(),
            )
        };
        Ipv4Profile {
            ip_mode: if addr.is_some() {
                Ipv4Mode::Static
            } else {
                Ipv4Mode::Unchanged
            },
            address: addr,
            subnet_mask: mask,
            gateway: adapter.ipv4_gateways.first().copied(),
            dns_mode,
            primary_dns: d1,
            secondary_dns: d2,
        }
    };

    let ipv6 = if let Some((addr, pref)) = adapter.ipv6_addresses.first().copied() {
        let (dns_mode, d1, d2) = if adapter.ipv6_dns_servers.is_empty() {
            (DnsMode::Unchanged, None, None)
        } else {
            (
                DnsMode::Manual,
                adapter.ipv6_dns_servers.first().copied(),
                adapter.ipv6_dns_servers.get(1).copied(),
            )
        };
        Ipv6Profile {
            ip_mode: Ipv6Mode::Static,
            address: Some(addr),
            prefix_length: Some(pref),
            gateway: adapter.ipv6_gateways.first().copied(),
            dns_mode,
            primary_dns: d1,
            secondary_dns: d2,
        }
    } else {
        Ipv6Profile {
            ip_mode: Ipv6Mode::Unchanged,
            dns_mode: DnsMode::Unchanged,
            ..Default::default()
        }
    };

    NetworkProfile {
        id,
        name,
        preferred_adapter_guid: Some(adapter.adapter_guid.clone()),
        memo: format!("{} から取り込み", adapter.friendly_name),
        ipv4,
        ipv6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_home_profile() -> NetworkProfile {
        NetworkProfile {
            id: "home".to_string(),
            name: "自宅".to_string(),
            preferred_adapter_guid: Some("{12345678-1234-1234-1234-123456789ABC}".to_string()),
            memo: "通常DHCP".to_string(),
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
        }
    }

    fn sample_office_profile() -> NetworkProfile {
        NetworkProfile {
            id: "office".to_string(),
            name: "職場".to_string(),
            preferred_adapter_guid: None,
            memo: "社内LAN固定".to_string(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(192, 168, 10, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: Some(Ipv4Addr::new(192, 168, 10, 1)),
                dns_mode: DnsMode::Manual,
                primary_dns: Some(Ipv4Addr::new(192, 168, 10, 2)),
                secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some("fd00:10::50".parse().unwrap()),
                prefix_length: Some(64),
                gateway: Some("fe80::1".parse().unwrap()),
                dns_mode: DnsMode::Manual,
                primary_dns: Some("2001:4860:4860::8888".parse().unwrap()),
                secondary_dns: None,
            },
        }
    }

    #[test]
    fn test_profile_store_roundtrip_order_and_import_collision() {
        let mut store = ProfileStore {
            profiles: vec![sample_home_profile(), sample_office_profile()],
        };
        assert_eq!(store.move_up(1), Some(0));
        assert_eq!(store.profiles[0].id, "office");

        let serialized = store.serialize();
        let (reloaded, errs) = ProfileStore::parse_with_diagnostics(&serialized);
        assert!(errs.is_empty());
        assert_eq!(reloaded, store);

        // 同一内容のインポートで ID 衝突が自動リネームされ既存が保護されること
        let (added, imp_errs) = store.import_from_str(&serialized);
        assert!(imp_errs.is_empty());
        assert_eq!(added, 2);
        assert_eq!(store.profiles.len(), 4);
        assert_eq!(store.profiles[2].id, "office_2");
        assert_eq!(store.profiles[3].id, "home_2");
    }

    #[test]
    fn test_atomic_write_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("netprofile_test_{}", std::process::id()));
        let file = dir.join("config.ini");
        let cfg = crate::config::AppConfig::default();
        cfg.save_to_path(&file).unwrap();
        let loaded = crate::config::AppConfig::load_from_path(&file);
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(&dir);
    }
}
