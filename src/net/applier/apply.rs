//! プロファイル適用および途中失敗時の自動ロールバック制御。

use crate::config::SnapshotStore;
use crate::model::{
    ApplyReport, ApplyStepProgress, DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile,
    NetworkAdapterInfo, NetworkProfile, SnapshotRecord,
};
use crate::net::{NetError, NetworkBackend, netsh, snapshot_from_adapter};
use crate::validation::{validate_adapter_guid, validate_profile};

use super::restore::restore_snapshot_scoped;
use super::verify::verify_applied_profile;
use super::{
    RestoreScope, apply_ipv4_static_primary, clear_existing_ipv6_state, failure_report,
    now_timestamp_string, resolve_adapter, resolve_if6_index,
};

struct RollbackContext<'a> {
    snapshot: &'a SnapshotRecord,
    snapshot_ini: Option<String>,
    auto_rollback: bool,
    scope: RestoreScope,
}

/// プロファイルを対象アダプタへ適用する。
/// `on_progress` はステップごとの進捗通知コールバック（名前付きパイプ送信等に使用）。
pub fn apply_profile<B, F>(
    backend: &B,
    adapter_guid: &str,
    profile: &NetworkProfile,
    auto_rollback: bool,
    mut on_progress: F,
) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    if let Err(e) = validate_adapter_guid(adapter_guid) {
        return failure_report(format!("アダプタ指定が不正です: {e}"), e.message);
    }
    if let Err(e) = validate_profile(profile) {
        return failure_report(format!("プロファイル設定が不正です: {e}"), e.message);
    }

    on_progress(ApplyStepProgress {
        step_index: 1,
        total_steps: 5,
        message: "対象アダプタの最新状態を確認しています...".to_string(),
    });

    let adapters = match backend.list_adapters(true) {
        Ok(list) => list,
        Err(e) => {
            return failure_report(format!("アダプタ一覧の取得に失敗しました: {e}"), e.message);
        }
    };
    let adapter = match resolve_adapter(&adapters, adapter_guid) {
        Ok(a) => a.clone(),
        Err(e) => {
            return failure_report(e.message.clone(), e.message);
        }
    };

    // ステップ 0: 適用前スナップショット取得（IPv6 ルーター探索状態も併せて取得）
    let mut snapshot = snapshot_from_adapter(&adapter, now_timestamp_string());
    let if4 = adapter.interface_index;
    let if6 = resolve_if6_index(&adapter);
    snapshot.v6_router_discovery = backend
        .run_netsh(&netsh::args_v6_show_interface(if6))
        .ok()
        .and_then(|out| netsh::parse_v6_router_discovery(&out));
    let snapshot_ini = Some(SnapshotStore::serialize(&snapshot));

    let mut details = Vec::new();

    // ステップ 1: IPv4 適用
    on_progress(ApplyStepProgress {
        step_index: 2,
        total_steps: 5,
        message: "IPv4 設定を適用しています...".to_string(),
    });
    if let Err(err) = apply_ipv4(backend, if4, &profile.ipv4, &mut details) {
        let ctx = RollbackContext {
            snapshot: &snapshot,
            snapshot_ini,
            auto_rollback,
            scope: RestoreScope {
                v4_ip: profile.ipv4.ip_mode != Ipv4Mode::Unchanged,
                v4_dns: profile.ipv4.dns_mode != DnsMode::Unchanged,
                v6_ip: false,
                v6_dns: false,
            },
        };
        return handle_apply_failure(backend, ctx, err, details, &mut on_progress);
    }

    // ステップ 2: IPv6 適用
    on_progress(ApplyStepProgress {
        step_index: 3,
        total_steps: 5,
        message: "IPv6 設定を適用しています...".to_string(),
    });
    if let Err(err) = apply_ipv6(backend, if6, &adapter, &profile.ipv6, &mut details) {
        let ctx = RollbackContext {
            snapshot: &snapshot,
            snapshot_ini,
            auto_rollback,
            scope: RestoreScope {
                v4_ip: profile.ipv4.ip_mode != Ipv4Mode::Unchanged,
                v4_dns: profile.ipv4.dns_mode != DnsMode::Unchanged,
                v6_ip: profile.ipv6.ip_mode != Ipv6Mode::Unchanged,
                v6_dns: profile.ipv6.dns_mode != DnsMode::Unchanged,
            },
        };
        return handle_apply_failure(backend, ctx, err, details, &mut on_progress);
    }

    // ステップ 3: 事後検証（OS 反映ラグ対策で警告時のみ最大2回・250ms間隔で再検証）
    on_progress(ApplyStepProgress {
        step_index: 4,
        total_steps: 5,
        message: "適用後のネットワーク状態を確認しています...".to_string(),
    });
    if let Some((after, warnings)) = verify_with_retry(
        backend,
        adapter_guid,
        profile,
        2,
        std::time::Duration::from_millis(250),
    ) {
        if warnings.is_empty() {
            if !after.oper_up {
                details.push(
                    "適用後検証一致: 未接続アダプタの OS 構成ストアへの反映を確認しました。"
                        .to_string(),
                );
            } else {
                details.push(format!(
                    "適用後検証一致: {} (IPv4 {}件, IPv6 {}件)",
                    after.friendly_name,
                    after.ipv4_addresses.len(),
                    after.ipv6_addresses.len()
                ));
            }
        } else {
            for w in warnings {
                details.push(format!("検証警告: {w}"));
            }
        }
    }

    on_progress(ApplyStepProgress {
        step_index: 5,
        total_steps: 5,
        message: "プロファイルの適用が完了しました。".to_string(),
    });

    ApplyReport {
        success: true,
        rolled_back: false,
        summary: format!(
            "プロファイル「{}」を {} へ適用しました。",
            profile.name, adapter.friendly_name
        ),
        details,
        snapshot_ini,
    }
}

