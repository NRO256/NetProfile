//! 著名なパブリック DNS プリセット定義（IPv4・IPv6 共通）。

use std::net::{Ipv4Addr, Ipv6Addr};

/// コンボボックス先頭「手動入力」のインデックス。
pub const DNS_PRESET_MANUAL_INDEX: usize = 0;

/// コンボボックス先頭「手動入力」の表示名。
pub const DNS_PRESET_MANUAL_LABEL: &str = "手動入力";

/// パブリック DNS プリセット（1 事業者・1 ポリシーの IPv4/IPv6 ペア）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DnsPreset {
    pub name: &'static str,
    pub ipv4_label: &'static str,
    pub ipv4_primary: Ipv4Addr,
    pub ipv4_secondary: Ipv4Addr,
    pub ipv6_label: &'static str,
    pub ipv6_primary: Ipv6Addr,
    pub ipv6_secondary: Ipv6Addr,
}

/// 5 事業者・9 プリセット（コンボボックスインデックス 1〜9 に対応）。
pub const PUBLIC_DNS_PRESETS: [DnsPreset; 9] = [
    DnsPreset {
        name: "Google",
        ipv4_label: "Google (8.8.8.8)",
        ipv4_primary: Ipv4Addr::new(8, 8, 8, 8),
        ipv4_secondary: Ipv4Addr::new(8, 8, 4, 4),
        ipv6_label: "Google (2001:4860:4860::8888)",
        ipv6_primary: Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888),
        ipv6_secondary: Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8844),
    },
    DnsPreset {
        name: "Cloudflare",
        ipv4_label: "Cloudflare (1.1.1.1)",
        ipv4_primary: Ipv4Addr::new(1, 1, 1, 1),
        ipv4_secondary: Ipv4Addr::new(1, 0, 0, 1),
        ipv6_label: "Cloudflare (2606:4700:4700::1111)",
        ipv6_primary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111),
        ipv6_secondary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1001),
    },
    DnsPreset {
        name: "Cloudflare マルウェア対策",
        ipv4_label: "Cloudflare マルウェア対策 (1.1.1.2)",
        ipv4_primary: Ipv4Addr::new(1, 1, 1, 2),
        ipv4_secondary: Ipv4Addr::new(1, 0, 0, 2),
        ipv6_label: "Cloudflare マルウェア対策 (::1112)",
        ipv6_primary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1112),
        ipv6_secondary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1002),
    },
    DnsPreset {
        name: "Cloudflare ファミリー保護",
        ipv4_label: "Cloudflare ファミリー保護 (1.1.1.3)",
        ipv4_primary: Ipv4Addr::new(1, 1, 1, 3),
        ipv4_secondary: Ipv4Addr::new(1, 0, 0, 3),
        ipv6_label: "Cloudflare ファミリー保護 (::1113)",
        ipv6_primary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1113),
        ipv6_secondary: Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1003),
    },
    DnsPreset {
        name: "Quad9 セキュリティ",
        ipv4_label: "Quad9 セキュリティ (9.9.9.9)",
        ipv4_primary: Ipv4Addr::new(9, 9, 9, 9),
        ipv4_secondary: Ipv4Addr::new(149, 112, 112, 112),
        ipv6_label: "Quad9 セキュリティ (2620:fe::fe)",
        ipv6_primary: Ipv6Addr::new(0x2620, 0x00fe, 0, 0, 0, 0, 0, 0x00fe),
        ipv6_secondary: Ipv6Addr::new(0x2620, 0x00fe, 0, 0, 0, 0, 0, 0x0009),
    },
    DnsPreset {
        name: "OpenDNS Home",
        ipv4_label: "OpenDNS Home (208.67.222.222)",
        ipv4_primary: Ipv4Addr::new(208, 67, 222, 222),
        ipv4_secondary: Ipv4Addr::new(208, 67, 220, 220),
        ipv6_label: "OpenDNS Home (2620:119:35::35)",
        ipv6_primary: Ipv6Addr::new(0x2620, 0x0119, 0x0035, 0, 0, 0, 0, 0x0035),
        ipv6_secondary: Ipv6Addr::new(0x2620, 0x0119, 0x0053, 0, 0, 0, 0, 0x0053),
    },
    DnsPreset {
        name: "OpenDNS ファミリー保護",
        ipv4_label: "OpenDNS ファミリー保護 (208.67.222.123)",
        ipv4_primary: Ipv4Addr::new(208, 67, 222, 123),
        ipv4_secondary: Ipv4Addr::new(208, 67, 220, 123),
        ipv6_label: "OpenDNS ファミリー保護 (::123)",
        ipv6_primary: Ipv6Addr::new(0x2620, 0x0119, 0x0035, 0, 0, 0, 0, 0x0123),
        ipv6_secondary: Ipv6Addr::new(0x2620, 0x0119, 0x0053, 0, 0, 0, 0, 0x0123),
    },
    DnsPreset {
        name: "AdGuard 広告ブロック",
        ipv4_label: "AdGuard 広告ブロック (94.140.14.14)",
        ipv4_primary: Ipv4Addr::new(94, 140, 14, 14),
        ipv4_secondary: Ipv4Addr::new(94, 140, 15, 15),
        ipv6_label: "AdGuard 広告ブロック (::ad1:ff)",
        ipv6_primary: Ipv6Addr::new(0x2a10, 0x50c0, 0, 0, 0, 0, 0x0ad1, 0x00ff),
        ipv6_secondary: Ipv6Addr::new(0x2a10, 0x50c0, 0, 0, 0, 0, 0x0ad2, 0x00ff),
    },
    DnsPreset {
        name: "AdGuard ファミリー保護",
        ipv4_label: "AdGuard ファミリー保護 (94.140.14.15)",
        ipv4_primary: Ipv4Addr::new(94, 140, 14, 15),
        ipv4_secondary: Ipv4Addr::new(94, 140, 15, 16),
        ipv6_label: "AdGuard ファミリー保護 (::bad1:ff)",
        ipv6_primary: Ipv6Addr::new(0x2a10, 0x50c0, 0, 0, 0, 0, 0xbad1, 0x00ff),
        ipv6_secondary: Ipv6Addr::new(0x2a10, 0x50c0, 0, 0, 0, 0, 0xbad2, 0x00ff),
    },
];

