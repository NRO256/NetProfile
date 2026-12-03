//! プロファイル一覧（`profiles.ini`）および直前スナップショット（`last_snapshot.ini`）の永続化モジュール。

use std::collections::HashSet;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::app_config::parse_bool;
use crate::config::atomic_write_file;
use crate::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkProfile, SnapshotRecord,
};
use crate::validation::{
    is_valid_ipv4_subnet_mask, validate_adapter_guid, validate_profile, validate_profile_id,
};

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

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                flush(&mut current, &mut store, &mut errors);
                let inner = &line[1..line.len() - 1].trim();
                if let Some(id) = inner.strip_prefix("profile.") {
                    current = Some(NetworkProfile {
                        id: id.trim().to_string(),
                        ..Default::default()
                    });
                }
                continue;
            }
            let Some(prof) = current.as_mut() else {
                continue;
            };
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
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

/// マルチホーム対応の直前スナップショット永続化ストア（`last_snapshot.ini`）。
pub struct SnapshotStore;

impl SnapshotStore {
    pub fn serialize(snap: &SnapshotRecord) -> String {
        let mut out = String::from("# NetProfile Last Snapshot\r\n[Snapshot]\r\n");
        out.push_str(&format!("adapter_guid={}\r\n", snap.adapter_guid));
        out.push_str(&format!(
            "adapter_name={}\r\n",
            sanitize_ini_value(&snap.adapter_name)
        ));
        out.push_str(&format!(
            "captured_at={}\r\n",
            sanitize_ini_value(&snap.captured_at)
        ));
        out.push_str(&format!("v4_dhcp={}\r\n", snap.v4_dhcp));
        let v4_addrs: Vec<String> = snap
            .v4_addresses
            .iter()
            .map(|(ip, mask)| format!("{ip}/{mask}"))
            .collect();
        out.push_str(&format!("v4_addresses={}\r\n", v4_addrs.join(",")));
        let v4_gws: Vec<String> = snap.v4_gateways.iter().map(ToString::to_string).collect();
        out.push_str(&format!("v4_gateways={}\r\n", v4_gws.join(",")));
        out.push_str(&format!("v4_dns_auto={}\r\n", snap.v4_dns_auto));
        let v4_dns: Vec<String> = snap.v4_dns.iter().map(ToString::to_string).collect();
        out.push_str(&format!("v4_dns={}\r\n", v4_dns.join(",")));
        if let Some(rd) = snap.v6_router_discovery {
            out.push_str(&format!("v6_router_discovery={rd}\r\n"));
        }
        let v6_addrs: Vec<String> = snap
            .v6_addresses
            .iter()
            .map(|(ip, pref)| format!("{ip}/{pref}"))
            .collect();
        out.push_str(&format!("v6_addresses={}\r\n", v6_addrs.join(",")));
        let v6_gws: Vec<String> = snap.v6_gateways.iter().map(ToString::to_string).collect();
        out.push_str(&format!("v6_gateways={}\r\n", v6_gws.join(",")));
        out.push_str(&format!("v6_dns_auto={}\r\n", snap.v6_dns_auto));
        let v6_dns: Vec<String> = snap.v6_dns.iter().map(ToString::to_string).collect();
        out.push_str(&format!("v6_dns={}\r\n", v6_dns.join(",")));
        out
    }

