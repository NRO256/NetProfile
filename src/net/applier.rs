//! ネットワーク設定適用エンジン（プロファイル適用・途中失敗時自動ロールバック・マルチホームスナップショット復元）。

use crate::config::SnapshotStore;
use crate::model::{
    ApplyReport, ApplyStepProgress, DnsMode, Ipv4Mode, Ipv6Mode, NetworkAdapterInfo,
    NetworkProfile, SnapshotRecord,
};
use crate::net::{NetError, NetworkBackend, netsh, snapshot_from_adapter};
use crate::validation::{validate_adapter_guid, validate_profile};

#[derive(Debug, Clone, Copy)]
struct RestoreScope {
    v4_ip: bool,
    v4_dns: bool,
    v6_ip: bool,
    v6_dns: bool,
}

impl RestoreScope {
    const fn all() -> Self {
        Self {
            v4_ip: true,
            v4_dns: true,
            v6_ip: true,
            v6_dns: true,
        }
    }
}

/// 適用後のアダプタ実測状態がプロファイル要求と整合しているか検証し、不一致項目を返す。
pub fn verify_applied_profile(after: &NetworkAdapterInfo, profile: &NetworkProfile) -> Vec<String> {
    let mut warnings = Vec::new();
    match profile.ipv4.ip_mode {
        Ipv4Mode::Unchanged => {}
        Ipv4Mode::Dhcp => {
            if !after.ipv4_dhcp_enabled {
                warnings.push("IPv4 DHCP が有効になっていません。".to_string());
            }
        }
        Ipv4Mode::Static => {
            if after.ipv4_dhcp_enabled {
                warnings.push("IPv4 DHCP が無効化されていません。".to_string());
            }
            if let Some(ip) = profile.ipv4.address
                && !after.ipv4_addresses.iter().any(|(a, _)| *a == ip)
            {
                warnings.push(format!("IPv4 アドレス ({ip}) が反映されていません。"));
            }
            if let Some(gw) = profile.ipv4.gateway
                && !after.ipv4_gateways.contains(&gw)
            {
                warnings.push(format!(
                    "IPv4 デフォルトゲートウェイ ({gw}) が反映されていません。"
                ));
            }
        }
    }
    if profile.ipv4.dns_mode == DnsMode::Manual
        && let Some(d1) = profile.ipv4.primary_dns
        && !after.ipv4_dns_servers.contains(&d1)
    {
        warnings.push(format!("IPv4 優先 DNS ({d1}) が反映されていません。"));
    }

    if profile.ipv6.ip_mode == Ipv6Mode::Static
        && after.oper_up
        && let Some(ip) = profile.ipv6.address
        && !after.ipv6_addresses.iter().any(|(a, _)| *a == ip)
    {
        warnings.push(format!("IPv6 アドレス ({ip}) が反映されていません。"));
    }
    if profile.ipv6.dns_mode == DnsMode::Manual
        && let Some(d1) = profile.ipv6.primary_dns
        && !after.ipv6_dns_servers.contains(&d1)
    {
        warnings.push(format!("IPv6 優先 DNS ({d1}) が反映されていません。"));
    }
    warnings
}

/// 指定 GUID に対応する最新アダプタ情報を再解決する。
fn resolve_adapter<'a>(
    adapters: &'a [NetworkAdapterInfo],
    guid: &str,
) -> Result<&'a NetworkAdapterInfo, NetError> {
    adapters
        .iter()
        .find(|a| a.adapter_guid.eq_ignore_ascii_case(guid))
        .ok_or_else(|| {
            NetError::new(format!(
                "対象アダプタ ({guid}) が見つかりません。アダプタが取り外されたか無効化されています。"
            ))
        })
}

