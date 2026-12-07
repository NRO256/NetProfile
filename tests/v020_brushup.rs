//! v0.2.0 ブラッシュアップ（Phase 1〜4）のコア領域結合・回帰テスト。

use std::cell::{Cell, RefCell};
use std::net::{Ipv4Addr, Ipv6Addr};

use netprofile_lib::config::{ProfileStore, SnapshotStore, profile_from_adapter};
use netprofile_lib::model::{DnsMode, Ipv4Mode, Ipv6Mode, NetworkAdapterInfo, SnapshotRecord};
use netprofile_lib::net::applier::{apply_profile, restore_snapshot};
use netprofile_lib::net::ipc::{WorkerCommand, decode_worker_args, encode_restore_args};
use netprofile_lib::net::{NetError, NetworkBackend, snapshot_from_adapter};
use netprofile_lib::validation::{is_all_unchanged, validate_profile};

const TEST_GUID: &str = "{12345678-1234-1234-1234-123456789ABC}";

struct IntegrationBackend {
    adapters_seq: Vec<NetworkAdapterInfo>,
    calls: Cell<usize>,
    fail_on_contains: Option<String>,
    commands: RefCell<Vec<Vec<String>>>,
}

impl IntegrationBackend {
    fn new(adapter: NetworkAdapterInfo) -> Self {
        Self {
            adapters_seq: vec![adapter],
            calls: Cell::new(0),
            fail_on_contains: None,
            commands: RefCell::new(Vec::new()),
        }
    }
}

impl NetworkBackend for IntegrationBackend {
    fn list_adapters(&self, _include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
        let idx = self.calls.get().min(self.adapters_seq.len() - 1);
        self.calls.set(self.calls.get() + 1);
        Ok(vec![self.adapters_seq[idx].clone()])
    }

    fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
        self.commands.borrow_mut().push(args.to_vec());
        let joined = args.join(" ");
        if let Some(needle) = &self.fail_on_contains
            && joined.contains(needle)
        {
            return Err(NetError::new(format!("mock failure: {needle}")));
        }
        Ok(String::new())
    }
}

#[test]
fn test_dhcp_auto_dns_snapshot_roundtrip_and_restore() {
    let adapter = NetworkAdapterInfo {
        interface_index: 12,
        ipv6_interface_index: 12,
        adapter_guid: TEST_GUID.to_string(),
        friendly_name: "イーサネット".to_string(),
        oper_up: true,
        ipv4_dhcp_enabled: true,
        ipv4_dns_servers: vec![Ipv4Addr::new(192, 168, 1, 1)],
        ipv4_static_dns_configured: Some(false),
        ipv6_dns_servers: vec!["fe80::1".parse::<Ipv6Addr>().unwrap()],
        ipv6_static_dns_configured: Some(false),
        ..Default::default()
    };

    let snap = snapshot_from_adapter(&adapter, "2026-12-07 09:30:00".to_string());
    assert!(snap.v4_dns_auto);
    assert!(snap.v6_dns_auto);

    let ini = SnapshotStore::serialize(&snap);
    let parsed = SnapshotStore::parse(&ini).expect("snapshot should roundtrip");
    assert!(parsed.v4_dns_auto);
    assert!(parsed.v6_dns_auto);

    let backend = IntegrationBackend::new(adapter);
    let report = restore_snapshot(&backend, &parsed, |_| {});
    assert!(report.success);

    let cmds = backend.commands.borrow();
    assert!(cmds.iter().any(|c| {
        c.join(" ")
            .contains("ipv4 set dnsservers name=12 source=dhcp")
    }));
    assert!(cmds.iter().any(|c| {
        c.join(" ")
            .contains("ipv6 set dnsservers name=12 source=dhcp")
    }));
    assert!(
        !cmds
            .iter()
            .any(|c| c.join(" ").contains("dnsservers name=12 source=static"))
    );
}

