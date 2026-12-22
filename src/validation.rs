//! ネットワーク設定・プロファイル・パスの厳格な入力検証モジュール。

use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};

use crate::model::{DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkProfile};

/// バリデーションエラー（対象フィールド識別子と人間可読メッセージ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub field: &'static str,
    pub message: String,
}

impl ValidationError {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ValidationError {}

/// IPv4 サブネットマスクが連続 1 ビットかつ一般ホスト用プレフィックス長（1..=30）か検証する。
/// `0.0.0.0`, `/31`, `/32`, 非連続マスク（例: `255.0.255.0`）は拒否する。
pub fn is_valid_ipv4_subnet_mask(mask: Ipv4Addr) -> bool {
    ipv4_mask_to_prefix(mask).is_some_and(|p| (1..=30).contains(&p))
}

/// 連続 1 ビットの IPv4 サブネットマスクをプレフィックス長（0..=32）へ変換する。
/// 非連続ビットの場合は `None`。
pub fn ipv4_mask_to_prefix(mask: Ipv4Addr) -> Option<u8> {
    let val = u32::from(mask);
    let inv = !val;
    if inv.wrapping_add(1) & inv != 0 {
        return None;
    }
    Some(val.leading_ones() as u8)
}

/// プレフィックス長（0..=32）を IPv4 サブネットマスクへ変換する。
pub fn prefix_to_ipv4_mask(prefix: u8) -> Option<Ipv4Addr> {
    if prefix > 32 {
        return None;
    }
    let val = if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    };
    Some(Ipv4Addr::from(val))
}

/// IPv4 ホストアドレスとサブネットマスクの組を検証する。
pub fn validate_ipv4_host_and_mask(ip: Ipv4Addr, mask: Ipv4Addr) -> Result<(), ValidationError> {
    if !is_valid_ipv4_subnet_mask(mask) {
        return Err(ValidationError::new(
            "v4_mask",
            "IPv4 サブネットマスクが不正です（連続1ビットの /1〜/30、例: 255.255.255.0 を指定してください）。",
        ));
    }
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast() {
        return Err(ValidationError::new(
            "v4_addr",
            "IPv4 アドレスに未指定・ループバック・マルチキャスト・ブロードキャストは指定できません。",
        ));
    }
    let ip_u32 = u32::from(ip);
    let mask_u32 = u32::from(mask);
    let host_mask = !mask_u32;
    let host_bits = ip_u32 & host_mask;
    if host_bits == 0 {
        return Err(ValidationError::new(
            "v4_addr",
            "IPv4 アドレスがネットワークアドレス（ホスト部全0）になっています。",
        ));
    }
    if host_bits == host_mask {
        return Err(ValidationError::new(
            "v4_addr",
            "IPv4 アドレスがサブネットブロードキャストアドレス（ホスト部全1）になっています。",
        ));
    }
    Ok(())
}

/// IPv4 ゲートウェイまたは DNS アドレスを検証する。
pub fn validate_ipv4_peer(
    addr: Ipv4Addr,
    field: &'static str,
    label: &str,
) -> Result<(), ValidationError> {
    if addr.is_unspecified() || addr.is_multicast() || addr.is_broadcast() {
        return Err(ValidationError::new(
            field,
            format!("{label} に未指定・マルチキャスト・ブロードキャストは指定できません。"),
        ));
    }
    if field == "v4_gw" && addr.is_loopback() {
        return Err(ValidationError::new(
            field,
            format!("{label} にループバックアドレスは指定できません。"),
        ));
    }
    Ok(())
}

/// IPv6 アドレスがリンクローカル（`fe80::/10`）か判定する。
pub fn is_ipv6_link_local(addr: Ipv6Addr) -> bool {
    (addr.segments()[0] & 0xffc0) == 0xfe80
}

