//! 直前スナップショット（`last_snapshot.ini`）の永続化モジュール。
//!
//! 既存の単一 `SnapshotStore::serialize` / `parse` は IPC（名前付きパイプ・CLI 引数）互換のため維持し、
//! ファイル永続化にはアダプタ GUID ごとの最新履歴を保持する `SnapshotHistory` を提供する。

use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;

use crate::config::atomic_write_file;
use crate::config::ini::{
    IniLine, iter_key_values, parse_bool, parse_ini_line, sanitize_ini_value,
};
use crate::model::SnapshotRecord;
use crate::validation::{is_valid_ipv4_subnet_mask, validate_adapter_guid};

/// 復元対象スナップショットの選択結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreSnapshotChoice {
    /// 現在選択中のアダプタ GUID に一致する直前スナップショット。
    MatchedAdapter(SnapshotRecord),
    /// 選択中アダプタに履歴がないため全体最新をフォールバック候補として返す。
    FallbackLatest(SnapshotRecord),
}

/// アダプタ GUID ごとの最新履歴を保持するスナップショットストア（最新順、`index 0` が全体最新）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotHistory {
    pub records: Vec<SnapshotRecord>,
}

impl SnapshotHistory {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// 同一 `adapter_guid`（大文字小文字無視）の旧履歴を置換し、先頭（最新）へ挿入する。
    pub fn upsert(&mut self, snap: SnapshotRecord) {
        self.records
            .retain(|r| !r.adapter_guid.eq_ignore_ascii_case(&snap.adapter_guid));
        self.records.insert(0, snap);
    }

    /// 全体で最も新しいスナップショットを返す。
    pub fn latest(&self) -> Option<&SnapshotRecord> {
        self.records.first()
    }

    /// 指定アダプタ GUID の最新スナップショットを検索する。
    pub fn find_by_adapter(&self, guid: &str) -> Option<&SnapshotRecord> {
        self.records
            .iter()
            .find(|r| r.adapter_guid.eq_ignore_ascii_case(guid))
    }

    /// 「直前へ戻す」実行時の復元候補を決定する。
    pub fn resolve_for_restore(
        &self,
        selected_adapter_guid: Option<&str>,
    ) -> Option<RestoreSnapshotChoice> {
        if let Some(guid) = selected_adapter_guid
            && let Some(matched) = self.find_by_adapter(guid)
        {
            return Some(RestoreSnapshotChoice::MatchedAdapter(matched.clone()));
        }
        self.latest()
            .cloned()
            .map(RestoreSnapshotChoice::FallbackLatest)
    }

    /// 複数アダプタ履歴を `[Snapshot.<GUID>]` セクション列として直列化する。
    pub fn serialize(&self) -> String {
        let mut out = String::from("# NetProfile Snapshot History\r\n");
        for snap in &self.records {
            out.push_str(&format!("[Snapshot.{}]\r\n", snap.adapter_guid));
            append_snapshot_body(&mut out, snap);
        }
        out
    }

    /// 新形式（`[Snapshot.<GUID>]` 複数セクション）と旧単一形式（`[Snapshot]`）の両方を読み込む。
    /// 破損セクションや不正 GUID のセクションはスキップし、健全な他アダプタ履歴を保護する。
    pub fn parse(content: &str) -> Self {
        let mut sections: Vec<Vec<(String, &str)>> = Vec::new();
        let mut current: Option<Vec<(String, &str)>> = None;

        for raw in content.lines() {
            match parse_ini_line(raw) {
                Some(IniLine::Section(name)) => {
                    if let Some(sec) = current.take()
                        && !sec.is_empty()
                    {
                        sections.push(sec);
                    }
                    let lower = name.to_ascii_lowercase();
                    if lower == "snapshot" || lower.starts_with("snapshot.") {
                        current = Some(Vec::new());
                    } else {
                        current = None;
                    }
                }
                Some(IniLine::KeyValue { key, value }) => {
                    if let Some(sec) = current.as_mut() {
                        sec.push((key, value));
                    } else if sections.is_empty() {
                        // 先頭セクション見出し省略時の防御対応
                        current = Some(vec![(key, value)]);
                    }
                }
                None => {}
            }
        }
        if let Some(sec) = current.take()
            && !sec.is_empty()
        {
            sections.push(sec);
        }

        let mut records: Vec<SnapshotRecord> = Vec::new();
        for sec in sections {
            if let Some(snap) = parse_snapshot_kv(sec.into_iter())
                && !records
                    .iter()
                    .any(|r| r.adapter_guid.eq_ignore_ascii_case(&snap.adapter_guid))
            {
                records.push(snap);
            }
        }
        Self { records }
    }