fn verify_with_retry<B: NetworkBackend>(
    backend: &B,
    adapter_guid: &str,
    profile: &NetworkProfile,
    max_retries: usize,
    retry_delay: std::time::Duration,
) -> Option<(NetworkAdapterInfo, Vec<String>)> {
    let mut last_result = None;
    for attempt in 0..=max_retries {
        if attempt > 0 && !retry_delay.is_zero() {
            std::thread::sleep(retry_delay);
        }
        if let Ok(after_list) = backend.list_adapters(true)
            && let Ok(after) = resolve_adapter(&after_list, adapter_guid)
        {
            let warnings = verify_applied_profile(after, profile);
            if warnings.is_empty() {
                return Some((after.clone(), warnings));
            }
            last_result = Some((after.clone(), warnings));
        }
    }
    last_result
}

fn handle_apply_failure<B, F>(
    backend: &B,
    ctx: RollbackContext<'_>,
    err: NetError,
    mut details: Vec<String>,
    on_progress: &mut F,
) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    details.push(format!("エラー: {}", err.message));
    if !ctx.auto_rollback {
        return ApplyReport {
            success: false,
            rolled_back: false,
            summary: format!("適用に失敗しました: {}", err.message),
            details,
            snapshot_ini: ctx.snapshot_ini,
        };
    }

    on_progress(ApplyStepProgress {
        step_index: 4,
        total_steps: 5,
        message: "適用に失敗したため、直前の状態へ自動ロールバックしています...".to_string(),
    });
    let rb = restore_snapshot_scoped(backend, ctx.snapshot, ctx.scope, |_| {});
    let rolled_back = rb.success;
    details.extend(rb.details);
    let summary = if rolled_back {
        format!(
            "適用に失敗したため直前の設定へ自動ロールバックしました。原因: {}",
            err.message
        )
    } else {
        format!(
            "適用に失敗し、自動ロールバックも一部失敗しました。原因: {}",
            err.message
        )
    };
    ApplyReport {
        success: false,
        rolled_back,
        summary,
        details,
        snapshot_ini: ctx.snapshot_ini,
    }
}