/// 静的 IPv6 ホストアドレスとプレフィックス長を検証する。
pub fn validate_ipv6_host_and_prefix(ip: Ipv6Addr, prefix: u8) -> Result<(), ValidationError> {
    if !(1..=128).contains(&prefix) {
        return Err(ValidationError::new(
            "v6_prefix",
            "IPv6 プレフィックス長は 1〜128 の範囲で指定してください。",
        ));
    }
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || is_ipv6_link_local(ip) {
        return Err(ValidationError::new(
            "v6_addr",
            "IPv6 固定アドレスに未指定(::)・ループバック(::1)・マルチキャスト・リンクローカル(fe80::/10)は指定できません。",
        ));
    }
    Ok(())
}

/// IPv6 ゲートウェイまたは DNSv6 アドレスを検証する（`fe80::/10` は許可）。
pub fn validate_ipv6_gateway_or_dns(
    addr: Ipv6Addr,
    field: &'static str,
    label: &str,
) -> Result<(), ValidationError> {
    if addr.is_unspecified() || addr.is_multicast() {
        return Err(ValidationError::new(
            field,
            format!("{label} に未指定(::)またはマルチキャストは指定できません。"),
        ));
    }
    if field == "v6_gw" && addr.is_loopback() {
        return Err(ValidationError::new(
            field,
            format!("{label} にループバック(::1)は指定できません。"),
        ));
    }
    Ok(())
}

/// プロファイル ID を検証する（`[A-Za-z0-9_-]{1,64}`）。
pub fn validate_profile_id(id: &str) -> Result<(), ValidationError> {
    if id.is_empty() || id.len() > 64 {
        return Err(ValidationError::new(
            "id",
            "プロファイル ID は 1〜64 文字である必要があります。",
        ));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ValidationError::new(
            "id",
            "プロファイル ID は半角英数字・ハイフン・アンダースコアのみ使用できます。",
        ));
    }
    Ok(())
}

/// プロファイル表示名を検証する（制御文字・`[`・`]`・`=` 禁止、1〜64文字）。
pub fn validate_profile_name(name: &str) -> Result<(), ValidationError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err(ValidationError::new(
            "name",
            "プロファイル名は 1〜64 文字で入力してください。",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '[' | ']' | '='))
    {
        return Err(ValidationError::new(
            "name",
            "プロファイル名に制御文字や '[', ']', '=' は使用できません。",
        ));
    }
    Ok(())
}

/// 単一行メモ文字列を検証する（改行・NUL・制御文字を拒否）。
pub fn validate_single_line_text(
    text: &str,
    field: &'static str,
    label: &str,
) -> Result<(), ValidationError> {
    if text.chars().count() > 256 {
        return Err(ValidationError::new(
            field,
            format!("{label} は 256 文字以内で入力してください。"),
        ));
    }
    if text.chars().any(|c| c.is_control()) {
        return Err(ValidationError::new(
            field,
            format!("{label} に改行や制御文字は含められません。"),
        ));
    }
    Ok(())
}

/// Windows アダプタ GUID（`{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` 形式）を検証する。
pub fn validate_adapter_guid(guid: &str) -> Result<(), ValidationError> {
    let bytes = guid.as_bytes();
    if bytes.len() != 38 || bytes[0] != b'{' || bytes[37] != b'}' {
        return Err(ValidationError::new(
            "adapter_guid",
            "アダプタ GUID の形式が不正です。",
        ));
    }
    for (idx, &b) in bytes[1..37].iter().enumerate() {
        let is_hyphen_pos = matches!(idx, 8 | 13 | 18 | 23);
        if is_hyphen_pos {
            if b != b'-' {
                return Err(ValidationError::new(
                    "adapter_guid",
                    "アダプタ GUID のハイフン位置が不正です。",
                ));
            }
        } else if !b.is_ascii_hexdigit() {
            return Err(ValidationError::new(
                "adapter_guid",
                "アダプタ GUID に16進数以外の文字が含まれています。",
            ));
        }
    }
    Ok(())
}

