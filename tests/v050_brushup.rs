//! v0.5.0 ブラッシュアップ（Phase 1〜3）のコア領域結合テスト。

use std::cell::RefCell;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;

use netprofile_lib::cli::{
    CliApplyArgs, CliLaunchMode, format_cli_apply_command, parse_cli_args, resolve_cli_adapter,
    resolve_cli_profile, sanitize_shortcut_filename,
};
use netprofile_lib::config::{RestoreSnapshotChoice, SnapshotHistory, SnapshotStore};
use netprofile_lib::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkAdapterInfo, NetworkProfile,
    SnapshotRecord,
};
use netprofile_lib::net::applier::{format_apply_diff_preview, restore_snapshot};
use netprofile_lib::net::{NetError, NetworkBackend};

const GUID_LAN: &str = "{11111111-1111-1111-1111-111111111111}";
const GUID_WIFI: &str = "{22222222-2222-2222-2222-222222222222}";
const GUID_USB: &str = "{33333333-3333-3333-3333-333333333333}";

struct MockRestoreBackend {
    adapters: Vec<NetworkAdapterInfo>,
    commands: RefCell<Vec<Vec<String>>>,
}

impl NetworkBackend for MockRestoreBackend {
    fn list_adapters(&self, _include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
        Ok(self.adapters.clone())
    }

    fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
        self.commands.borrow_mut().push(args.to_vec());
        Ok(String::new())
    }
}

fn sample_adapter(guid: &str, idx: u32, name: &str, oper_up: bool) -> NetworkAdapterInfo {
    NetworkAdapterInfo {
        interface_index: idx,
        ipv6_interface_index: idx,
        adapter_guid: guid.to_string(),
        friendly_name: name.to_string(),
        oper_up,
        ipv4_dhcp_enabled: true,
        ipv4_addresses: vec![(Ipv4Addr::new(192, 168, 1, idx as u8 + 10), 24)],
        ipv4_gateways: vec![Ipv4Addr::new(192, 168, 1, 1)],
        ipv4_dns_servers: vec![Ipv4Addr::new(192, 168, 1, 1)],
        ipv4_static_dns_configured: Some(false),
        ipv6_static_dns_configured: Some(false),
        ..Default::default()
    }
}

