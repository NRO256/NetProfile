//! ドメインモデル定義（プロファイル・アダプタ・スナップショット・適用レポート）。

pub mod adapter;
pub mod profile;

pub use adapter::{NetworkAdapterInfo, SnapshotRecord};
pub use profile::{
    ApplyReport, ApplyStepProgress, ApplyTask, DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode,
    Ipv6Profile, NetworkProfile,
};