/// IPv4 プロファイルの整合性を検証する。
pub fn validate_ipv4_profile(v4: &Ipv4Profile) -> Result<(), ValidationError> {
    match v4.ip_mode {
        Ipv4Mode::Unchanged | Ipv4Mode::Dhcp => {}
        Ipv4Mode::Static => {
            let ip = v4.address.ok_or_else(|| {
                ValidationError::new("v4_addr", "IPv4 固定設定では IP アドレスが必須です。")
            })?;
            let mask = v4.subnet_mask.ok_or_else(|| {
                ValidationError::new("v4_mask", "IPv4 固定設定ではサブネットマスクが必須です。")
            })?;
            validate_ipv4_host_and_mask(ip, mask)?;
            if let Some(gw) = v4.gateway {
                validate_ipv4_peer(gw, "v4_gw", "IPv4 デフォルトゲートウェイ")?;
                if gw == ip {
                    return Err(ValidationError::new(
                        "v4_gw",
                        "IPv4 デフォルトゲートウェイに自ホストと同じ IP アドレスは指定できません。",
                    ));
                }
                let mask_u32 = u32::from(mask);
                let gw_u32 = u32::from(gw);
                let ip_u32 = u32::from(ip);
                if (gw_u32 & mask_u32) == (ip_u32 & mask_u32) {
                    let host_mask = !mask_u32;
                    let gw_host = gw_u32 & host_mask;
                    if gw_host == 0 {
                        return Err(ValidationError::new(
                            "v4_gw",
                            "IPv4 デフォルトゲートウェイが同一サブネットのネットワークアドレスになっています。",
                        ));
                    }
                    if gw_host == host_mask {
                        return Err(ValidationError::new(
                            "v4_gw",
                            "IPv4 デフォルトゲートウェイが同一サブネットのブロードキャストアドレスになっています。",
                        ));
                    }
                }
            }
            if v4.dns_mode == DnsMode::Auto {
                return Err(ValidationError::new(
                    "v4_dns_mode",
                    "IPv4 固定 IP 設定時は DNS を「自動取得」にできません。「手動指定」または「変更しない」を選択してください。",
                ));
            }
        }
    }

    if v4.dns_mode == DnsMode::Manual {
        const SPEC: ManualDnsSpec = ManualDnsSpec {
            primary_field: "v4_dns1",
            secondary_field: "v4_dns2",
            primary_label: "IPv4 優先 DNS",
            secondary_label: "IPv4 代替 DNS",
            missing_primary_msg: "IPv4 DNS 手動指定では優先 DNS が必須です。",
        };
        validate_manual_dns(v4.primary_dns, v4.secondary_dns, &SPEC, validate_ipv4_peer)?;
    }

    Ok(())
}

/// IPv6 プロファイルの整合性を検証する。
pub fn validate_ipv6_profile(v6: &Ipv6Profile) -> Result<(), ValidationError> {
    if v6.ip_mode == Ipv6Mode::Static {
        let ip = v6.address.ok_or_else(|| {
            ValidationError::new("v6_addr", "IPv6 固定設定では IPv6 アドレスが必須です。")
        })?;
        let prefix = v6.prefix_length.ok_or_else(|| {
            ValidationError::new(
                "v6_prefix",
                "IPv6 固定設定ではプレフィックス長（例: 64）が必須です。",
            )
        })?;
        validate_ipv6_host_and_prefix(ip, prefix)?;
        if let Some(gw) = v6.gateway {
            validate_ipv6_gateway_or_dns(gw, "v6_gw", "IPv6 デフォルトゲートウェイ")?;
            if gw == ip {
                return Err(ValidationError::new(
                    "v6_gw",
                    "IPv6 デフォルトゲートウェイに自ホストと同じ IPv6 アドレスは指定できません。",
                ));
            }
        }
    }

    if v6.dns_mode == DnsMode::Manual {
        const SPEC: ManualDnsSpec = ManualDnsSpec {
            primary_field: "v6_dns1",
            secondary_field: "v6_dns2",
            primary_label: "IPv6 優先 DNS",
            secondary_label: "IPv6 代替 DNS",
            missing_primary_msg: "IPv6 DNS 手動指定では優先 DNSv6 が必須です。",
        };
        validate_manual_dns(
            v6.primary_dns,
            v6.secondary_dns,
            &SPEC,
            validate_ipv6_gateway_or_dns,
        )?;
    }

    Ok(())
}