/// IPv4 DNS 選択コンボボックス用の表示名一覧（先頭「手動入力」＋9 プリセット＝計 10 項目）を返す。
pub fn ipv4_dns_preset_labels() -> Vec<&'static str> {
    let mut labels = Vec::with_capacity(PUBLIC_DNS_PRESETS.len() + 1);
    labels.push(DNS_PRESET_MANUAL_LABEL);
    labels.extend(PUBLIC_DNS_PRESETS.iter().map(|p| p.ipv4_label));
    labels
}

/// IPv6 DNS 選択コンボボックス用の表示名一覧（先頭「手動入力」＋9 プリセット＝計 10 項目）を返す。
pub fn ipv6_dns_preset_labels() -> Vec<&'static str> {
    let mut labels = Vec::with_capacity(PUBLIC_DNS_PRESETS.len() + 1);
    labels.push(DNS_PRESET_MANUAL_LABEL);
    labels.extend(PUBLIC_DNS_PRESETS.iter().map(|p| p.ipv6_label));
    labels
}

/// コンボボックスの選択インデックス（0 = 手動入力, 1..=9 = プリセット）からプリセットを解決する。
pub fn dns_preset_by_combo_index(index: usize) -> Option<&'static DnsPreset> {
    if index == DNS_PRESET_MANUAL_INDEX {
        None
    } else {
        PUBLIC_DNS_PRESETS.get(index - 1)
    }
}

/// IPv4 優先・代替 DNS のペアが既知プリセットと完全一致する場合にコンボインデックス（1..=9）を返す。
/// 一致しない場合は `DNS_PRESET_MANUAL_INDEX` (0) を返す。
pub fn match_ipv4_dns_preset(primary: Option<Ipv4Addr>, secondary: Option<Ipv4Addr>) -> usize {
    let (Some(p), Some(s)) = (primary, secondary) else {
        return DNS_PRESET_MANUAL_INDEX;
    };
    PUBLIC_DNS_PRESETS
        .iter()
        .position(|preset| preset.ipv4_primary == p && preset.ipv4_secondary == s)
        .map_or(DNS_PRESET_MANUAL_INDEX, |idx| idx + 1)
}