fn apply_ipv4<B: NetworkBackend>(
    backend: &B,
    if4: u32,
    v4: &Ipv4Profile,
    details: &mut Vec<String>,
) -> Result<(), NetError> {
    match v4.ip_mode {
        Ipv4Mode::Unchanged => {}
        Ipv4Mode::Dhcp => match backend.run_netsh(&netsh::args_v4_dhcp(if4)) {
            Ok(_) => details.push("IPv4 を DHCP 自動取得へ設定しました。".to_string()),
            Err(e) if netsh::is_dhcp_already_enabled_error(&e.message) => {
                details.push("IPv4 はすでに DHCP 自動取得です。".to_string());
            }
            Err(e) => return Err(e),
        },
        Ipv4Mode::Static => {
            let ip = v4
                .address
                .ok_or_else(|| NetError::new("IPv4 アドレスが未指定です。"))?;
            let mask = v4
                .subnet_mask
                .ok_or_else(|| NetError::new("IPv4 サブネットマスクが未指定です。"))?;
            apply_ipv4_static_primary(backend, if4, ip, mask, v4.gateway)?;
            details.push(format!("IPv4 を固定設定 ({ip} / {mask}) へ変更しました。"));
        }
    }

    match v4.dns_mode {
        DnsMode::Unchanged => {}
        DnsMode::Auto => {
            backend.run_netsh(&netsh::args_v4_dns_auto(if4))?;
            details.push("IPv4 DNS を自動取得へ設定しました。".to_string());
        }
        DnsMode::Manual => {
            let d1 = v4
                .primary_dns
                .ok_or_else(|| NetError::new("IPv4 優先 DNS が未指定です。"))?;
            backend.run_netsh(&netsh::args_v4_dns_primary(if4, d1))?;
            if let Some(d2) = v4.secondary_dns {
                backend.run_netsh(&netsh::args_v4_dns_add(if4, d2, 2))?;
            }
            details.push("IPv4 DNS を手動設定へ変更しました。".to_string());
        }
    }
    Ok(())
}