    pub fn parse(content: &str) -> Option<SnapshotRecord> {
        let mut snap = SnapshotRecord::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(';')
                || line.starts_with('[')
            {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "adapter_guid" => snap.adapter_guid = val.to_string(),
                "adapter_name" => {
                    if val.chars().any(|c| c.is_control()) {
                        return None;
                    }
                    snap.adapter_name = val.to_string();
                }
                "captured_at" => {
                    if val.chars().any(|c| c.is_control()) {
                        return None;
                    }
                    snap.captured_at = val.to_string();
                }
                "v4_dhcp" => snap.v4_dhcp = parse_bool(val)?,
                "v4_addresses" => {
                    snap.v4_addresses = parse_csv_list(val, |item| {
                        let (ip_s, mask_s) = item.split_once('/')?;
                        let ip = ip_s.trim().parse::<Ipv4Addr>().ok()?;
                        let mask = mask_s.trim().parse::<Ipv4Addr>().ok()?;
                        if ip.is_unspecified() || !is_valid_ipv4_subnet_mask(mask) {
                            return None;
                        }
                        Some((ip, mask))
                    })?;
                }
                "v4_gateways" => {
                    snap.v4_gateways = parse_csv_list(val, |s| s.parse::<Ipv4Addr>().ok())?;
                }
                "v4_dns_auto" => snap.v4_dns_auto = parse_bool(val)?,
                "v4_dns" => {
                    snap.v4_dns = parse_csv_list(val, |s| s.parse::<Ipv4Addr>().ok())?;
                }
                "v6_router_discovery" => snap.v6_router_discovery = Some(parse_bool(val)?),
                "v6_addresses" => {
                    snap.v6_addresses = parse_csv_list(val, |item| {
                        let (ip_s, pref_s) = item.split_once('/')?;
                        let ip = ip_s.trim().parse::<Ipv6Addr>().ok()?;
                        let pref = pref_s.trim().parse::<u8>().ok()?;
                        if ip.is_unspecified() || !(1..=128).contains(&pref) {
                            return None;
                        }
                        Some((ip, pref))
                    })?;
                }
                "v6_gateways" => {
                    snap.v6_gateways = parse_csv_list(val, |s| s.parse::<Ipv6Addr>().ok())?;
                }
                "v6_dns_auto" => snap.v6_dns_auto = parse_bool(val)?,
                "v6_dns" => {
                    snap.v6_dns = parse_csv_list(val, |s| s.parse::<Ipv6Addr>().ok())?;
                }
                _ => {}
            }
        }
        if validate_adapter_guid(&snap.adapter_guid).is_err() {
            return None;
        }
        Some(snap)
    }

    pub fn load_from_path(path: &Path) -> Option<SnapshotRecord> {
        fs::read_to_string(path).ok().and_then(|s| Self::parse(&s))
    }

    pub fn save_to_path(snap: &SnapshotRecord, path: &Path) -> Result<(), String> {
        atomic_write_file(path, Self::serialize(snap).as_bytes())
    }
}

fn parse_csv_list<T, F>(val: &str, mut f: F) -> Option<Vec<T>>
where
    F: FnMut(&str) -> Option<T>,
{
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in trimmed.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return None;
        }
        out.push(f(item)?);
    }
    Some(out)
}

fn sanitize_ini_value(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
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
    fn test_snapshot_store_multihomed_roundtrip() {
        let snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            adapter_name: "イーサネット".to_string(),
            captured_at: "2026-12-02 06:38:00".to_string(),
            v4_dhcp: false,
            v4_addresses: vec![
                (
                    Ipv4Addr::new(192, 168, 1, 50),
                    Ipv4Addr::new(255, 255, 255, 0),
                ),
                (Ipv4Addr::new(10, 0, 0, 50), Ipv4Addr::new(255, 255, 0, 0)),
            ],
            v4_gateways: vec![Ipv4Addr::new(192, 168, 1, 1)],
            v4_dns_auto: false,
            v4_dns: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
            v6_router_discovery: Some(true),
            v6_addresses: vec![
                ("fd00::50".parse().unwrap(), 64),
                ("fd00::51".parse().unwrap(), 64),
            ],
            v6_gateways: vec!["fe80::1".parse().unwrap()],
            v6_dns_auto: false,
            v6_dns: vec!["2606:4700:4700::1111".parse().unwrap()],
        };
        let text = SnapshotStore::serialize(&snap);
        let parsed = SnapshotStore::parse(&text).unwrap();
        assert_eq!(parsed, snap);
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
    fn test_snapshot_store_parse_rejects_invalid_mask_prefix_and_control_chars() {
        let bad_mask = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nv4_addresses=192.168.1.10/255.0.255.0\r\n";
        assert!(SnapshotStore::parse(bad_mask).is_none());

        let bad_prefix = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nv6_addresses=fd00::1/129\r\n";
        assert!(SnapshotStore::parse(bad_prefix).is_none());

        let bad_ctrl = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nadapter_name=bad\x07name\r\n";
        assert!(SnapshotStore::parse(bad_ctrl).is_none());
    }
}
