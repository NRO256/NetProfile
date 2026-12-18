//! ドメインモデル定義（プロファイル・アダプタ・スナップショット・適用レポート）。

pub mod adapter;
pub mod dns_presets;
pub mod profile;

pub use adapter::{NetworkAdapterInfo, SnapshotRecord};
pub use dns_presets::{
    DNS_PRESET_MANUAL_INDEX, DNS_PRESET_MANUAL_LABEL, DnsPreset, PUBLIC_DNS_PRESETS,
    dns_preset_by_combo_index, ipv4_dns_preset_labels, ipv6_dns_preset_labels,
    match_ipv4_dns_preset, match_ipv4_dns_preset_str, match_ipv6_dns_preset,
    match_ipv6_dns_preset_str,
};
pub use profile::{
    ApplyReport, ApplyStepProgress, ApplyTask, DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode,
    Ipv6Profile, NetworkProfile,
};
