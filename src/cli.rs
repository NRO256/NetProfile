//! コマンドライン直接適用（`netprofile.exe --apply ...`）の引数解析・対象解決・コマンド生成。

use std::path::Path;

use crate::model::{NetworkAdapterInfo, NetworkProfile};
use crate::net::ipc::join_windows_args;

pub const EXIT_OK: i32 = 0;
pub const EXIT_APPLY_FAILED: i32 = 1;
pub const EXIT_INVALID_ARGS: i32 = 2;
pub const EXIT_PROFILE_NOT_FOUND: i32 = 3;
pub const EXIT_ADAPTER_NOT_FOUND: i32 = 4;
pub const EXIT_CANCELLED: i32 = 5;

/// `--apply` モードで解析済みのコマンドライン引数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliApplyArgs {
    pub profile_query: String,
    pub adapter_query: Option<String>,
    pub yes: bool,
    pub notify: bool,
}

/// `netprofile.exe` の起動モード。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliLaunchMode {
    Gui { allow_multi: bool },
    Apply(CliApplyArgs),
    Help,
}

/// `netprofile.exe` の CLI 引数を解析する。
pub fn parse_cli_args(args: &[String]) -> Result<CliLaunchMode, String> {
    if args.is_empty() {
        return Ok(CliLaunchMode::Gui { allow_multi: false });
    }

    let mut allow_multi = false;
    let mut show_help = false;
    let mut profile_query: Option<String> = None;
    let mut adapter_query: Option<String> = None;
    let mut yes = false;
    let mut notify = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" | "/?" => {
                show_help = true;
                i += 1;
            }
            "--multi" => {
                if allow_multi {
                    return Err("引数 --multi が重複指定されています。".to_string());
                }
                allow_multi = true;
                i += 1;
            }
            "--apply" => {
                if profile_query.is_some() {
                    return Err("引数 --apply が重複指定されています。".to_string());
                }
                let val = args.get(i + 1).ok_or_else(|| {
                    "引数 --apply にプロファイル名または ID を指定してください。".to_string()
                })?;
                if val.trim().is_empty() || val.starts_with("--") {
                    return Err(
                        "引数 --apply に有効なプロファイル名または ID を指定してください。"
                            .to_string(),
                    );
                }
                profile_query = Some(val.trim().to_string());
                i += 2;
            }
            "--adapter" => {
                if adapter_query.is_some() {
                    return Err("引数 --adapter が重複指定されています。".to_string());
                }
                let val = args.get(i + 1).ok_or_else(|| {
                    "引数 --adapter にアダプタ GUID または名前を指定してください。".to_string()
                })?;
                if val.trim().is_empty() || val.starts_with("--") {
                    return Err(
                        "引数 --adapter に有効なアダプタ GUID または名前を指定してください。"
                            .to_string(),
                    );
                }
                adapter_query = Some(val.trim().to_string());
                i += 2;
            }
            "--yes" | "-y" => {
                if yes {
                    return Err("引数 --yes が重複指定されています。".to_string());
                }
                yes = true;
                i += 1;
            }
            "--notify" => {
                if notify {
                    return Err("引数 --notify が重複指定されています。".to_string());
                }
                notify = true;
                i += 1;
            }
            other => {
                return Err(format!("未知のコマンドライン引数です: {other}"));
            }
        }
    }

    if show_help {
        return Ok(CliLaunchMode::Help);
    }

    if let Some(pq) = profile_query {
        if allow_multi {
            return Err("--apply と --multi は同時に指定できません。".to_string());
        }
        return Ok(CliLaunchMode::Apply(CliApplyArgs {
            profile_query: pq,
            adapter_query,
            yes,
            notify,
        }));
    }

    if adapter_query.is_some() || yes || notify {
        return Err(
            "--adapter / --yes / --notify は --apply と併せて指定してください。".to_string(),
        );
    }

    Ok(CliLaunchMode::Gui { allow_multi })
}

