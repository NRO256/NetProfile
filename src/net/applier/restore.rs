//! マルチホーム対応スナップショットのスコープ限定復元ロジック。

use crate::model::{ApplyReport, ApplyStepProgress, NetworkAdapterInfo, SnapshotRecord};
use crate::net::{NetworkBackend, netsh};
use crate::validation::validate_adapter_guid;

use super::{
    RestoreScope, apply_ipv4_static_primary, clear_existing_ipv6_state, failure_report,
    resolve_adapter, resolve_if6_index,
};

/// マルチホーム対応スナップショットからアダプタ状態を復元する。
pub fn restore_snapshot<B, F>(backend: &B, snap: &SnapshotRecord, on_progress: F) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    restore_snapshot_scoped(backend, snap, RestoreScope::all(), on_progress)
}

pub(super) fn restore_snapshot_scoped<B, F>(
    backend: &B,
    snap: &SnapshotRecord,
    scope: RestoreScope,
    mut on_progress: F,
) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    if let Err(e) = validate_adapter_guid(&snap.adapter_guid) {
        return failure_report(
            format!("スナップショットのアダプタ GUID が不正です: {e}"),
            e.message,
        );
    }

    on_progress(ApplyStepProgress {
        step_index: 1,
        total_steps: 3,
        message: "復元対象アダプタを特定しています...".to_string(),
    });
    let adapters = match backend.list_adapters(true) {
        Ok(list) => list,
        Err(e) => {
            return failure_report(format!("アダプタ取得に失敗しました: {e}"), e.message);
        }
    };
    let adapter = match resolve_adapter(&adapters, &snap.adapter_guid) {
        Ok(a) => a.clone(),
        Err(e) => {
            return failure_report(e.message.clone(), e.message);
        }
    };

    let if4 = adapter.interface_index;
    let if6 = resolve_if6_index(&adapter);
    let mut details = Vec::new();
    let mut all_ok = true;

    on_progress(ApplyStepProgress {
        step_index: 2,
        total_steps: 3,
        message: "直前の IPv4 / IPv6 設定を復元しています...".to_string(),
    });

    if scope.v4_ip && !restore_ipv4_ip(backend, if4, snap, &mut details) {
        all_ok = false;
    }
    if scope.v4_dns && !restore_ipv4_dns(backend, if4, snap, &mut details) {
        all_ok = false;
    }
    if scope.v6_ip && !restore_ipv6_ip(backend, if6, &adapter, snap, &mut details) {
        all_ok = false;
    }
    if scope.v6_dns && !restore_ipv6_dns(backend, if6, snap, &mut details) {
        all_ok = false;
    }

    on_progress(ApplyStepProgress {
        step_index: 3,
        total_steps: 3,
        message: "復元処理が完了しました。".to_string(),
    });

    ApplyReport {
        success: all_ok,
        rolled_back: false,
        summary: if all_ok {
            format!("{} を直前の状態へ復元しました。", adapter.friendly_name)
        } else {
            format!(
                "{} の復元に一部失敗しました。詳細を確認してください。",
                adapter.friendly_name
            )
        },
        details,
        snapshot_ini: None,
    }
}