#[test]
fn test_slaac_ipv6_and_dhcp_manual_dns_capture_and_apply() {
    let before = NetworkAdapterInfo {
        interface_index: 7,
        ipv6_interface_index: 7,
        adapter_guid: TEST_GUID.to_string(),
        friendly_name: "Wi-Fi".to_string(),
        oper_up: true,
        ipv4_dhcp_enabled: true,
        ipv4_dns_servers: vec![Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)],
        ipv4_static_dns_configured: Some(true),
        ipv6_addresses: vec![("2001:db8::50".parse().unwrap(), 64)],
        ipv6_has_manual_address: false,
        ipv6_dns_servers: vec!["2606:4700:4700::1111".parse().unwrap()],
        ipv6_static_dns_configured: Some(true),
        ..Default::default()
    };

    let captured = profile_from_adapter("slaac_p".into(), "SLAAC保持".into(), &before);
    assert_eq!(captured.ipv4.ip_mode, Ipv4Mode::Dhcp);
    assert_eq!(captured.ipv4.dns_mode, DnsMode::Manual);
    assert_eq!(captured.ipv4.primary_dns, Some(Ipv4Addr::new(1, 1, 1, 1)));
    assert_eq!(captured.ipv4.secondary_dns, Some(Ipv4Addr::new(8, 8, 8, 8)));
    assert_eq!(captured.ipv6.ip_mode, Ipv6Mode::Auto);
    assert_eq!(captured.ipv6.address, None);
    assert_eq!(captured.ipv6.dns_mode, DnsMode::Manual);

    let after = before.clone();
    let backend = IntegrationBackend {
        adapters_seq: vec![before, after],
        calls: Cell::new(0),
        fail_on_contains: None,
        commands: RefCell::new(Vec::new()),
    };

    let report = apply_profile(&backend, TEST_GUID, &captured, true, |_| {});
    assert!(report.success);
    assert!(
        report
            .details
            .iter()
            .any(|d| d.starts_with("適用後検証一致:")),
        "details: {:?}",
        report.details
    );

    let cmds = backend.commands.borrow();
    assert!(
        cmds.iter()
            .any(|c| c.join(" ").contains("routerdiscovery=enabled"))
    );
    assert!(
        !cmds
            .iter()
            .any(|c| c.join(" ").contains("routerdiscovery=disabled"))
    );
}

#[test]
fn test_restore_ipv4_gateway_none_fallback_and_multi_gw_via_cli_ipc() {
    let snap_gw_none = SnapshotRecord {
        adapter_guid: TEST_GUID.to_string(),
        adapter_name: "LAN".to_string(),
        captured_at: "2026-12-07 09:30:00".to_string(),
        v4_dhcp: false,
        v4_addresses: vec![(
            Ipv4Addr::new(192, 168, 20, 50),
            Ipv4Addr::new(255, 255, 255, 0),
        )],
        v4_gateways: vec![],
        v4_dns_auto: true,
        v4_dns: vec![],
        v6_router_discovery: Some(true),
        v6_addresses: vec![],
        v6_gateways: vec![],
        v6_dns_auto: true,
        v6_dns: vec![],
    };

    let args = encode_restore_args(&snap_gw_none, None);
    let decoded = decode_worker_args(&args).expect("restore args must decode");
    let WorkerCommand::Restore { snapshot, .. } = decoded else {
        panic!("expected Restore command");
    };

    let mut adapter = NetworkAdapterInfo {
        interface_index: 9,
        ipv6_interface_index: 9,
        adapter_guid: TEST_GUID.to_string(),
        friendly_name: "LAN".to_string(),
        oper_up: true,
        ..Default::default()
    };
    let mut backend = IntegrationBackend::new(adapter.clone());
    backend.fail_on_contains = Some("gateway=none".to_string());
    let rep = restore_snapshot(&backend, &snapshot, |_| {});
    assert!(rep.success);
    assert!(backend.commands.borrow().iter().any(|c| {
        let s = c.join(" ");
        s.contains("address=192.168.20.50") && !s.contains("gateway=")
    }));

    adapter.interface_index = 15;
    let multi_gw = SnapshotRecord {
        v4_gateways: vec![
            Ipv4Addr::new(192, 168, 20, 1),
            Ipv4Addr::new(192, 168, 20, 2),
        ],
        ..snap_gw_none
    };
    let backend2 = IntegrationBackend::new(adapter);
    let rep2 = restore_snapshot(&backend2, &multi_gw, |_| {});
    assert!(rep2.success);
    assert!(backend2.commands.borrow().iter().any(|c| {
        c.join(" ")
            .contains("ipv4 add address name=15 gateway=192.168.20.2 gwmetric=2")
    }));
}