fn apply_ipv6<B: NetworkBackend>(
    backend: &B,
    if6: u32,
    current_adapter: &NetworkAdapterInfo,
    v6: &Ipv6Profile,
    details: &mut Vec<String>,
) -> Result<(), NetError> {
    if v6.ip_mode != Ipv6Mode::Unchanged {
        // 既存の非リンクローカルユニキャストアドレスおよび既存デフォルトルートを削除して残留を防ぐ
        clear_existing_ipv6_state(backend, if6, current_adapter);
    }

    match v6.ip_mode {
        Ipv6Mode::Unchanged => {}
        Ipv6Mode::Auto => {
            backend.run_netsh(&netsh::args_v6_router_discovery(if6, true))?;
            details.push("IPv6 を自動取得 (routerdiscovery=enabled) へ設定しました。".to_string());
        }
        Ipv6Mode::Static => {
            let ip = v6
                .address
                .ok_or_else(|| NetError::new("IPv6 アドレスが未指定です。"))?;
            let prefix = v6
                .prefix_length
                .ok_or_else(|| NetError::new("IPv6 プレフィックス長が未指定です。"))?;
            backend.run_netsh(&netsh::args_v6_router_discovery(if6, false))?;
            backend.run_netsh(&netsh::args_v6_add_address(if6, ip, prefix))?;
            if let Some(gw) = v6.gateway {
                backend.run_netsh(&netsh::args_v6_add_default_route(if6, gw))?;
            }
            details.push(format!("IPv6 を固定設定 ({ip}/{prefix}) へ変更しました。"));
        }
    }

    match v6.dns_mode {
        DnsMode::Unchanged => {}
        DnsMode::Auto => {
            backend.run_netsh(&netsh::args_v6_dns_auto(if6))?;
            details.push("IPv6 DNS を自動取得へ設定しました。".to_string());
        }
        DnsMode::Manual => {
            let d1 = v6
                .primary_dns
                .ok_or_else(|| NetError::new("IPv6 優先 DNS が未指定です。"))?;
            backend.run_netsh(&netsh::args_v6_dns_primary(if6, d1))?;
            if let Some(d2) = v6.secondary_dns {
                backend.run_netsh(&netsh::args_v6_dns_add(if6, d2, 2))?;
            }
            details.push("IPv6 DNS を手動設定へ変更しました。".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ipv4Profile, Ipv6Profile};
    use crate::net::applier::test_support::{MockBackend, mock_adapter};
    use std::cell::RefCell;
    use std::net::Ipv4Addr;

    #[test]
    fn test_apply_profile_success_and_ipv6_routerdiscovery_disabled() {
        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: None,
            commands: RefCell::new(Vec::new()),
        };
        let profile = NetworkProfile {
            id: "office".into(),
            name: "職場".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(10, 1, 1, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: Some(Ipv4Addr::new(10, 1, 1, 1)),
                dns_mode: DnsMode::Manual,
                primary_dns: Some(Ipv4Addr::new(10, 1, 1, 2)),
                secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some("fd00:1::50".parse().unwrap()),
                prefix_length: Some(64),
                gateway: Some("fe80::1".parse().unwrap()),
                dns_mode: DnsMode::Manual,
                primary_dns: Some("2606:4700:4700::1111".parse().unwrap()),
                secondary_dns: None,
            },
        };

        let report = apply_profile(
            &backend,
            "{12345678-1234-1234-1234-123456789ABC}",
            &profile,
            true,
            |_| {},
        );
        assert!(report.success);
        assert!(!report.rolled_back);
        assert!(report.snapshot_ini.is_some());
        let cmds = backend.commands.borrow();
        assert!(
            cmds.iter()
                .any(|c| c.join(" ").contains("routerdiscovery=disabled"))
        );
        assert!(cmds.iter().any(|c| {
            c.join(" ")
                .contains("delete address interface=12 address=fd00::20")
        }));
        assert!(cmds.iter().any(|c| {
            c.join(" ")
                .contains("add address interface=12 address=fd00:1::50/64")
        }));
    }

    #[test]
    fn test_apply_profile_auto_rollback_on_midway_failure() {
        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: Some("fd00:9::9".to_string()),
            commands: RefCell::new(Vec::new()),
        };
        let profile = NetworkProfile {
            id: "bad_v6".into(),
            name: "テスト".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(192, 168, 50, 10)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: None,
                dns_mode: DnsMode::Unchanged,
                ..Default::default()
            },
            ipv6: Ipv6Profile {
                ip_mode: Ipv6Mode::Static,
                address: Some("fd00:9::9".parse().unwrap()),
                prefix_length: Some(64),
                gateway: None,
                dns_mode: DnsMode::Unchanged,
                ..Default::default()
            },
        };

        let report = apply_profile(
            &backend,
            "{12345678-1234-1234-1234-123456789ABC}",
            &profile,
            true,
            |_| {},
        );
        assert!(!report.success);
        assert!(report.rolled_back);
        // ロールバックで元の IPv4 DHCP が呼び直されていること
        let cmds = backend.commands.borrow();
        assert!(
            cmds.iter()
                .any(|c| c.join(" ").contains("ipv4 set address name=12 source=dhcp"))
        );
    }

    #[test]
    fn test_v4_only_failure_rollback_does_not_touch_ipv6() {
        let backend = MockBackend {
            adapters: vec![mock_adapter()],
            fail_on_contains: Some("set dnsservers name=12 source=static".to_string()),
            commands: RefCell::new(Vec::new()),
        };
        let profile = NetworkProfile {
            id: "v4_only".into(),
            name: "IPv4のみ".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(192, 168, 10, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: None,
                dns_mode: DnsMode::Manual,
                primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                secondary_dns: None,
            },
            ipv6: Ipv6Profile::default(),
        };
        let report = apply_profile(
            &backend,
            "{12345678-1234-1234-1234-123456789ABC}",
            &profile,
            true,
            |_| {},
        );
        assert!(!report.success);
        assert!(report.rolled_back);
        let cmds = backend.commands.borrow();
        assert!(
            !cmds.iter().any(|c| c.iter().any(
                |a| a == "ipv6" && c.iter().any(|x| x == "set" || x == "delete" || x == "add")
            ))
        );
    }

    #[test]
    fn test_verify_with_retry_recovers_after_transient_mismatch() {
        use std::cell::Cell;

        struct DelayedBackend {
            calls: Cell<usize>,
        }

        impl NetworkBackend for DelayedBackend {
            fn list_adapters(
                &self,
                _include_all: bool,
            ) -> Result<Vec<NetworkAdapterInfo>, NetError> {
                let n = self.calls.get() + 1;
                self.calls.set(n);
                let mut adapter = mock_adapter();
                if n >= 2 {
                    adapter.ipv4_dhcp_enabled = false;
                    adapter.ipv4_addresses = vec![(Ipv4Addr::new(10, 1, 1, 50), 24)];
                }
                Ok(vec![adapter])
            }

            fn run_netsh(&self, _args: &[String]) -> Result<String, NetError> {
                Ok(String::new())
            }
        }

        let backend = DelayedBackend {
            calls: Cell::new(0),
        };
        let profile = NetworkProfile {
            id: "delayed".into(),
            name: "遅延反映".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Static,
                address: Some(Ipv4Addr::new(10, 1, 1, 50)),
                subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                gateway: None,
                dns_mode: DnsMode::Unchanged,
                ..Default::default()
            },
            ipv6: Ipv6Profile::default(),
        };

        let (_, warnings) = verify_with_retry(
            &backend,
            "{12345678-1234-1234-1234-123456789ABC}",
            &profile,
            2,
            std::time::Duration::ZERO,
        )
        .unwrap();
        assert!(warnings.is_empty());
        assert_eq!(backend.calls.get(), 2);
    }

    #[test]
    fn test_apply_ipv4_dhcp_allows_already_enabled_error() {
        struct DhcpAlreadyEnabledBackend {
            err_msg: &'static str,
        }

        impl NetworkBackend for DhcpAlreadyEnabledBackend {
            fn list_adapters(
                &self,
                _include_all: bool,
            ) -> Result<Vec<NetworkAdapterInfo>, NetError> {
                Ok(vec![mock_adapter()])
            }

            fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
                if args.join(" ").contains("ipv4 set address")
                    && args.iter().any(|a| a == "source=dhcp")
                {
                    return Err(NetError::new(self.err_msg));
                }
                Ok(String::new())
            }
        }

        let profile = NetworkProfile {
            id: "home_dhcp".into(),
            name: "自宅 DHCP".into(),
            preferred_adapter_guid: None,
            memo: String::new(),
            ipv4: Ipv4Profile {
                ip_mode: Ipv4Mode::Dhcp,
                dns_mode: DnsMode::Auto,
                ..Default::default()
            },
            ipv6: Ipv6Profile::default(),
        };

        for msg in [
            "DHCP は既にこのインターフェイスで有効になっています。",
            "DHCP is already enabled on this interface.",
        ] {
            let backend = DhcpAlreadyEnabledBackend { err_msg: msg };
            let report = apply_profile(
                &backend,
                "{12345678-1234-1234-1234-123456789ABC}",
                &profile,
                true,
                |_| {},
            );
            assert!(report.success, "failed for message: {msg}");
            assert!(!report.rolled_back);
            assert!(
                report
                    .details
                    .iter()
                    .any(|d| d.contains("IPv4 はすでに DHCP 自動取得です。"))
            );
        }
    }
}