/// プロファイル名または ID から対象プロファイルを一意解決する。
pub fn resolve_cli_profile<'a>(
    profiles: &'a [NetworkProfile],
    query: &str,
) -> Result<&'a NetworkProfile, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("プロファイル名または ID が空です。".to_string());
    }
    // 1. ID 完全一致
    if let Some(p) = profiles.iter().find(|p| p.id == q) {
        return Ok(p);
    }
    // 2. ID 大文字小文字無視（一意）
    let id_ci: Vec<&NetworkProfile> = profiles
        .iter()
        .filter(|p| p.id.eq_ignore_ascii_case(q))
        .collect();
    if id_ci.len() == 1 {
        return Ok(id_ci[0]);
    }
    if id_ci.len() > 1 {
        return Err(format!(
            "プロファイル ID「{q}」が複数候補に一致するため特定できません。正確な ID を指定してください。"
        ));
    }
    // 3. 名前完全一致（一意）
    let name_exact: Vec<&NetworkProfile> = profiles.iter().filter(|p| p.name == q).collect();
    if name_exact.len() == 1 {
        return Ok(name_exact[0]);
    }
    if name_exact.len() > 1 {
        let ids = name_exact
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "同名のプロファイル「{q}」が複数存在します（候補 ID: {ids}）。ID で指定してください。"
        ));
    }
    // 4. 名前小文字正規化一致（一意）
    let q_lower = q.to_lowercase();
    let name_ci: Vec<&NetworkProfile> = profiles
        .iter()
        .filter(|p| p.name.to_lowercase() == q_lower)
        .collect();
    if name_ci.len() == 1 {
        return Ok(name_ci[0]);
    }
    if name_ci.len() > 1 {
        let ids = name_ci
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "プロファイル名「{q}」が複数候補に一致します（候補 ID: {ids}）。ID で指定してください。"
        ));
    }
    Err(format!("指定されたプロファイル「{q}」が見つかりません。"))
}

fn normalize_guid_key(s: &str) -> String {
    s.trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_ascii_lowercase()
}

/// CLI 適用時の対象ネットワークアダプタを安全に解決する（紐付け欠落時の無言フォールバック禁止）。
pub fn resolve_cli_adapter<'a>(
    profile: &NetworkProfile,
    adapter_query: Option<&str>,
    adapters: &'a [NetworkAdapterInfo],
    last_adapter_guid: Option<&str>,
) -> Result<&'a NetworkAdapterInfo, String> {
    if let Some(raw_q) = adapter_query {
        let q = raw_q.trim();
        let q_guid = normalize_guid_key(q);
        // 1. GUID 一致（{} 有無両対応・大文字小文字無視）
        if let Some(a) = adapters
            .iter()
            .find(|a| normalize_guid_key(&a.adapter_guid) == q_guid && !q_guid.is_empty())
        {
            return Ok(a);
        }
        // 2. フレンドリ名完全一致
        let exact: Vec<&NetworkAdapterInfo> =
            adapters.iter().filter(|a| a.friendly_name == q).collect();
        if exact.len() == 1 {
            return Ok(exact[0]);
        }
        if exact.len() > 1 {
            let guids = exact
                .iter()
                .map(|a| a.adapter_guid.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "アダプタ名「{q}」が複数存在します（候補 GUID: {guids}）。GUID で指定してください。"
            ));
        }
        // 3. フレンドリ名小文字正規化一致
        let q_lower = q.to_lowercase();
        let ci: Vec<&NetworkAdapterInfo> = adapters
            .iter()
            .filter(|a| a.friendly_name.to_lowercase() == q_lower)
            .collect();
        if ci.len() == 1 {
            return Ok(ci[0]);
        }
        if ci.len() > 1 {
            let guids = ci
                .iter()
                .map(|a| a.adapter_guid.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "アダプタ名「{q}」が複数候補に一致します（候補 GUID: {guids}）。GUID で指定してください。"
            ));
        }
        return Err(format!("指定されたアダプタ「{q}」が見つかりません。"));
    }

    if let Some(pref_guid) = profile.preferred_adapter_guid.as_deref() {
        return adapters
            .iter()
            .find(|a| a.adapter_guid.eq_ignore_ascii_case(pref_guid))
            .ok_or_else(|| {
                format!(
                    "プロファイルに紐付けられたアダプタ ({pref_guid}) が見つかりません。誤適用を防ぐため中止しました。"
                )
            });
    }

    if let Some(last_guid) = last_adapter_guid
        && let Some(a) = adapters
            .iter()
            .find(|a| a.adapter_guid.eq_ignore_ascii_case(last_guid))
    {
        return Ok(a);
    }

    if adapters.len() == 1 {
        return Ok(&adapters[0]);
    }
    if adapters.is_empty() {
        return Err("利用可能なネットワークアダプタが見つかりません。".to_string());
    }
    let names = adapters
        .iter()
        .map(|a| a.friendly_name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "対象アダプタを自動特定できません。--adapter で指定してください（候補: {names}）。"
    ))
}