fn restore_ipv4_ip<B: NetworkBackend>(
    backend: &B,
    if4: u32,
    snap: &SnapshotRecord,
    details: &mut Vec<String>,
) -> bool {
    let mut all_ok = true;
    if snap.v4_dhcp {
        match backend.run_netsh(&netsh::args_v4_dhcp(if4)) {
            Ok(_) => {}
            Err(e) if netsh::is_dhcp_already_enabled_error(&e.message) => {
                details.push("IPv4 はすでに DHCP 自動取得です。".to_string());
            }
            Err(e) => {
                details.push(format!("IPv4 DHCP 復元失敗: {e}"));
                all_ok = false;
            }
        }
    } else if let Some((first_ip, first_mask)) = snap.v4_addresses.first().copied() {
        let gw = snap.v4_gateways.first().copied();
        if let Err(e) = apply_ipv4_static_primary(backend, if4, first_ip, first_mask, gw) {
            details.push(format!("IPv4 固定復元失敗: {e}"));
            all_ok = false;
        }
        for (extra_ip, extra_mask) in snap.v4_addresses.iter().skip(1) {
            if let Err(e) =
                backend.run_netsh(&netsh::args_v4_add_address(if4, *extra_ip, *extra_mask))
            {
                details.push(format!("IPv4 追加アドレス復元失敗 ({extra_ip}): {e}"));
                all_ok = false;
            }
        }
        for (idx, extra_gw) in snap.v4_gateways.iter().skip(1).enumerate() {
            if let Err(e) = backend.run_netsh(&netsh::args_v4_add_gateway(
                if4,
                *extra_gw,
                (idx + 2) as u32,
            )) {
                details.push(format!("IPv4 追加ゲートウェイ復元失敗 ({extra_gw}): {e}"));
                all_ok = false;
            }
        }
    }
    all_ok
}

fn restore_ipv4_dns<B: NetworkBackend>(
    backend: &B,
    if4: u32,
    snap: &SnapshotRecord,
    details: &mut Vec<String>,
) -> bool {
    let mut all_ok = true;
    if snap.v4_dns_auto || (snap.v4_dhcp && snap.v4_dns.is_empty()) {
        if let Err(e) = backend.run_netsh(&netsh::args_v4_dns_auto(if4)) {
            details.push(format!("IPv4 DNS 自動復元失敗: {e}"));
            all_ok = false;
        }
    } else if let Some(first_dns) = snap.v4_dns.first().copied() {
        if let Err(e) = backend.run_netsh(&netsh::args_v4_dns_primary(if4, first_dns)) {
            details.push(format!("IPv4 DNS 復元失敗: {e}"));
            all_ok = false;
        }
        for (idx, dns) in snap.v4_dns.iter().skip(1).enumerate() {
            if let Err(e) = backend.run_netsh(&netsh::args_v4_dns_add(if4, *dns, (idx + 2) as u32))
            {
                details.push(format!("IPv4 代替 DNS 復元失敗 ({dns}): {e}"));
                all_ok = false;
            }
        }
    }
    all_ok
}

fn restore_ipv6_ip<B: NetworkBackend>(
    backend: &B,
    if6: u32,
    adapter: &NetworkAdapterInfo,
    snap: &SnapshotRecord,
    details: &mut Vec<String>,
) -> bool {
    let mut all_ok = true;
    clear_existing_ipv6_state(backend, if6, adapter);
    match snap.v6_router_discovery {
        Some(true) => {
            if let Err(e) = backend.run_netsh(&netsh::args_v6_router_discovery(if6, true)) {
                details.push(format!("IPv6 ルーター探索有効化復元失敗: {e}"));
                all_ok = false;
            }
        }
        Some(false) => {
            if let Err(e) = backend.run_netsh(&netsh::args_v6_router_discovery(if6, false)) {
                details.push(format!("IPv6 ルーター探索無効化復元失敗: {e}"));
                all_ok = false;
            }
            if !restore_ipv6_static_entries(backend, if6, snap, details) {
                all_ok = false;
            }
        }
        None => {
            if snap.v6_addresses.is_empty() {
                if let Err(e) = backend.run_netsh(&netsh::args_v6_router_discovery(if6, true)) {
                    details.push(format!("IPv6 ルーター探索有効化復元失敗: {e}"));
                    all_ok = false;
                }
            } else {
                details.push(
                    "IPv6 ルーター探索状態が未取得だったため routerdiscovery の無効化を省略しました。"
                        .to_string(),
                );
                if !restore_ipv6_static_entries(backend, if6, snap, details) {
                    all_ok = false;
                }
            }
        }
    }
    all_ok
}

