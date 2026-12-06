//! 直前スナップショット（`last_snapshot.ini`）の永続化モジュール。

use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;

use crate::config::atomic_write_file;
use crate::config::ini::{iter_key_values, parse_bool, sanitize_ini_value};
use crate::model::SnapshotRecord;
use crate::validation::{is_valid_ipv4_subnet_mask, validate_adapter_guid};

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
        for (key, val) in iter_key_values(content) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn test_snapshot_store_parse_rejects_invalid_mask_prefix_and_control_chars() {
        let bad_mask = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nv4_addresses=192.168.1.10/255.0.255.0\r\n";
        assert!(SnapshotStore::parse(bad_mask).is_none());

        let bad_prefix = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nv6_addresses=fd00::1/129\r\n";
        assert!(SnapshotStore::parse(bad_prefix).is_none());

        let bad_ctrl = "[Snapshot]\r\nadapter_guid={12345678-1234-1234-1234-123456789ABC}\r\nadapter_name=bad\x07name\r\n";
        assert!(SnapshotStore::parse(bad_ctrl).is_none());
    }
}