/// CLI 適用起動用の引数配列を構築する。
pub fn build_cli_apply_args(
    profile: &NetworkProfile,
    fallback_adapter: Option<&NetworkAdapterInfo>,
    yes: bool,
    notify: bool,
) -> Vec<String> {
    let mut args = vec!["--apply".to_string(), profile.id.clone()];
    if profile.preferred_adapter_guid.is_none()
        && let Some(adapter) = fallback_adapter
    {
        args.push("--adapter".to_string());
        args.push(adapter.adapter_guid.clone());
    }
    if yes {
        args.push("--yes".to_string());
    }
    if notify {
        args.push("--notify".to_string());
    }
    args
}

/// クリップボードコピー用の安全なコマンドライン文字列を生成する。
pub fn format_cli_apply_command(
    exe_path: &Path,
    profile: &NetworkProfile,
    fallback_adapter: Option<&NetworkAdapterInfo>,
) -> String {
    let mut parts = vec![exe_path.to_string_lossy().to_string()];
    parts.extend(build_cli_apply_args(profile, fallback_adapter, true, false));
    join_windows_args(&parts)
}

/// プロファイル名から安全なデスクトップショートカットファイル名（`NetProfile - <name>.lnk`）を生成する。
pub fn sanitize_shortcut_filename(profile_name: &str) -> String {
    let mut cleaned: String = profile_name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    if cleaned.chars().count() > 64 {
        cleaned = cleaned.chars().take(64).collect::<String>();
        cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    }
    if cleaned.is_empty() {
        cleaned = "profile".to_string();
    }
    let upper = cleaned.to_ascii_uppercase();
    let is_reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        cleaned.push('_');
    }
    format!("NetProfile - {cleaned}.lnk")
}

/// `--help` 出力用の利用案内テキスト。
pub fn cli_usage_text() -> &'static str {
    "\
NetProfile コマンドライン利用方法:
  netprofile.exe [--multi]
      通常 GUI モードで起動します（--multi 指定時は多重起動を許可）。

  netprofile.exe --apply <プロファイル名またはID> [--adapter <GUIDまたは名前>] [--yes] [--notify]
      メイン画面を開かずに指定プロファイルを直接適用します。
      --yes     適用前の確認ダイアログを省略します（UAC 確認は表示されます）。
      --notify  結果やエラーをメッセージボックスでも通知します。

  netprofile.exe --help
      このヘルプを表示して終了します。