fn restore_ipv6_static_entries<B: NetworkBackend>(
    backend: &B,
    if6: u32,
    snap: &SnapshotRecord,
    details: &mut Vec<String>,
) -> bool {
    let mut all_ok = true;
    for (ip, pref) in &snap.v6_addresses {
        if let Err(e) = backend.run_netsh(&netsh::args_v6_add_address(if6, *ip, *pref)) {
            details.push(format!("IPv6 復元失敗 ({ip}/{pref}): {e}"));
            all_ok = false;
        }
    }
    for gw in &snap.v6_gateways {
        if let Err(e) = backend.run_netsh(&netsh::args_v6_add_default_route(if6, *gw)) {
            details.push(format!("IPv6 デフォルトルート復元失敗 ({gw}): {e}"));
            all_ok = false;
        }
    }
    all_ok
}

fn restore_ipv6_dns<B: NetworkBackend>(
    backend: &B,
    if6: u32,
    snap: &SnapshotRecord,
    details: &mut Vec<String>,
) -> bool {
    let mut all_ok = true;
    if snap.v6_dns_auto || snap.v6_dns.is_empty() {
        if let Err(e) = backend.run_netsh(&netsh::args_v6_dns_auto(if6)) {
            details.push(format!("IPv6 DNS 自動復元失敗: {e}"));
            all_ok = false;
        }
    } else if let Some(d1) = snap.v6_dns.first().copied() {
        if let Err(e) = backend.run_netsh(&netsh::args_v6_dns_primary(if6, d1)) {
            details.push(format!("IPv6 優先 DNS 復元失敗 ({d1}): {e}"));
            all_ok = false;
        }
        for (idx, dns) in snap.v6_dns.iter().skip(1).enumerate() {
            if let Err(e) = backend.run_netsh(&netsh::args_v6_dns_add(if6, *dns, (idx + 2) as u32))
            {
                details.push(format!("IPv6 代替 DNS 復元失敗 ({dns}): {e}"));
                all_ok = false;
            }
        }
    }
    all_ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::applier::test_support::{MockBackend, mock_adapter};
    use std::cell::RefCell;

    #[test]
    fn test_restore_snapshot_preserves_slaac_when_router_discovery_enabled() {
        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: None,
            commands: RefCell::new(Vec::new()),
        };
        let snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            adapter_name: "イーサネット".into(),
            captured_at: "unix:100".into(),
            v4_dhcp: true,
            v4_addresses: vec![],
            v4_gateways: vec![],
            v4_dns_auto: true,
            v4_dns: vec![],
            v6_router_discovery: Some(true),
            v6_addresses: vec![("2001:db8::10".parse().unwrap(), 64)],
            v6_gateways: vec!["fe80::1".parse().unwrap()],
            v6_dns_auto: true,
            v6_dns: vec![],
        };
        let report = restore_snapshot(&backend, &snap, |_| {});
        assert!(report.success);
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
        assert!(!cmds.iter().any(|c| {
            c.join(" ")
                .contains("add address interface=12 address=2001:db8::10/64")
        }));
    }

    #[test]
    fn test_restore_snapshot_propagates_ipv6_and_dns_errors() {
        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: Some("ipv6 set dnsservers".to_string()),
            commands: RefCell::new(Vec::new()),
        };
        let snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            adapter_name: "イーサネット".into(),
            captured_at: "unix:100".into(),
            v4_dhcp: true,
            v4_addresses: vec![],
            v4_gateways: vec![],
            v4_dns_auto: true,
            v4_dns: vec![],
            v6_router_discovery: Some(true),
            v6_addresses: vec![],
            v6_gateways: vec![],
            v6_dns_auto: false,
            v6_dns: vec!["2606:4700:4700::1111".parse().unwrap()],
        };
        let report = restore_snapshot(&backend, &snap, |_| {});
        assert!(!report.success);
        assert!(
            report
                .details
                .iter()
                .any(|d| d.contains("IPv6 優先 DNS 復元失敗"))
        );
    }

    #[test]
    fn test_restore_ipv4_gateway_none_fallback_and_multi_gateway() {
        use std::net::Ipv4Addr;

        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: Some("gateway=none".to_string()),
            commands: RefCell::new(Vec::new()),
        };
        let snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            adapter_name: "イーサネット".into(),
            captured_at: "2026-12-07 09:30:00".into(),
            v4_dhcp: false,
            v4_addresses: vec![(
                Ipv4Addr::new(192, 168, 10, 50),
                Ipv4Addr::new(255, 255, 255, 0),
            )],
            v4_gateways: vec![],
            v4_dns_auto: true,
            v4_dns: vec![Ipv4Addr::new(192, 168, 10, 1)],
            v6_router_discovery: Some(true),
            v6_addresses: vec![],
            v6_gateways: vec![],
            v6_dns_auto: true,
            v6_dns: vec!["fe80::1".parse().unwrap()],
        };
        let report = restore_snapshot(&backend, &snap, |_| {});
        assert!(report.success);
        let cmds = backend.commands.borrow();
        assert!(cmds.iter().any(|c| {
            let s = c.join(" ");
            s.contains("address=192.168.10.50") && !s.contains("gateway=")
        }));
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
        drop(cmds);

        let backend_multi = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: None,
            commands: RefCell::new(Vec::new()),
        };
        let multi_gw_snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            adapter_name: "イーサネット".into(),
            captured_at: "2026-12-07 09:30:00".into(),
            v4_dhcp: false,
            v4_addresses: vec![(
                Ipv4Addr::new(192, 168, 10, 50),
                Ipv4Addr::new(255, 255, 255, 0),
            )],
            v4_gateways: vec![
                Ipv4Addr::new(192, 168, 10, 1),
                Ipv4Addr::new(192, 168, 10, 2),
            ],
            v4_dns_auto: false,
            v4_dns: vec![],
            v6_router_discovery: Some(true),
            v6_addresses: vec![],
            v6_gateways: vec![],
            v6_dns_auto: true,
            v6_dns: vec![],
        };
        let report2 = restore_snapshot(&backend_multi, &multi_gw_snap, |_| {});
        assert!(report2.success);
        let cmds2 = backend_multi.commands.borrow();
        assert!(cmds2.iter().any(|c| {
            c.join(" ")
                .contains("ipv4 add address name=12 gateway=192.168.10.2 gwmetric=2")
        }));
    }

    #[test]
    fn test_restore_ipv4_dhcp_allows_already_enabled_error() {
        struct DhcpAlreadyBackend;

        impl NetworkBackend for DhcpAlreadyBackend {
            fn list_adapters(
                &self,
                _include_all: bool,
            ) -> Result<Vec<NetworkAdapterInfo>, crate::net::NetError> {
                Ok(vec![mock_adapter()])
            }

            fn run_netsh(&self, args: &[String]) -> Result<String, crate::net::NetError> {
                if args.join(" ").contains("ipv4 set address")
                    && args.iter().any(|a| a == "source=dhcp")
                {
                    return Err(crate::net::NetError::new(
                        "DHCP は既にこのインターフェイスで有効になっています。",
                    ));
                }
                Ok(String::new())
            }
        }

        let snap = SnapshotRecord {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            adapter_name: "イーサネット".into(),
            captured_at: "2026-12-27 09:00:00".into(),
            v4_dhcp: true,
            v4_addresses: vec![],
            v4_gateways: vec![],
            v4_dns_auto: true,
            v4_dns: vec![],
            v6_router_discovery: Some(true),
            v6_addresses: vec![],
            v6_gateways: vec![],
            v6_dns_auto: true,
            v6_dns: vec![],
        };
        let report = restore_snapshot(&DhcpAlreadyBackend, &snap, |_| {});
        assert!(report.success);
        assert!(
            report
                .details
                .iter()
                .any(|d| d.contains("IPv4 はすでに DHCP 自動取得です。"))
        );
    }
}
