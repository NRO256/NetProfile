//! プロファイル一覧（`profiles.ini`）の永続化モジュール。

use std::collections::HashSet;
use std::fs;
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
        let mut current: Option<(NetworkProfile, Vec<String>)> = None;

        let flush = |cur: &mut Option<(NetworkProfile, Vec<String>)>,
                     store: &mut Self,
                     errors: &mut Vec<String>| {
            if let Some((p, parse_errs)) = cur.take() {
                if !parse_errs.is_empty() {
                    errors.extend(parse_errs);
                    return;
                }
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
                        current = Some((
                            NetworkProfile {
                                id: id.trim().to_string(),
                                ..Default::default()
                            },
                            Vec::new(),
                        ));
                    }
                }
                IniLine::KeyValue { key, value: val } => {
                    let Some((prof, parse_errs)) = current.as_mut() else {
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
                        "v4_ip_mode" => match Ipv4Mode::parse(val) {
                            Some(m) => prof.ipv4.ip_mode = m,
                            None => parse_errs.push(format!(
                                "[profile.{}] v4_ip_mode の値 '{}' が不正です。",
                                prof.id, val
                            )),
                        },
                        "v4_addr" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v4_addr",
                                &mut prof.ipv4.address,
                                parse_errs,
                            );
                        }
                        "v4_mask" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v4_mask",
                                &mut prof.ipv4.subnet_mask,
                                parse_errs,
                            );
                        }
                        "v4_gw" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v4_gw",
                                &mut prof.ipv4.gateway,
                                parse_errs,
                            );
                        }
                        "v4_dns_mode" => match DnsMode::parse(val) {
                            Some(m) => prof.ipv4.dns_mode = m,
                            None => parse_errs.push(format!(
                                "[profile.{}] v4_dns_mode の値 '{}' が不正です。",
                                prof.id, val
                            )),
                        },
                        "v4_dns1" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v4_dns1",
                                &mut prof.ipv4.primary_dns,
                                parse_errs,
                            );
                        }
                        "v4_dns2" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v4_dns2",
                                &mut prof.ipv4.secondary_dns,
                                parse_errs,
                            );
                        }
                        "v6_ip_mode" => match Ipv6Mode::parse(val) {
                            Some(m) => prof.ipv6.ip_mode = m,
                            None => parse_errs.push(format!(
                                "[profile.{}] v6_ip_mode の値 '{}' が不正です。",
                                prof.id, val
                            )),
                        },
                        "v6_addr" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v6_addr",
                                &mut prof.ipv6.address,
                                parse_errs,
                            );
                        }
                        "v6_prefix" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v6_prefix",
                                &mut prof.ipv6.prefix_length,
                                parse_errs,
                            );
                        }
                        "v6_gw" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v6_gw",
                                &mut prof.ipv6.gateway,
                                parse_errs,
                            );
                        }
                        "v6_dns_mode" => match DnsMode::parse(val) {
                            Some(m) => prof.ipv6.dns_mode = m,
                            None => parse_errs.push(format!(
                                "[profile.{}] v6_dns_mode の値 '{}' が不正です。",
                                prof.id, val
                            )),
                        },
                        "v6_dns1" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v6_dns1",
                                &mut prof.ipv6.primary_dns,
                                parse_errs,
                            );
                        }
                        "v6_dns2" => {
                            parse_optional_field(
                                val,
                                &prof.id,
                                "v6_dns2",
                                &mut prof.ipv6.secondary_dns,
                                parse_errs,
                            );
                        }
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

fn parse_optional_field<T: std::str::FromStr>(
    val: &str,
    profile_id: &str,
    key: &str,
    target: &mut Option<T>,
    parse_errs: &mut Vec<String>,
) {
    if val.is_empty() {
        *target = None;
        return;
    }
    match val.parse::<T>() {
        Ok(parsed) => *target = Some(parsed),
        Err(_) => parse_errs.push(format!(
            "[profile.{profile_id}] {key} の値 '{val}' が不正です。"
        )),
    }
}