#[test]
fn test_bom_ini_quarantine_and_gateway_validation() {
    let bom_ini = "\u{FEFF}[profile.good]\r\nname=正常\r\nv4_ip_mode=static\r\nv4_addr=10.1.0.50\r\nv4_mask=255.255.255.0\r\nv4_gw=10.1.0.1\r\nv4_dns_mode=manual\r\nv4_dns1=1.1.1.1\r\n\r\n[profile.broken]\r\nname=壊れたGW\r\nv4_ip_mode=static\r\nv4_addr=10.1.0.50\r\nv4_mask=255.255.255.0\r\nv4_gw=10.1.0.255\r\n\r\n[profile.empty]\r\nname=未変更\r\n";

    let (store, errs) = ProfileStore::parse_with_diagnostics(bom_ini);
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains("[profile.broken]"));
    assert_eq!(store.profiles.len(), 2);
    assert_eq!(store.profiles[0].id, "good");
    assert!(validate_profile(&store.profiles[0]).is_ok());
    assert!(!is_all_unchanged(&store.profiles[0]));
    assert!(is_all_unchanged(&store.profiles[1]));
}

#[test]
fn test_apply_report_snapshot_local_timestamp_and_summary() {
    let before = NetworkAdapterInfo {
        interface_index: 5,
        ipv6_interface_index: 5,
        adapter_guid: TEST_GUID.to_string(),
        friendly_name: "有線LAN".to_string(),
        oper_up: true,
        ipv4_dhcp_enabled: true,
        ipv4_static_dns_configured: Some(false),
        ipv6_static_dns_configured: Some(false),
        ..Default::default()
    };
    let mut after = before.clone();
    after.ipv4_dhcp_enabled = false;
    after.ipv4_addresses = vec![(Ipv4Addr::new(192, 168, 5, 10), 24)];
    after.ipv4_gateways = vec![Ipv4Addr::new(192, 168, 5, 1)];
    after.ipv4_dns_servers = vec![Ipv4Addr::new(1, 1, 1, 1)];

    let mut prof = netprofile_lib::model::NetworkProfile {
        id: "office".into(),
        name: "職場".into(),
        ..Default::default()
    };
    prof.ipv4.ip_mode = Ipv4Mode::Static;
    prof.ipv4.address = Some(Ipv4Addr::new(192, 168, 5, 10));
    prof.ipv4.subnet_mask = Some(Ipv4Addr::new(255, 255, 255, 0));
    prof.ipv4.gateway = Some(Ipv4Addr::new(192, 168, 5, 1));
    prof.ipv4.dns_mode = DnsMode::Manual;
    prof.ipv4.primary_dns = Some(Ipv4Addr::new(1, 1, 1, 1));

    let backend = IntegrationBackend {
        adapters_seq: vec![before, after],
        calls: Cell::new(0),
        fail_on_contains: None,
        commands: RefCell::new(Vec::new()),
    };
    let report = apply_profile(&backend, TEST_GUID, &prof, true, |_| {});
    assert!(report.success);
    let snap = SnapshotStore::parse(report.snapshot_ini.as_deref().unwrap()).unwrap();
    assert_eq!(snap.captured_at.len(), 19);
    assert_eq!(
        snap.format_summary(),
        "IPv4: DHCP / DNS:自動\nIPv6: 自動 / DNS:自動"
    );
}