    pub fn load_from_path(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        atomic_write_file(path, self.serialize().as_bytes())
    }
}

/// マルチホーム対応の直前スナップショット永続化ストア（IPC 単一形式互換維持）。
pub struct SnapshotStore;

impl SnapshotStore {
    pub fn serialize(snap: &SnapshotRecord) -> String {
        let mut out = String::from("# NetProfile Last Snapshot\r\n[Snapshot]\r\n");
        append_snapshot_body(&mut out, snap);
        out
    }

    pub fn parse(content: &str) -> Option<SnapshotRecord> {
        parse_snapshot_kv(iter_key_values(content))
    }

    pub fn load_from_path(path: &Path) -> Option<SnapshotRecord> {
        SnapshotHistory::load_from_path(path).latest().cloned()
    }

    pub fn save_to_path(snap: &SnapshotRecord, path: &Path) -> Result<(), String> {
        atomic_write_file(path, Self::serialize(snap).as_bytes())
    }
}

fn append_snapshot_body(out: &mut String, snap: &SnapshotRecord) {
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
}

fn parse_snapshot_kv<'a>(kvs: impl Iterator<Item = (String, &'a str)>) -> Option<SnapshotRecord> {
    let mut snap = SnapshotRecord::default();
    for (key, val) in kvs {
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

    fn sample_snap(guid: &str, name: &str, ts: &str) -> SnapshotRecord {
        SnapshotRecord {
            adapter_guid: guid.to_string(),
            adapter_name: name.to_string(),
            captured_at: ts.to_string(),
            v4_dhcp: true,
            v4_dns_auto: true,
            v6_router_discovery: Some(true),
            v6_dns_auto: true,
            ..Default::default()
        }
    }

    #[test]
    fn test_snapshot_history_roundtrip_upsert_and_legacy_compat() {
        let g1 = "{11111111-1111-1111-1111-111111111111}";
        let g2 = "{22222222-2222-2222-2222-222222222222}";
        let s1_old = sample_snap(g1, "有線LAN", "2026-12-18 10:00:00");
        let s2 = sample_snap(g2, "Wi-Fi", "2026-12-18 11:00:00");
        let s1_new = sample_snap(g1, "有線LAN", "2026-12-18 12:00:00");

        let mut history = SnapshotHistory::default();
        history.upsert(s1_old);
        history.upsert(s2.clone());
        assert_eq!(history.len(), 2);
        assert_eq!(history.latest().unwrap().adapter_guid, g2);

        // 同一 GUID の再登録で先頭（最新）へ昇格し、別アダプタ履歴は保持される
        history.upsert(s1_new.clone());
        assert_eq!(history.len(), 2);
        assert_eq!(history.latest().unwrap(), &s1_new);
        assert_eq!(history.find_by_adapter(&g2.to_ascii_lowercase()), Some(&s2));

        let serialized = history.serialize();
        let parsed = SnapshotHistory::parse(&serialized);
        assert_eq!(parsed, history);

        // 旧単一 [Snapshot] 形式の後方互換読込
        let legacy_ini = SnapshotStore::serialize(&s2);
        let legacy_parsed = SnapshotHistory::parse(&legacy_ini);
        assert_eq!(legacy_parsed.records, vec![s2.clone()]);

        // 破損セクション混在時でも健全セクションを保護
        let mixed = format!(
            "[Snapshot.BAD]\r\nadapter_guid=not-a-guid\r\n\r\n[Snapshot.{g1}]\r\nadapter_guid={g1}\r\nadapter_name=有線LAN\r\ncaptured_at=2026-12-18 12:00:00\r\nv4_dhcp=true\r\nv4_dns_auto=true\r\nv6_router_discovery=true\r\nv6_dns_auto=true\r\n"
        );
        let mixed_parsed = SnapshotHistory::parse(&mixed);
        assert_eq!(mixed_parsed.records, vec![s1_new.clone()]);

        // resolve_for_restore の分岐検証
        assert_eq!(
            history.resolve_for_restore(Some(g2)),
            Some(RestoreSnapshotChoice::MatchedAdapter(s2))
        );
        assert_eq!(
            history.resolve_for_restore(Some("{33333333-3333-3333-3333-333333333333}")),
            Some(RestoreSnapshotChoice::FallbackLatest(s1_new))
        );
        assert_eq!(SnapshotHistory::default().resolve_for_restore(None), None);
    }
}