終了コード:
  0: 成功
  1: 適用失敗（ロールバック済み含む）
  2: コマンドライン引数エラー
  3: 指定プロファイル未検出／曖昧
  4: 対象アダプタ未検出／特定不能
  5: ユーザーキャンセル（確認画面または UAC）"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Ipv4Profile, Ipv6Profile};

    fn p(id: &str, name: &str, pref: Option<&str>) -> NetworkProfile {
        NetworkProfile {
            id: id.into(),
            name: name.into(),
            preferred_adapter_guid: pref.map(ToString::to_string),
            memo: String::new(),
            ipv4: Ipv4Profile::default(),
            ipv6: Ipv6Profile::default(),
        }
    }

    fn a(guid: &str, name: &str) -> NetworkAdapterInfo {
        NetworkAdapterInfo {
            adapter_guid: guid.into(),
            friendly_name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn test_parse_cli_args_valid_and_invalid() {
        assert_eq!(
            parse_cli_args(&[]).unwrap(),
            CliLaunchMode::Gui { allow_multi: false }
        );
        assert_eq!(
            parse_cli_args(&["--multi".into()]).unwrap(),
            CliLaunchMode::Gui { allow_multi: true }
        );
        assert_eq!(
            parse_cli_args(&["--help".into()]).unwrap(),
            CliLaunchMode::Help
        );
        assert_eq!(
            parse_cli_args(&[
                "--apply".into(),
                "office".into(),
                "--adapter".into(),
                "Wi-Fi".into(),
                "--yes".into(),
                "--notify".into()
            ])
            .unwrap(),
            CliLaunchMode::Apply(CliApplyArgs {
                profile_query: "office".into(),
                adapter_query: Some("Wi-Fi".into()),
                yes: true,
                notify: true,
            })
        );

        assert!(parse_cli_args(&["--apply".into()]).is_err());
        assert!(parse_cli_args(&["--apply".into(), "--yes".into()]).is_err());
        assert!(
            parse_cli_args(&["--apply".into(), "a".into(), "--apply".into(), "b".into()]).is_err()
        );
        assert!(parse_cli_args(&["--apply".into(), "a".into(), "--multi".into()]).is_err());
        assert!(parse_cli_args(&["--yes".into()]).is_err());
        assert!(parse_cli_args(&["--unknown".into()]).is_err());
    }

    #[test]
    fn test_resolve_cli_profile_cases() {
        let profiles = vec![
            p("office_1", "職場", None),
            p("home_1", "自宅", None),
            p("dup_a", "保守", None),
            p("dup_b", "保守", None),
        ];
        assert_eq!(
            resolve_cli_profile(&profiles, "office_1").unwrap().id,
            "office_1"
        );
        assert_eq!(
            resolve_cli_profile(&profiles, "OFFICE_1").unwrap().id,
            "office_1"
        );
        assert_eq!(resolve_cli_profile(&profiles, "自宅").unwrap().id, "home_1");
        assert!(resolve_cli_profile(&profiles, "保守").is_err());
        assert!(resolve_cli_profile(&profiles, "存在しない").is_err());
    }

    #[test]
    fn test_resolve_cli_adapter_cases() {
        let g1 = "{11111111-1111-1111-1111-111111111111}";
        let g2 = "{22222222-2222-2222-2222-222222222222}";
        let g3 = "{33333333-3333-3333-3333-333333333333}";
        let adapters = vec![a(g1, "イーサネット"), a(g2, "Wi-Fi")];

        let free_prof = p("p1", "自由", None);
        // {} なし GUID
        assert_eq!(
            resolve_cli_adapter(
                &free_prof,
                Some("22222222-2222-2222-2222-222222222222"),
                &adapters,
                None
            )
            .unwrap()
            .adapter_guid,
            g2
        );
        // 名前（大文字小文字無視）
        assert_eq!(
            resolve_cli_adapter(&free_prof, Some("wi-fi"), &adapters, None)
                .unwrap()
                .adapter_guid,
            g2
        );
        // 未検出指定
        assert!(resolve_cli_adapter(&free_prof, Some("NoSuchNic"), &adapters, None).is_err());
        // 紐付けあり＋未検出時は無言フォールバックしない
        let bound_missing = p("p2", "紐付け欠落", Some(g3));
        assert!(resolve_cli_adapter(&bound_missing, None, &adapters, Some(g1)).is_err());
        // last_adapter_guid フォールバック
        assert_eq!(
            resolve_cli_adapter(&free_prof, None, &adapters, Some(g2))
                .unwrap()
                .adapter_guid,
            g2
        );
        // 複数候補かつ指定・last なし → エラー
        assert!(resolve_cli_adapter(&free_prof, None, &adapters, None).is_err());
        // 単一アダプタなら自動採用
        assert_eq!(
            resolve_cli_adapter(&free_prof, None, &adapters[..1], None)
                .unwrap()
                .adapter_guid,
            g1
        );
    }

    #[test]
    fn test_format_cli_apply_command_and_shortcut_filename() {
        let g1 = "{11111111-1111-1111-1111-111111111111}";
        let nic = a(g1, "LAN");
        let prof_free = p("home_1", "自宅", None);
        let cmd = format_cli_apply_command(
            Path::new(r"C:\Program Files\NetProfile\netprofile.exe"),
            &prof_free,
            Some(&nic),
        );
        assert_eq!(
            cmd,
            r#""C:\Program Files\NetProfile\netprofile.exe" --apply home_1 --adapter {11111111-1111-1111-1111-111111111111} --yes"#
        );

        let prof_bound = p("office_1", "職場", Some(g1));
        let cmd_bound = format_cli_apply_command(
            Path::new(r"C:\Tools\netprofile.exe"),
            &prof_bound,
            Some(&nic),
        );
        assert_eq!(cmd_bound, r"C:\Tools\netprofile.exe --apply office_1 --yes");

        assert_eq!(
            sanitize_shortcut_filename("職場/保守:LAN*?."),
            "NetProfile - 職場_保守_LAN__.lnk"
        );
        assert_eq!(sanitize_shortcut_filename("CON"), "NetProfile - CON_.lnk");
        assert_eq!(
            sanitize_shortcut_filename("   "),
            "NetProfile - profile.lnk"
        );
    }
}
