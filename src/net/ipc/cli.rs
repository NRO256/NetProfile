//! CLI 引数エンコード・デコード（一時ファイル不使用）。

use std::collections::HashSet;
use std::str::FromStr;

use crate::config::SnapshotStore;
use crate::model::{
    ApplyTask, DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkProfile,
    SnapshotRecord,
};
use crate::net::NetError;
use crate::validation::{validate_adapter_guid, validate_profile};

use super::pipe::is_valid_pipe_name;
use super::protocol::{escape_field, unescape_field};

/// 特権ワーカーへ渡すコマンドライン操作種別。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerCommand {
    Apply(ApplyTask),
    Restore {
        snapshot: SnapshotRecord,
        pipe_name: Option<String>,
    },
}

/// `ApplyTask` を `netprofile-apply.exe` 向け CLI 引数配列へエンコードする。
pub fn encode_apply_args(task: &ApplyTask) -> Vec<String> {
    let mut args = vec![
        "--mode".into(),
        "apply".into(),
        "--adapter-guid".into(),
        task.adapter_guid.clone(),
        "--profile-id".into(),
        task.profile.id.clone(),
        "--profile-name".into(),
        task.profile.name.clone(),
        "--auto-rollback".into(),
        if task.auto_rollback { "1" } else { "0" }.into(),
        "--v4-mode".into(),
        task.profile.ipv4.ip_mode.as_str().into(),
        "--v4-dns-mode".into(),
        task.profile.ipv4.dns_mode.as_str().into(),
        "--v6-mode".into(),
        task.profile.ipv6.ip_mode.as_str().into(),
        "--v6-dns-mode".into(),
        task.profile.ipv6.dns_mode.as_str().into(),
    ];
    if let Some(p) = &task.pipe_name {
        args.push("--pipe".into());
        args.push(p.clone());
    }
    if let Some(a) = task.profile.ipv4.address {
        args.push("--v4-addr".into());
        args.push(a.to_string());
    }
    if let Some(m) = task.profile.ipv4.subnet_mask {
        args.push("--v4-mask".into());
        args.push(m.to_string());
    }
    if let Some(g) = task.profile.ipv4.gateway {
        args.push("--v4-gw".into());
        args.push(g.to_string());
    }
    if let Some(d1) = task.profile.ipv4.primary_dns {
        args.push("--v4-dns1".into());
        args.push(d1.to_string());
    }
    if let Some(d2) = task.profile.ipv4.secondary_dns {
        args.push("--v4-dns2".into());
        args.push(d2.to_string());
    }
    if let Some(a) = task.profile.ipv6.address {
        args.push("--v6-addr".into());
        args.push(a.to_string());
    }
    if let Some(pref) = task.profile.ipv6.prefix_length {
        args.push("--v6-prefix".into());
        args.push(pref.to_string());
    }
    if let Some(g) = task.profile.ipv6.gateway {
        args.push("--v6-gw".into());
        args.push(g.to_string());
    }
    if let Some(d1) = task.profile.ipv6.primary_dns {
        args.push("--v6-dns1".into());
        args.push(d1.to_string());
    }
    if let Some(d2) = task.profile.ipv6.secondary_dns {
        args.push("--v6-dns2".into());
        args.push(d2.to_string());
    }
    args
}

/// `SnapshotRecord` 復元用の CLI 引数配列へエンコードする。
pub fn encode_restore_args(snap: &SnapshotRecord, pipe_name: Option<&str>) -> Vec<String> {
    let serialized = escape_field(&SnapshotStore::serialize(snap));
    let mut args = vec![
        "--mode".into(),
        "restore".into(),
        "--snapshot-data".into(),
        serialized,
    ];
    if let Some(p) = pipe_name {
        args.push("--pipe".into());
        args.push(p.to_string());
    }
    args
}

/// Windows コマンドライン引数文字列として安全にクォート結合する（`ShellExecuteExW` 用）。
pub fn join_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_windows_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// CLI 引数ペアから `--pipe` の値を抽出する。重複指定または不正名の場合は `None` を返す。
pub fn extract_unique_valid_pipe_name(args: &[String]) -> Option<String> {
    let mut found: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--pipe" {
            let val = args.get(i + 1)?;
            if found.is_some() || !is_valid_pipe_name(val) {
                return None;
            }
            found = Some(val.clone());
            i += 2;
        } else if args[i].starts_with("--") {
            i += 2;
        } else {
            i += 1;
        }
    }
    found
}