/// 現在のアダプタ状態から新規プロファイルの初期値を作成する。
pub fn profile_from_adapter(
    id: String,
    name: String,
    adapter: &crate::model::NetworkAdapterInfo,
) -> NetworkProfile {
    let ipv4 = if adapter.ipv4_dhcp_enabled {
        let (dns_mode, d1, d2) = if adapter.ipv4_static_dns_configured == Some(true)
            && !adapter.ipv4_dns_servers.is_empty()
        {
            (
                DnsMode::Manual,
                adapter.ipv4_dns_servers.first().copied(),
                adapter.ipv4_dns_servers.get(1).copied(),
            )
        } else {
            (DnsMode::Auto, None, None)
        };
        Ipv4Profile {
            ip_mode: Ipv4Mode::Dhcp,
            dns_mode,
            primary_dns: d1,
            secondary_dns: d2,
            ..Default::default()
        }
    } else {
        let (addr, mask) = adapter
            .ipv4_addresses
            .first()
            .map(|(ip, pref)| (Some(*ip), crate::validation::prefix_to_ipv4_mask(*pref)))
            .unwrap_or((None, None));
        let (dns_mode, d1, d2) = if adapter.ipv4_static_dns_configured == Some(false)
            || adapter.ipv4_dns_servers.is_empty()
        {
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

    let (v6_dns_mode, v6_d1, v6_d2) = if adapter.ipv6_addresses.is_empty() {
        if adapter.ipv6_static_dns_configured != Some(false) && !adapter.ipv6_dns_servers.is_empty()
        {
            (
                DnsMode::Manual,
                adapter.ipv6_dns_servers.first().copied(),
                adapter.ipv6_dns_servers.get(1).copied(),
            )
        } else {
            (DnsMode::Unchanged, None, None)
        }
    } else if adapter.ipv6_static_dns_configured == Some(false) {
        (DnsMode::Auto, None, None)
    } else if !adapter.ipv6_dns_servers.is_empty() {
        (
            DnsMode::Manual,
            adapter.ipv6_dns_servers.first().copied(),
            adapter.ipv6_dns_servers.get(1).copied(),
        )
    } else {
        (DnsMode::Unchanged, None, None)
    };

    let ipv6 = if let Some((addr, pref)) = adapter.ipv6_addresses.first().copied() {
        if adapter.ipv6_has_manual_address {
            Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some(addr),
                prefix_length: Some(pref),
                gateway: adapter.ipv6_gateways.first().copied(),
                dns_mode: v6_dns_mode,
                primary_dns: v6_d1,
                secondary_dns: v6_d2,
            }
        } else {
            Ipv6Profile {
                ip_mode: Ipv6Mode::Auto,
                dns_mode: v6_dns_mode,
                primary_dns: v6_d1,
                secondary_dns: v6_d2,
                ..Default::default()
            }
        }
    } else {
        Ipv6Profile {
            ip_mode: Ipv6Mode::Unchanged,
            dns_mode: v6_dns_mode,
            primary_dns: v6_d1,
            secondary_dns: v6_d2,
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
    use std::net::{Ipv4Addr, Ipv6Addr};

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

    #[test]
    fn test_profile_from_adapter_ipv6_origin_and_dhcp_manual_dns() {
        use crate::model::NetworkAdapterInfo;

        let slaac_adapter = NetworkAdapterInfo {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "Wi-Fi".to_string(),
            ipv4_dhcp_enabled: true,
            ipv4_dns_servers: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            ipv4_static_dns_configured: Some(true),
            ipv6_addresses: vec![("2001:db8::10".parse().unwrap(), 64)],
            ipv6_has_manual_address: false,
            ipv6_dns_servers: vec!["fe80::1".parse().unwrap()],
            ipv6_static_dns_configured: Some(false),
            ..Default::default()
        };
        let prof_slaac = profile_from_adapter("p1".into(), "SLAAC".into(), &slaac_adapter);
        assert_eq!(prof_slaac.ipv4.ip_mode, Ipv4Mode::Dhcp);
        assert_eq!(prof_slaac.ipv4.dns_mode, DnsMode::Manual);
        assert_eq!(prof_slaac.ipv4.primary_dns, Some(Ipv4Addr::new(1, 1, 1, 1)));
        assert_eq!(
            prof_slaac.ipv4.secondary_dns,
            Some(Ipv4Addr::new(8, 8, 8, 8))
        );
        assert_eq!(prof_slaac.ipv6.ip_mode, Ipv6Mode::Auto);
        assert_eq!(prof_slaac.ipv6.address, None);
        assert_eq!(prof_slaac.ipv6.prefix_length, None);
        assert_eq!(prof_slaac.ipv6.dns_mode, DnsMode::Auto);

        let manual_adapter = NetworkAdapterInfo {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "LAN".to_string(),
            ipv4_dhcp_enabled: true,
            ipv4_dns_servers: vec![Ipv4Addr::new(192, 168, 1, 1)],
            ipv4_static_dns_configured: Some(false),
            ipv6_addresses: vec![("fd00::50".parse().unwrap(), 64)],
            ipv6_has_manual_address: true,
            ipv6_dns_servers: vec!["2606:4700:4700::1111".parse().unwrap()],
            ipv6_static_dns_configured: Some(true),
            ..Default::default()
        };
        let prof_manual = profile_from_adapter("p2".into(), "手動".into(), &manual_adapter);
        assert_eq!(prof_manual.ipv4.dns_mode, DnsMode::Auto);
        assert_eq!(prof_manual.ipv6.ip_mode, Ipv6Mode::Static);
        assert_eq!(
            prof_manual.ipv6.address,
            Some("fd00::50".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(prof_manual.ipv6.prefix_length, Some(64));
        assert_eq!(prof_manual.ipv6.dns_mode, DnsMode::Manual);

        let empty_v6_auto_dns = NetworkAdapterInfo {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "EmptyV6".to_string(),
            ipv6_static_dns_configured: Some(false),
            ..Default::default()
        };
        let prof_empty_v6 = profile_from_adapter("p3".into(), "空V6".into(), &empty_v6_auto_dns);
        assert_eq!(prof_empty_v6.ipv6.ip_mode, Ipv6Mode::Unchanged);
        assert_eq!(prof_empty_v6.ipv6.dns_mode, DnsMode::Unchanged);

        let empty_v6_manual_dns = NetworkAdapterInfo {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "EmptyV6ManualDns".to_string(),
            ipv6_dns_servers: vec!["2606:4700:4700::1111".parse().unwrap()],
            ipv6_static_dns_configured: Some(true),
            ..Default::default()
        };
        let prof_empty_v6_dns =
            profile_from_adapter("p4".into(), "手動DNSのみV6".into(), &empty_v6_manual_dns);
        assert_eq!(prof_empty_v6_dns.ipv6.ip_mode, Ipv6Mode::Unchanged);
        assert_eq!(prof_empty_v6_dns.ipv6.dns_mode, DnsMode::Manual);
    }

    #[test]
    fn test_parse_with_diagnostics_bom_and_invalid_values_quarantined() {
        let bom_ini =
            "\u{FEFF}[profile.home]\r\nname=自宅\r\nv4_ip_mode=dhcp\r\nv4_dns_mode=auto\r\n";
        let (store, errs) = ProfileStore::parse_with_diagnostics(bom_ini);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[0].id, "home");

        let bad_ini = "\
[profile.bad_ip]
name=破損IP
v4_ip_mode=static
v4_addr=not-an-ip
v4_mask=255.255.255.0

[profile.bad_mode]
name=未知モード
v4_ip_mode=quantum

[profile.good]
name=正常
v4_ip_mode=dhcp
v4_dns_mode=auto
";
        let (store2, errs2) = ProfileStore::parse_with_diagnostics(bad_ini);
        assert_eq!(store2.profiles.len(), 1);
        assert_eq!(store2.profiles[0].id, "good");
        assert_eq!(errs2.len(), 2);
        assert!(
            errs2
                .iter()
                .any(|e| e.contains("[profile.bad_ip]") && e.contains("v4_addr"))
        );
        assert!(
            errs2
                .iter()
                .any(|e| e.contains("[profile.bad_mode]") && e.contains("v4_ip_mode"))
        );
    }
}