/// 現在のローカル時刻を簡易文字列で取得する。
fn now_timestamp_string() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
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
        return ApplyReport {
            success: false,
            rolled_back: false,
            summary: format!("アダプタ指定が不正です: {e}"),
            details: vec![e.message],
            snapshot_ini: None,
        };
    }
    if let Err(e) = validate_profile(profile) {
        return ApplyReport {
            success: false,
            rolled_back: false,
            summary: format!("プロファイル設定が不正です: {e}"),
            details: vec![e.message],
            snapshot_ini: None,
        };
    }

    on_progress(ApplyStepProgress {
        step_index: 1,
        total_steps: 5,
        message: "対象アダプタの最新状態を確認しています...".to_string(),
    });

    let adapters = match backend.list_adapters(true) {
        Ok(list) => list,
        Err(e) => {
            return ApplyReport {
                success: false,
                rolled_back: false,
                summary: format!("アダプタ一覧の取得に失敗しました: {e}"),
                details: vec![e.message],
                snapshot_ini: None,
            };
        }
    };
    let adapter = match resolve_adapter(&adapters, adapter_guid) {
        Ok(a) => a.clone(),
        Err(e) => {
            return ApplyReport {
                success: false,
                rolled_back: false,
                summary: e.message.clone(),
                details: vec![e.message],
                snapshot_ini: None,
            };
        }
    };

    // ステップ 0: 適用前スナップショット取得（IPv6 ルーター探索状態も併せて取得）
    let mut snapshot = snapshot_from_adapter(&adapter, now_timestamp_string());
    let if4 = adapter.interface_index;
    let if6 = if adapter.ipv6_interface_index != 0 {
        adapter.ipv6_interface_index
    } else {
        adapter.interface_index
    };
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
        let scope = RestoreScope {
            v4_ip: profile.ipv4.ip_mode != Ipv4Mode::Unchanged,
            v4_dns: profile.ipv4.dns_mode != DnsMode::Unchanged,
            v6_ip: false,
            v6_dns: false,
        };
        return handle_apply_failure(
            backend,
            &snapshot,
            snapshot_ini,
            auto_rollback,
            scope,
            err,
            details,
            &mut on_progress,
        );
    }

    // ステップ 2: IPv6 適用
    on_progress(ApplyStepProgress {
        step_index: 3,
        total_steps: 5,
        message: "IPv6 設定を適用しています...".to_string(),
    });
    if let Err(err) = apply_ipv6(backend, if6, &adapter, &profile.ipv6, &mut details) {
        let scope = RestoreScope {
            v4_ip: profile.ipv4.ip_mode != Ipv4Mode::Unchanged,
            v4_dns: profile.ipv4.dns_mode != DnsMode::Unchanged,
            v6_ip: profile.ipv6.ip_mode != Ipv6Mode::Unchanged,
            v6_dns: profile.ipv6.dns_mode != DnsMode::Unchanged,
        };
        return handle_apply_failure(
            backend,
            &snapshot,
            snapshot_ini,
            auto_rollback,
            scope,
            err,
            details,
            &mut on_progress,
        );
    }

    // ステップ 3: 事後検証
    on_progress(ApplyStepProgress {
        step_index: 4,
        total_steps: 5,
        message: "適用後のネットワーク状態を確認しています...".to_string(),
    });
    if let Ok(after_list) = backend.list_adapters(true)
        && let Ok(after) = resolve_adapter(&after_list, adapter_guid)
    {
        let warnings = verify_applied_profile(after, profile);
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

#[allow(clippy::too_many_arguments)]
fn handle_apply_failure<B, F>(
    backend: &B,
    snapshot: &SnapshotRecord,
    snapshot_ini: Option<String>,
    auto_rollback: bool,
    scope: RestoreScope,
    err: NetError,
    mut details: Vec<String>,
    on_progress: &mut F,
) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    details.push(format!("エラー: {}", err.message));
    if !auto_rollback {
        return ApplyReport {
            success: false,
            rolled_back: false,
            summary: format!("適用に失敗しました: {}", err.message),
            details,
            snapshot_ini,
        };
    }

    on_progress(ApplyStepProgress {
        step_index: 4,
        total_steps: 5,
        message: "適用に失敗したため、直前の状態へ自動ロールバックしています...".to_string(),
    });
    let rb = restore_snapshot_scoped(backend, snapshot, scope, |_| {});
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
        snapshot_ini,
    }
}