struct ParsedWorkerArgs {
    mode: String,
    pipe_name: Option<String>,
    adapter_guid: String,
    profile_id: String,
    profile_name: String,
    auto_rollback: bool,
    v4: Ipv4Profile,
    v6: Ipv6Profile,
    snapshot_data: Option<String>,
}

impl Default for ParsedWorkerArgs {
    fn default() -> Self {
        Self {
            mode: String::new(),
            pipe_name: None,
            adapter_guid: String::new(),
            profile_id: "cli_task".to_string(),
            profile_name: "CLIプロファイル".to_string(),
            auto_rollback: true,
            v4: Ipv4Profile::default(),
            v6: Ipv6Profile::default(),
            snapshot_data: None,
        }
    }
}

fn parse_ip_arg<T: FromStr>(val: &str, flag: &str) -> Result<T, NetError> {
    val.parse::<T>()
        .map_err(|_| NetError::new(format!("不正な {flag} です。")))
}

fn build_apply_command(parsed: ParsedWorkerArgs) -> Result<WorkerCommand, NetError> {
    validate_adapter_guid(&parsed.adapter_guid).map_err(|e| NetError::new(e.message))?;
    let profile = NetworkProfile {
        id: parsed.profile_id,
        name: parsed.profile_name,
        preferred_adapter_guid: None,
        memo: String::new(),
        ipv4: parsed.v4,
        ipv6: parsed.v6,
    };
    validate_profile(&profile).map_err(|e| NetError::new(e.message))?;
    Ok(WorkerCommand::Apply(ApplyTask {
        adapter_guid: parsed.adapter_guid,
        profile,
        auto_rollback: parsed.auto_rollback,
        pipe_name: parsed.pipe_name,
    }))
}

fn build_restore_command(
    snapshot_data: Option<String>,
    pipe_name: Option<String>,
) -> Result<WorkerCommand, NetError> {
    let raw =
        snapshot_data.ok_or_else(|| NetError::new("--snapshot-data が指定されていません。"))?;
    let decoded = unescape_field(&raw);
    let snapshot = SnapshotStore::parse(&decoded)
        .ok_or_else(|| NetError::new("スナップショットデータの解析に失敗しました。"))?;
    Ok(WorkerCommand::Restore {
        snapshot,
        pipe_name,
    })
}