struct ManualDnsSpec {
    primary_field: &'static str,
    secondary_field: &'static str,
    primary_label: &'static str,
    secondary_label: &'static str,
    missing_primary_msg: &'static str,
}

fn validate_manual_dns<T, F>(
    primary: Option<T>,
    secondary: Option<T>,
    spec: &ManualDnsSpec,
    validate_addr: F,
) -> Result<(), ValidationError>
where
    T: Copy + Eq,
    F: Fn(T, &'static str, &str) -> Result<(), ValidationError>,
{
    let primary = primary
        .ok_or_else(|| ValidationError::new(spec.primary_field, spec.missing_primary_msg))?;
    validate_addr(primary, spec.primary_field, spec.primary_label)?;
    if let Some(secondary) = secondary {
        validate_addr(secondary, spec.secondary_field, spec.secondary_label)?;
        if secondary == primary {
            return Err(ValidationError::new(
                spec.secondary_field,
                format!(
                    "{} に優先 DNS と同じアドレスは指定できません。",
                    spec.secondary_label
                ),
            ));
        }
    }
    Ok(())
}

/// プロファイルの全設定モード（IPv4/IPv6 の IP・DNS）が「変更しない」かどうかを返す。
pub fn is_all_unchanged(profile: &NetworkProfile) -> bool {
    profile.is_all_unchanged()
}

/// `NetworkProfile` 全体の入力妥当性を検証する。
pub fn validate_profile(profile: &NetworkProfile) -> Result<(), ValidationError> {
    validate_profile_id(&profile.id)?;
    validate_profile_name(&profile.name)?;
    validate_single_line_text(&profile.memo, "memo", "メモ")?;
    if let Some(guid) = &profile.preferred_adapter_guid {
        validate_adapter_guid(guid)?;
    }
    validate_ipv4_profile(&profile.ipv4)?;
    validate_ipv6_profile(&profile.ipv6)?;
    Ok(())
}

/// 通常権限のインポート／エクスポート／設定ファイルパスが安全なローカルファイルパスか検証する。
/// UNC・デバイスパス（`\\.\`, `\\?\`）・予約デバイス名（`CON`, `NUL` 等）・`..`・制御文字を拒否する。
pub fn validate_local_file_path(path: &Path) -> Result<PathBuf, ValidationError> {
    let raw = path.to_string_lossy();
    if raw.trim().is_empty() {
        return Err(ValidationError::new("path", "ファイルパスが空です。"));
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err(ValidationError::new(
            "path",
            "ファイルパスに制御文字が含まれています。",
        ));
    }
    if raw.starts_with(r"\\") || raw.starts_with("//") {
        return Err(ValidationError::new(
            "path",
            "UNC パスやデバイスパスは指定できません。",
        ));
    }
    if !path.is_absolute() {
        return Err(ValidationError::new("path", "絶対パスを指定してください。"));
    }
    for comp in path.components() {
        match comp {
            Component::ParentDir => {
                return Err(ValidationError::new(
                    "path",
                    "パスに親ディレクトリ参照 (..) は使用できません。",
                ));
            }
            Component::Normal(os) => {
                let s = os.to_string_lossy();
                if s.contains(':') {
                    return Err(ValidationError::new(
                        "path",
                        "パス要素に不正なコロン (ADS 等) が含まれています。",
                    ));
                }
                let stem = s
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .trim_end()
                    .to_ascii_uppercase();
                if is_windows_reserved_device_name(&stem) {
                    return Err(ValidationError::new(
                        "path",
                        "Windows 予約デバイス名はファイル名に使用できません。",
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(path.to_path_buf())
}

fn is_windows_reserved_device_name(upper_stem: &str) -> bool {
    matches!(
        upper_stem,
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
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ipv4_mask_prefix_conversion() {
        assert_eq!(
            ipv4_mask_to_prefix(Ipv4Addr::new(255, 255, 255, 0)),
            Some(24)
        );
        assert_eq!(
            ipv4_mask_to_prefix(Ipv4Addr::new(255, 255, 255, 128)),
            Some(25)
        );
        assert_eq!(ipv4_mask_to_prefix(Ipv4Addr::new(255, 0, 255, 0)), None);
        assert_eq!(
            prefix_to_ipv4_mask(24),
            Some(Ipv4Addr::new(255, 255, 255, 0))
        );
        assert_eq!(prefix_to_ipv4_mask(0), Some(Ipv4Addr::new(0, 0, 0, 0)));
        assert_eq!(
            prefix_to_ipv4_mask(32),
            Some(Ipv4Addr::new(255, 255, 255, 255))
        );
        assert_eq!(prefix_to_ipv4_mask(33), None);
    }

    #[test]
    fn test_ipv4_host_and_mask_rejects_network_broadcast_and_slash31_32() {
        let mask24 = Ipv4Addr::new(255, 255, 255, 0);
        assert!(validate_ipv4_host_and_mask(Ipv4Addr::new(192, 168, 1, 10), mask24).is_ok());
        assert!(validate_ipv4_host_and_mask(Ipv4Addr::new(192, 168, 1, 0), mask24).is_err());
        assert!(validate_ipv4_host_and_mask(Ipv4Addr::new(192, 168, 1, 255), mask24).is_err());
        assert!(validate_ipv4_host_and_mask(Ipv4Addr::new(127, 0, 0, 1), mask24).is_err());
        assert!(
            validate_ipv4_host_and_mask(
                Ipv4Addr::new(192, 168, 1, 1),
                Ipv4Addr::new(255, 255, 255, 254)
            )
            .is_err()
        );
        assert!(
            validate_ipv4_host_and_mask(
                Ipv4Addr::new(192, 168, 1, 1),
                Ipv4Addr::new(255, 255, 255, 255)
            )
            .is_err()
        );
    }

    #[test]
    fn test_ipv4_static_forbids_auto_dns_and_duplicate_dns() {
        let mut v4 = Ipv4Profile {
            ip_mode: Ipv4Mode::Static,
            address: Some(Ipv4Addr::new(192, 168, 1, 50)),
            subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
            gateway: Some(Ipv4Addr::new(192, 168, 1, 1)),
            dns_mode: DnsMode::Auto,
            primary_dns: None,
            secondary_dns: None,
        };
        assert_eq!(validate_ipv4_profile(&v4).unwrap_err().field, "v4_dns_mode");

        v4.dns_mode = DnsMode::Manual;
        v4.primary_dns = Some(Ipv4Addr::new(8, 8, 8, 8));
        v4.secondary_dns = Some(Ipv4Addr::new(8, 8, 8, 8));
        assert_eq!(validate_ipv4_profile(&v4).unwrap_err().field, "v4_dns2");

        v4.secondary_dns = Some(Ipv4Addr::new(1, 1, 1, 1));
        assert!(validate_ipv4_profile(&v4).is_ok());
    }

    #[test]
    fn test_ipv6_validation_allows_link_local_gw_only() {
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let ula: Ipv6Addr = "fd00::50".parse().unwrap();
        assert!(validate_ipv6_host_and_prefix(ll, 64).is_err());
        assert!(validate_ipv6_host_and_prefix(ula, 64).is_ok());
        assert!(validate_ipv6_gateway_or_dns(ll, "v6_gw", "GW").is_ok());
        assert!(validate_ipv6_gateway_or_dns(Ipv6Addr::LOCALHOST, "v6_gw", "GW").is_err());

        // 自ホストと同一の IPv6 ゲートウェイは拒否されること
        let same_gw = Ipv6Profile {
            ip_mode: Ipv6Mode::Static,
            address: Some(ula),
            prefix_length: Some(64),
            gateway: Some(ula),
            dns_mode: DnsMode::Unchanged,
            ..Default::default()
        };
        assert_eq!(validate_ipv6_profile(&same_gw).unwrap_err().field, "v6_gw");
    }

    #[test]
    fn test_validate_guid_and_local_file_path() {
        assert!(validate_adapter_guid("{12345678-1234-1234-1234-123456789ABC}").is_ok());
        assert!(validate_adapter_guid("12345678-1234-1234-1234-123456789ABC").is_err());
        assert!(validate_local_file_path(Path::new(r"C:\Temp\profiles.ini")).is_ok());
        assert!(validate_local_file_path(Path::new(r"\\server\share\a.ini")).is_err());
        assert!(validate_local_file_path(Path::new(r"\\.\C:\a.ini")).is_err());
        assert!(validate_local_file_path(Path::new(r"C:\Temp\CON.ini")).is_err());
        assert!(validate_local_file_path(Path::new(r"C:\Temp\..\a.ini")).is_err());
    }

    #[test]
    fn test_manual_dns_validation_errors_match_spec() {
        let v4_missing = Ipv4Profile {
            ip_mode: Ipv4Mode::Dhcp,
            dns_mode: DnsMode::Manual,
            primary_dns: None,
            secondary_dns: None,
            ..Default::default()
        };
        let err = validate_ipv4_profile(&v4_missing).unwrap_err();
        assert_eq!(err.field, "v4_dns1");
        assert_eq!(err.message, "IPv4 DNS 手動指定では優先 DNS が必須です。");

        let v6_missing = Ipv6Profile {
            ip_mode: Ipv6Mode::Auto,
            dns_mode: DnsMode::Manual,
            primary_dns: None,
            secondary_dns: None,
            ..Default::default()
        };
        let err = validate_ipv6_profile(&v6_missing).unwrap_err();
        assert_eq!(err.field, "v6_dns1");
        assert_eq!(err.message, "IPv6 DNS 手動指定では優先 DNSv6 が必須です。");

        let v6_dup = Ipv6Profile {
            ip_mode: Ipv6Mode::Auto,
            dns_mode: DnsMode::Manual,
            primary_dns: Some("2001:4860:4860::8888".parse().unwrap()),
            secondary_dns: Some("2001:4860:4860::8888".parse().unwrap()),
            ..Default::default()
        };
        let err = validate_ipv6_profile(&v6_dup).unwrap_err();
        assert_eq!(err.field, "v6_dns2");
        assert_eq!(
            err.message,
            "IPv6 代替 DNS に優先 DNS と同じアドレスは指定できません。"
        );
    }

    #[test]
    fn test_ipv4_gateway_host_network_broadcast_and_is_all_unchanged() {
        let mut v4 = Ipv4Profile {
            ip_mode: Ipv4Mode::Static,
            address: Some(Ipv4Addr::new(192, 168, 1, 50)),
            subnet_mask: Some(Ipv4Addr::new(255, 255, 255, 0)),
            gateway: Some(Ipv4Addr::new(192, 168, 1, 50)),
            dns_mode: DnsMode::Unchanged,
            primary_dns: None,
            secondary_dns: None,
        };
        assert_eq!(validate_ipv4_profile(&v4).unwrap_err().field, "v4_gw");

        v4.gateway = Some(Ipv4Addr::new(192, 168, 1, 0));
        assert_eq!(validate_ipv4_profile(&v4).unwrap_err().field, "v4_gw");

        v4.gateway = Some(Ipv4Addr::new(192, 168, 1, 255));
        assert_eq!(validate_ipv4_profile(&v4).unwrap_err().field, "v4_gw");

        // 別サブネットのゲートウェイはネットワーク/ブロードキャスト一致を誤拒否しない
        v4.gateway = Some(Ipv4Addr::new(10, 0, 0, 1));
        assert!(validate_ipv4_profile(&v4).is_ok());

        let mut prof = NetworkProfile::default();
        assert!(is_all_unchanged(&prof));
        assert!(prof.is_all_unchanged());

        prof.ipv4.ip_mode = Ipv4Mode::Dhcp;
        assert!(!is_all_unchanged(&prof));

        prof.ipv4.ip_mode = Ipv4Mode::Unchanged;
        prof.ipv6.dns_mode = DnsMode::Auto;
        assert!(!prof.is_all_unchanged());
    }
}