/// IPv6 優先・代替 DNS のペアが既知プリセットと完全一致する場合にコンボインデックス（1..=9）を返す。
/// 一致しない場合は `DNS_PRESET_MANUAL_INDEX` (0) を返す。
pub fn match_ipv6_dns_preset(primary: Option<Ipv6Addr>, secondary: Option<Ipv6Addr>) -> usize {
    let (Some(p), Some(s)) = (primary, secondary) else {
        return DNS_PRESET_MANUAL_INDEX;
    };
    PUBLIC_DNS_PRESETS
        .iter()
        .position(|preset| preset.ipv6_primary == p && preset.ipv6_secondary == s)
        .map_or(DNS_PRESET_MANUAL_INDEX, |idx| idx + 1)
}

/// IPv4 DNS 入力文字列ペアを `Ipv4Addr` としてパースし、一致するプリセットのコンボインデックスを返す。
pub fn match_ipv4_dns_preset_str(primary: &str, secondary: &str) -> usize {
    let p = primary.trim().parse::<Ipv4Addr>().ok();
    let s = secondary.trim().parse::<Ipv4Addr>().ok();
    match_ipv4_dns_preset(p, s)
}

/// IPv6 DNS 入力文字列ペアを `Ipv6Addr` としてパース（短縮・非短縮の表記揺れを吸収）し、一致するプリセットのコンボインデックスを返す。
pub fn match_ipv6_dns_preset_str(primary: &str, secondary: &str) -> usize {
    let p = primary.trim().parse::<Ipv6Addr>().ok();
    let s = secondary.trim().parse::<Ipv6Addr>().ok();
    match_ipv6_dns_preset(p, s)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::model::{DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile};
    use crate::validation::{validate_ipv4_profile, validate_ipv6_profile};

    #[test]
    fn test_preset_count_labels_and_index_lookup() {
        let v4_labels = ipv4_dns_preset_labels();
        let v6_labels = ipv6_dns_preset_labels();
        assert_eq!(PUBLIC_DNS_PRESETS.len(), 9);
        assert_eq!(v4_labels.len(), 10);
        assert_eq!(v6_labels.len(), 10);
        assert_eq!(v4_labels[0], DNS_PRESET_MANUAL_LABEL);
        assert_eq!(v6_labels[0], DNS_PRESET_MANUAL_LABEL);

        assert!(dns_preset_by_combo_index(0).is_none());
        for idx in 1..=9 {
            let preset = dns_preset_by_combo_index(idx).expect("valid preset index");
            assert_eq!(v4_labels[idx], preset.ipv4_label);
            assert_eq!(v6_labels[idx], preset.ipv6_label);
        }
        assert!(dns_preset_by_combo_index(10).is_none());
    }

    #[test]
    fn test_all_presets_pass_validation_and_have_no_duplicates() {
        let mut seen_v4_pairs = HashSet::new();
        let mut seen_v6_pairs = HashSet::new();
        let mut seen_v4_labels = HashSet::new();
        let mut seen_v6_labels = HashSet::new();

        for (i, preset) in PUBLIC_DNS_PRESETS.iter().enumerate() {
            assert!(
                seen_v4_pairs.insert((preset.ipv4_primary, preset.ipv4_secondary)),
                "duplicate IPv4 preset pair at {i}"
            );
            assert!(
                seen_v6_pairs.insert((preset.ipv6_primary, preset.ipv6_secondary)),
                "duplicate IPv6 preset pair at {i}"
            );
            assert!(
                seen_v4_labels.insert(preset.ipv4_label),
                "duplicate IPv4 label at {i}"
            );
            assert!(
                seen_v6_labels.insert(preset.ipv6_label),
                "duplicate IPv6 label at {i}"
            );

            let v4 = Ipv4Profile {
                ip_mode: Ipv4Mode::Dhcp,
                dns_mode: DnsMode::Manual,
                primary_dns: Some(preset.ipv4_primary),
                secondary_dns: Some(preset.ipv4_secondary),
                ..Default::default()
            };
            assert!(
                validate_ipv4_profile(&v4).is_ok(),
                "IPv4 preset {} failed validation",
                preset.name
            );

            let v6 = Ipv6Profile {
                ip_mode: Ipv6Mode::Auto,
                dns_mode: DnsMode::Manual,
                primary_dns: Some(preset.ipv6_primary),
                secondary_dns: Some(preset.ipv6_secondary),
                ..Default::default()
            };
            assert!(
                validate_ipv6_profile(&v6).is_ok(),
                "IPv6 preset {} failed validation",
                preset.name
            );

            assert_eq!(
                match_ipv4_dns_preset(Some(preset.ipv4_primary), Some(preset.ipv4_secondary)),
                i + 1
            );
            assert_eq!(
                match_ipv6_dns_preset(Some(preset.ipv6_primary), Some(preset.ipv6_secondary)),
                i + 1
            );
        }
    }

    #[test]
    fn test_preset_exact_official_addresses() {
        let expected_v4 = [
            ("8.8.8.8", "8.8.4.4"),
            ("1.1.1.1", "1.0.0.1"),
            ("1.1.1.2", "1.0.0.2"),
            ("1.1.1.3", "1.0.0.3"),
            ("9.9.9.9", "149.112.112.112"),
            ("208.67.222.222", "208.67.220.220"),
            ("208.67.222.123", "208.67.220.123"),
            ("94.140.14.14", "94.140.15.15"),
            ("94.140.14.15", "94.140.15.16"),
        ];
        let expected_v6 = [
            ("2001:4860:4860::8888", "2001:4860:4860::8844"),
            ("2606:4700:4700::1111", "2606:4700:4700::1001"),
            ("2606:4700:4700::1112", "2606:4700:4700::1002"),
            ("2606:4700:4700::1113", "2606:4700:4700::1003"),
            ("2620:fe::fe", "2620:fe::9"),
            ("2620:119:35::35", "2620:119:53::53"),
            ("2620:119:35::123", "2620:119:53::123"),
            ("2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"),
            ("2a10:50c0::bad1:ff", "2a10:50c0::bad2:ff"),
        ];
        for (idx, preset) in PUBLIC_DNS_PRESETS.iter().enumerate() {
            assert_eq!(preset.ipv4_primary.to_string(), expected_v4[idx].0);
            assert_eq!(preset.ipv4_secondary.to_string(), expected_v4[idx].1);
            assert_eq!(preset.ipv6_primary.to_string(), expected_v6[idx].0);
            assert_eq!(preset.ipv6_secondary.to_string(), expected_v6[idx].1);
        }
    }

    #[test]
    fn test_match_str_handles_ipv6_expanded_form_and_mismatches() {
        // IPv6 非短縮形・大文字・前後空白でも値比較で一致する
        assert_eq!(
            match_ipv6_dns_preset_str(
                " 2001:4860:4860:0000:0000:0000:0000:8888 ",
                "2001:4860:4860:0:0:0:0:8844"
            ),
            1
        );
        assert_eq!(
            match_ipv6_dns_preset_str("2A10:50C0:0:0:0:0:AD1:FF", "2a10:50c0:0000::0ad2:00ff"),
            8
        );
        // 優先のみ一致・代替が空・順序逆転・不正形式はすべて手動入力(0)
        assert_eq!(match_ipv4_dns_preset_str("8.8.8.8", ""), 0);
        assert_eq!(match_ipv4_dns_preset_str("8.8.4.4", "8.8.8.8"), 0);
        assert_eq!(match_ipv4_dns_preset_str("8.8.8.8", "1.1.1.1"), 0);
        assert_eq!(match_ipv4_dns_preset_str("invalid", "8.8.4.4"), 0);
        assert_eq!(
            match_ipv6_dns_preset_str("2001:4860:4860::8888", ""),
            DNS_PRESET_MANUAL_INDEX
        );
        assert_eq!(
            match_ipv6_dns_preset_str("2001:4860:4860::8844", "2001:4860:4860::8888"),
            DNS_PRESET_MANUAL_INDEX
        );
    }
}