/// `netprofile-apply.exe` の CLI 引数をパースし、全入力を再検証する。
pub fn decode_worker_args(args: &[String]) -> Result<WorkerCommand, NetError> {
    let mut parsed = ParsedWorkerArgs::default();
    let mut seen_keys = HashSet::new();

    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        if !seen_keys.insert(key) {
            return Err(NetError::new(format!(
                "引数 {key} が重複指定されています。"
            )));
        }
        let val = args
            .get(i + 1)
            .ok_or_else(|| NetError::new(format!("引数 {key} の値が不足しています。")))?;
        match key {
            "--mode" => parsed.mode = val.clone(),
            "--pipe" => {
                if !is_valid_pipe_name(val) {
                    return Err(NetError::new("不正なパイプ名が指定されました。"));
                }
                parsed.pipe_name = Some(val.clone());
            }
            "--adapter-guid" => parsed.adapter_guid = val.clone(),
            "--profile-id" => parsed.profile_id = val.clone(),
            "--profile-name" => parsed.profile_name = val.clone(),
            "--auto-rollback" => {
                parsed.auto_rollback = if val == "1" || val.eq_ignore_ascii_case("true") {
                    true
                } else if val == "0" || val.eq_ignore_ascii_case("false") {
                    false
                } else {
                    return Err(NetError::new(
                        "不正な --auto-rollback です（1/0/true/false を指定してください）。",
                    ));
                };
            }
            "--v4-mode" => {
                parsed.v4.ip_mode =
                    Ipv4Mode::parse(val).ok_or_else(|| NetError::new("不正な --v4-mode です。"))?;
            }
            "--v4-addr" => parsed.v4.address = Some(parse_ip_arg(val, "--v4-addr")?),
            "--v4-mask" => parsed.v4.subnet_mask = Some(parse_ip_arg(val, "--v4-mask")?),
            "--v4-gw" => parsed.v4.gateway = Some(parse_ip_arg(val, "--v4-gw")?),
            "--v4-dns-mode" => {
                parsed.v4.dns_mode = DnsMode::parse(val)
                    .ok_or_else(|| NetError::new("不正な --v4-dns-mode です。"))?;
            }
            "--v4-dns1" => parsed.v4.primary_dns = Some(parse_ip_arg(val, "--v4-dns1")?),
            "--v4-dns2" => parsed.v4.secondary_dns = Some(parse_ip_arg(val, "--v4-dns2")?),
            "--v6-mode" => {
                parsed.v6.ip_mode =
                    Ipv6Mode::parse(val).ok_or_else(|| NetError::new("不正な --v6-mode です。"))?;
            }
            "--v6-addr" => parsed.v6.address = Some(parse_ip_arg(val, "--v6-addr")?),
            "--v6-prefix" => {
                let p = val
                    .parse::<u8>()
                    .map_err(|_| NetError::new("不正な --v6-prefix です。"))?;
                if !(1..=128).contains(&p) {
                    return Err(NetError::new(
                        "不正な --v6-prefix です（1〜128 を指定してください）。",
                    ));
                }
                parsed.v6.prefix_length = Some(p);
            }
            "--v6-gw" => parsed.v6.gateway = Some(parse_ip_arg(val, "--v6-gw")?),
            "--v6-dns-mode" => {
                parsed.v6.dns_mode = DnsMode::parse(val)
                    .ok_or_else(|| NetError::new("不正な --v6-dns-mode です。"))?;
            }
            "--v6-dns1" => parsed.v6.primary_dns = Some(parse_ip_arg(val, "--v6-dns1")?),
            "--v6-dns2" => parsed.v6.secondary_dns = Some(parse_ip_arg(val, "--v6-dns2")?),
            "--snapshot-data" => parsed.snapshot_data = Some(val.clone()),
            _ => return Err(NetError::new(format!("未知の引数です: {key}"))),
        }
        i += 2;
    }

    match parsed.mode.as_str() {
        "apply" => build_apply_command(parsed),
        "restore" => build_restore_command(parsed.snapshot_data, parsed.pipe_name),
        _ => Err(NetError::new(
            "--mode には apply または restore を指定してください。",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn test_cli_apply_args_roundtrip() {
        let task = ApplyTask {
            adapter_guid: "{12345678-1234-1234-1234-123456789ABC}".into(),
            profile: NetworkProfile {
                id: "office_1".into(),
                name: "職場 LAN".into(),
                preferred_adapter_guid: None,
                memo: String::new(),
                ipv4: Ipv4Profile {
                    ip_mode: Ipv4Mode::Static,
                    address: Some(Ipv4Addr::new(192, 168, 10, 50)),
                    subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
                    gateway: Some(Ipv4Addr::new(192, 168, 10, 1)),
                    dns_mode: DnsMode::Manual,
                    primary_dns: Some(Ipv4Addr::new(1, 1, 1, 1)),
                    secondary_dns: Some(Ipv4Addr::new(8, 8, 8, 8)),
                },
                ipv6: Ipv6Profile {
                    ip_mode: Ipv6Mode::Auto,
                    dns_mode: DnsMode::Auto,
                    ..Default::default()
                },
            },
            auto_rollback: true,
            pipe_name: Some(r"\\.\pipe\netprofile_1234_abcd_1".into()),
        };
        let encoded = encode_apply_args(&task);
        let decoded = decode_worker_args(&encoded).unwrap();
        assert_eq!(decoded, WorkerCommand::Apply(task));
    }

    #[test]
    fn test_decode_worker_args_rejects_duplicate_pipe() {
        let pipe_name = r"\\.\pipe\netprofile_1234_abcd_1".to_string();
        let args = vec![
            "--mode".into(),
            "restore".into(),
            "--pipe".into(),
            pipe_name.clone(),
            "--pipe".into(),
            r"\\.\pipe\netprofile_1234_abcd_2".into(),
            "--snapshot-data".into(),
            "[Snapshot]".into(),
        ];
        assert!(decode_worker_args(&args).is_err());
        assert_eq!(extract_unique_valid_pipe_name(&args), None);

        let single_args = vec!["--pipe".into(), pipe_name.clone()];
        assert_eq!(
            extract_unique_valid_pipe_name(&single_args),
            Some(pipe_name)
        );
    }

    #[test]
    fn test_decode_worker_args_rejects_invalid_auto_rollback_and_v6_prefix() {
        let base_ok = vec![
            "--mode".into(),
            "apply".into(),
            "--adapter-guid".into(),
            "{12345678-1234-1234-1234-123456789ABC}".into(),
        ];

        let mut bad_rb = base_ok.clone();
        bad_rb.extend(["--auto-rollback".into(), "yes".into()]);
        assert!(decode_worker_args(&bad_rb).is_err());

        let mut bad_pref = base_ok;
        bad_pref.extend(["--v6-prefix".into(), "129".into()]);
        assert!(decode_worker_args(&bad_pref).is_err());
    }
}