fn apply_ipv4<B: NetworkBackend>(
    backend: &B,
    if4: u32,
    v4: &crate::model::Ipv4Profile,
    details: &mut Vec<String>,
) -> Result<(), NetError> {
    match v4.ip_mode {
        Ipv4Mode::Unchanged => {}
        Ipv4Mode::Dhcp => {
            backend.run_netsh(&netsh::args_v4_dhcp(if4))?;
            details.push("IPv4 を DHCP 自動取得へ設定しました。".to_string());
        }
        Ipv4Mode::Static => {
            let ip = v4
                .address
                .ok_or_else(|| NetError::new("IPv4 アドレスが未指定です。"))?;
            let mask = v4
                .subnet_mask
                .ok_or_else(|| NetError::new("IPv4 サブネットマスクが未指定です。"))?;
            if v4.gateway.is_some() {
                backend.run_netsh(&netsh::args_v4_static(if4, ip, mask, v4.gateway, false))?;
            } else {
                // gateway=none で失敗する既存状態に備え、フォールバック（gateway 省略）を試行する
                let primary = netsh::args_v4_static(if4, ip, mask, None, true);
                if let Err(first_err) = backend.run_netsh(&primary) {
                    let fallback = netsh::args_v4_static(if4, ip, mask, None, false);
                    backend.run_netsh(&fallback).map_err(|fb_err| {
                        NetError::new(format!(
                            "IPv4 静的設定（GWなし）に失敗しました: {first_err} / フォールバック: {fb_err}"
                        ))
                    })?;
                }
            }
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
    v6: &crate::model::Ipv6Profile,
    details: &mut Vec<String>,
) -> Result<(), NetError> {
    if v6.ip_mode != Ipv6Mode::Unchanged {
        // 既存の非リンクローカルユニキャストアドレスおよび既存デフォルトルートを削除して残留を防ぐ
        for (existing_ip, _) in &current_adapter.ipv6_addresses {
            let _ = backend.run_netsh(&netsh::args_v6_delete_address(if6, *existing_ip));
        }
        for existing_gw in &current_adapter.ipv6_gateways {
            let _ = backend.run_netsh(&netsh::args_v6_delete_default_route(
                if6,
                Some(*existing_gw),
            ));
        }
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

/// マルチホーム対応スナップショットからアダプタ状態を復元する。
pub fn restore_snapshot<B, F>(backend: &B, snap: &SnapshotRecord, on_progress: F) -> ApplyReport
where
    B: NetworkBackend,
    F: FnMut(ApplyStepProgress),
{
    restore_snapshot_scoped(backend, snap, RestoreScope::all(), on_progress)
}

fn restore_snapshot_scoped<B, F>(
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
        return ApplyReport {
            success: false,
            rolled_back: false,
            summary: format!("スナップショットのアダプタ GUID が不正です: {e}"),
            details: vec![e.message],
            snapshot_ini: None,
        };
    }

    on_progress(ApplyStepProgress {
        step_index: 1,
        total_steps: 3,
        message: "復元対象アダプタを特定しています...".to_string(),
    });
    let adapters = match backend.list_adapters(true) {
        Ok(list) => list,
        Err(e) => {
            return ApplyReport {
                success: false,
                rolled_back: false,
                summary: format!("アダプタ取得に失敗しました: {e}"),
                details: vec![e.message],
                snapshot_ini: None,
            };
        }
    };
    let adapter = match resolve_adapter(&adapters, &snap.adapter_guid) {
        Ok(a) => a.clone(),
        Err(e) => {
            return ApplyReport {
                success: false,
                rolled_back: false,
                summary: e.message.clone(),
                details: vec![e.message],
                snapshot_ini: None,
            };
        }
    };

    let if4 = adapter.interface_index;
    let if6 = if adapter.ipv6_interface_index != 0 {
        adapter.ipv6_interface_index
    } else {
        adapter.interface_index
    };
    let mut details = Vec::new();
    let mut all_ok = true;

    on_progress(ApplyStepProgress {
        step_index: 2,
        total_steps: 3,
        message: "直前の IPv4 / IPv6 設定を復元しています...".to_string(),
    });

    // IPv4 復元（マルチホーム複数アドレス対応）
    if scope.v4_ip {
        if snap.v4_dhcp {
            if let Err(e) = backend.run_netsh(&netsh::args_v4_dhcp(if4)) {
                details.push(format!("IPv4 DHCP 復元失敗: {e}"));
                all_ok = false;
            }
        } else if let Some((first_ip, first_mask)) = snap.v4_addresses.first().copied() {
            let gw = snap.v4_gateways.first().copied();
            if let Err(e) = backend.run_netsh(&netsh::args_v4_static(
                if4,
                first_ip,
                first_mask,
                gw,
                gw.is_none(),
            )) {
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
        }
    }

    if scope.v4_dns {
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
                if let Err(e) =
                    backend.run_netsh(&netsh::args_v4_dns_add(if4, *dns, (idx + 2) as u32))
                {
                    details.push(format!("IPv4 代替 DNS 復元失敗 ({dns}): {e}"));
                    all_ok = false;
                }
            }
        }
    }

    // IPv6 復元（v6_router_discovery 状態に応じて SLAAC を保護し、全エラーを伝播する）
    if scope.v6_ip {
        for (existing_ip, _) in &adapter.ipv6_addresses {
            let _ = backend.run_netsh(&netsh::args_v6_delete_address(if6, *existing_ip));
        }
        for existing_gw in &adapter.ipv6_gateways {
            let _ = backend.run_netsh(&netsh::args_v6_delete_default_route(
                if6,
                Some(*existing_gw),
            ));
        }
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
                for (ip, pref) in &snap.v6_addresses {
                    if let Err(e) = backend.run_netsh(&netsh::args_v6_add_address(if6, *ip, *pref))
                    {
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
                    for (ip, pref) in &snap.v6_addresses {
                        if let Err(e) =
                            backend.run_netsh(&netsh::args_v6_add_address(if6, *ip, *pref))
                        {
                            details.push(format!("IPv6 復元失敗 ({ip}/{pref}): {e}"));
                            all_ok = false;
                        }
                    }
                    for gw in &snap.v6_gateways {
                        if let Err(e) =
                            backend.run_netsh(&netsh::args_v6_add_default_route(if6, *gw))
                        {
                            details.push(format!("IPv6 デフォルトルート復元失敗 ({gw}): {e}"));
                            all_ok = false;
                        }
                    }
                }
            }
        }
    }

    if scope.v6_dns {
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
                if let Err(e) =
                    backend.run_netsh(&netsh::args_v6_dns_add(if6, *dns, (idx + 2) as u32))
                {
                    details.push(format!("IPv6 代替 DNS 復元失敗 ({dns}): {e}"));
                    all_ok = false;
                }
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ipv4Profile, Ipv6Profile};
    use std::cell::RefCell;
    use std::net::Ipv4Addr;

    struct MockBackend {
        adapters: Vec<NetworkAdapterInfo>,
        fail_on_contains: Option<String>,
        commands: RefCell<Vec<Vec<String>>>,
    }

    impl NetworkBackend for MockBackend {
        fn list_adapters(&self, _include_all: bool) -> Result<Vec<NetworkAdapterInfo>, NetError> {
            Ok(self.adapters.clone())
        }

        fn run_netsh(&self, args: &[String]) -> Result<String, NetError> {
            self.commands.borrow_mut().push(args.to_vec());
            let joined = args.join(" ");
            if let Some(needle) = &self.fail_on_contains
                && joined.contains(needle)
            {
                return Err(NetError::new(format!("mock failure on {needle}")));
            }
            Ok(String::new())
        }
    }

    fn mock_adapter() -> NetworkAdapterInfo {
        NetworkAdapterInfo {
            interface_index: 12,
            ipv6_interface_index: 12,
            interface_luid: 100,
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".to_string(),
            friendly_name: "イーサネット".to_string(),
            description: "Mock NIC".to_string(),
            if_type: 6,
            oper_up: true,
            ipv4_dhcp_enabled: true,
            ipv4_addresses: vec![(Ipv4Addr::new(192, 168, 1, 20), 24)],
            ipv4_gateways: vec![Ipv4Addr::new(192, 168, 1, 1)],
            ipv4_dns_servers: vec![],
            ipv6_addresses: vec![("fd00::20".parse().unwrap(), 64)],
            ipv6_link_local: vec!["fe80::1".parse().unwrap()],
            ipv6_gateways: vec!["fe80::1".parse().unwrap()],
            ipv6_dns_servers: vec![],
            from_offline_store: false,
        }
    }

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
    fn test_verify_applied_profile_detects_mismatches_and_matches() {
        let mut adapter = mock_adapter();
        adapter.ipv4_dhcp_enabled = false;
        adapter.ipv4_addresses = vec![(Ipv4Addr::new(10, 1, 1, 50), 24)];
        adapter.ipv4_gateways = vec![Ipv4Addr::new(10, 1, 1, 1)];
        adapter.ipv4_dns_servers = vec![Ipv4Addr::new(1, 1, 1, 1)];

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
                primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                secondary_dns: None,
            },
            ipv6: Ipv6Profile::default(),
        };
        assert!(verify_applied_profile(&adapter, &profile).is_empty());

        adapter.ipv4_addresses = vec![(Ipv4Addr::new(192, 168, 1, 20), 24)];
        let warnings = verify_applied_profile(&adapter, &profile);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("10.1.1.50"));
    }
}