#[test]
fn test_snapshot_history_file_persistence_legacy_compat_and_restore() {
    let dir = std::env::temp_dir().join(format!("netprofile_v050_snap_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("last_snapshot.ini");

    let snap_lan = SnapshotRecord {
        adapter_guid: GUID_LAN.to_string(),
        adapter_name: "有線LAN".to_string(),
        captured_at: "2026-12-19 10:00:00".to_string(),
        v4_dhcp: true,
        v4_dns_auto: true,
        v6_router_discovery: Some(true),
        v6_dns_auto: true,
        ..Default::default()
    };
    let snap_wifi = SnapshotRecord {
        adapter_guid: GUID_WIFI.to_string(),
        adapter_name: "Wi-Fi".to_string(),
        captured_at: "2026-12-19 11:00:00".to_string(),
        v4_dhcp: false,
        v4_addresses: vec![(
            Ipv4Addr::new(10, 10, 0, 50),
            Ipv4Addr::new(255, 255, 255, 0),
        )],
        v4_gateways: vec![Ipv4Addr::new(10, 10, 0, 1)],
        v4_dns_auto: false,
        v4_dns: vec![Ipv4Addr::new(1, 1, 1, 1)],
        v6_router_discovery: Some(true),
        v6_dns_auto: true,
        ..Default::default()
    };

    // 旧単一形式からの読み込み互換
    SnapshotStore::save_to_path(&snap_lan, &path).unwrap();
    let mut loaded = SnapshotHistory::load_from_path(&path);
    assert_eq!(loaded.records, vec![snap_lan.clone()]);

    // 別アダプタを追加保存しても旧アダプタの履歴が消えない
    loaded.upsert(snap_wifi.clone());
    loaded.save_to_path(&path).unwrap();
    let reloaded = SnapshotHistory::load_from_path(&path);
    assert_eq!(reloaded.len(), 2);

    // 選択アダプタ一致優先／未一致は全体最新へフォールバック
    let matched = reloaded.resolve_for_restore(Some(GUID_LAN)).unwrap();
    assert_eq!(matched, RestoreSnapshotChoice::MatchedAdapter(snap_lan));

    let fallback = reloaded.resolve_for_restore(Some(GUID_USB)).unwrap();
    let RestoreSnapshotChoice::FallbackLatest(fb_snap) = fallback else {
        panic!("expected FallbackLatest");
    };
    assert_eq!(fb_snap, snap_wifi);

    let backend = MockRestoreBackend {
        adapters: vec![sample_adapter(GUID_WIFI, 21, "Wi-Fi", true)],
        commands: RefCell::new(Vec::new()),
    };
    let rep = restore_snapshot(&backend, &fb_snap, |_| {});
    assert!(rep.success);
    assert!(
        backend
            .commands
            .borrow()
            .iter()
            .any(|c| c.join(" ").contains("address=10.10.0.50"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_diff_preview_cli_resolution_and_filter_integration() {
    let lan = sample_adapter(GUID_LAN, 10, "有線LAN", false);
    let wifi = sample_adapter(GUID_WIFI, 20, "Wi-Fi", true);
    let adapters = vec![lan.clone(), wifi.clone()];

    let prof_office = NetworkProfile {
        id: "office_lan".into(),
        name: "職場/保守:LAN".into(),
        preferred_adapter_guid: Some(GUID_LAN.into()),
        memo: "客先向け固定設定".into(),
        ipv4: Ipv4Profile {
            ip_mode: Ipv4Mode::Static,
            address: Some(Ipv4Addr::new(172, 16, 0, 50)),
            subnet_mask: Some(Ipv4Addr::new(255, 255, 0, 0)),
            gateway: Some(Ipv4Addr::new(172, 16, 0, 1)),
            dns_mode: DnsMode::Manual,
            primary_dns: Some(Ipv4Addr::new(9, 9, 9, 9)),
            secondary_dns: None,
        },
        ipv6: Ipv6Profile {
            ip_mode: Ipv6Mode::Static,
            address: Some("fd00:50::10".parse().unwrap()),
            prefix_length: Some(64),
            gateway: None,
            dns_mode: DnsMode::Unchanged,
            ..Default::default()
        },
    };
    let prof_home = NetworkProfile {
        id: "home_dhcp".into(),
        name: "自宅".into(),
        preferred_adapter_guid: None,
        memo: "DHCP自動".into(),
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
    };
    let profiles = vec![prof_office.clone(), prof_home.clone()];

    // 1. 適用前差分プレビュー
    let preview = format_apply_diff_preview(&lan, &prof_office);
    assert!(preview.contains("固定 172.16.0.50/16 (GW: 172.16.0.1)"));
    assert!(preview.contains("ルーター探索 (RA) を無効化します"));
    assert!(preview.contains("オフライン反映します"));

    // 2. CLI パース・対象解決・コマンド／ショートカット生成
    let mode = parse_cli_args(&[
        "--apply".into(),
        "office_lan".into(),
        "--adapter".into(),
        "有線LAN".into(),
        "--yes".into(),
    ])
    .unwrap();
    assert_eq!(
        mode,
        CliLaunchMode::Apply(CliApplyArgs {
            profile_query: "office_lan".into(),
            adapter_query: Some("有線LAN".into()),
            yes: true,
            notify: false,
        })
    );
    let resolved_p = resolve_cli_profile(&profiles, "職場/保守:LAN").unwrap();
    assert_eq!(resolved_p.id, "office_lan");
    let resolved_a = resolve_cli_adapter(resolved_p, Some("有線LAN"), &adapters, None).unwrap();
    assert_eq!(resolved_a.adapter_guid, GUID_LAN);
    assert_eq!(
        format_cli_apply_command(Path::new(r"C:\NP\netprofile.exe"), resolved_p, Some(&wifi)),
        r"C:\NP\netprofile.exe --apply office_lan --yes"
    );
    assert_eq!(
        sanitize_shortcut_filename(&resolved_p.name),
        "NetProfile - 職場_保守_LAN.lnk"
    );

    // 3. 絞り込み一致
    assert!(prof_office.matches_filter("172.16.0.50 有線lan", Some("有線LAN")));
    assert!(prof_office.matches_filter("9.9.9.9 fd00:50", None));
    assert!(!prof_home.matches_filter("172.16.0.50", Some("Wi-Fi")));
}
