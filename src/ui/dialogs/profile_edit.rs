//! プロファイル作成・編集モーダルダイアログ。

use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use netprofile_lib::config::profile_from_adapter;
use netprofile_lib::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkAdapterInfo, NetworkProfile,
    dns_preset_by_combo_index, ipv4_dns_preset_labels, ipv6_dns_preset_labels,
    match_ipv4_dns_preset, match_ipv4_dns_preset_str, match_ipv6_dns_preset,
    match_ipv6_dns_preset_str,
};
use netprofile_lib::validation::validate_profile;

use super::super::a11y::notify_screen_reader;
use super::super::ffi::{
    BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CB_SETCURSEL, CB_SETDROPPEDWIDTH, CBN_SELCHANGE,
    CBS_DROPDOWNLIST, CBS_HASSTRINGS, EM_SETCUEBANNER, EM_SETLIMITTEXT, EM_SETSEL, EN_CHANGE,
    ES_AUTOHSCROLL, ES_LEFT, EnableWindow, GetFocus, HFONT, HWND, IDCANCEL, IDOK, SS_LEFT,
    SS_NOPREFIX, SendMessageW, SetFocus, WS_EX_CLIENTEDGE, WS_GROUP, WS_TABSTOP, WS_VSCROLL,
};
use super::super::helpers::{get_window_dpi, get_window_text, scale_dpi, set_window_text, to_wide};
use super::modal::{
    ControlSpec, ModalCommandResult, ModalHandler, add_combo_items, create_modal_window,
    get_combo_sel, make_control, run_modal_loop,
};

const IDC_ED_NAME: u16 = 4001;
const IDC_ED_ADAPTER: u16 = 4002;
const IDC_ED_MEMO: u16 = 4003;
const IDC_ED_V4_MODE: u16 = 4010;
const IDC_ED_V4_ADDR: u16 = 4011;
const IDC_ED_V4_MASK: u16 = 4012;
const IDC_ED_V4_GW: u16 = 4013;
const IDC_ED_V4_DNS_MODE: u16 = 4014;
const IDC_ED_V4_DNS1: u16 = 4015;
const IDC_ED_V4_DNS2: u16 = 4016;
const IDC_ED_V4_DNS_PRESET: u16 = 4017;
const IDC_ED_V6_MODE: u16 = 4020;
const IDC_ED_V6_ADDR: u16 = 4021;
const IDC_ED_V6_PREFIX: u16 = 4022;
const IDC_ED_V6_GW: u16 = 4023;
const IDC_ED_V6_DNS_MODE: u16 = 4024;
const IDC_ED_V6_DNS1: u16 = 4025;
const IDC_ED_V6_DNS2: u16 = 4026;
const IDC_ED_V6_DNS_PRESET: u16 = 4027;
const IDC_ED_BTN_IMPORT_CUR: u16 = 4030;

// 96 DPI 基準レイアウト定数（境界テストでも参照）
const DLG_CLIENT_W: i32 = 764;
const DLG_CLIENT_H: i32 = 568;
const BASIC_LABEL_X: i32 = 14;
const BASIC_LABEL_W: i32 = 130;
const BASIC_INPUT_X: i32 = 150;
const BASIC_INPUT_W: i32 = 600;
const GROUP_X: i32 = 14;
const GROUP_W: i32 = 736;
const GROUP_H: i32 = 196;
const V4_GROUP_Y: i32 = 112;
const V6_GROUP_Y: i32 = 318;
const LEFT_LABEL_X: i32 = 26;
const LEFT_LABEL_W: i32 = 114;
const LEFT_INPUT_X: i32 = 144;
const LEFT_INPUT_W: i32 = 206;
const RIGHT_LABEL_X: i32 = 366;
const RIGHT_LABEL_W: i32 = 116;
const RIGHT_INPUT_X: i32 = 486;
const RIGHT_INPUT_W: i32 = 252;
const RIGHT_HINT_W: i32 = 372;
const DNS_PRESET_DROPPED_MIN_W: i32 = 320;
const FOOTER_Y: i32 = 524;
const FOOTER_H: i32 = 30;
const BTN_IMPORT_RECT: (i32, i32, i32, i32) = (14, FOOTER_Y, 190, FOOTER_H);
const BTN_SAVE_RECT: (i32, i32, i32, i32) = (552, FOOTER_Y, 94, FOOTER_H);
const BTN_CANCEL_RECT: (i32, i32, i32, i32) = (654, FOOTER_Y, 96, FOOTER_H);

const PROFILE_EDIT_ACCEL_LABELS: [&str; 22] = [
    "プロファイル名(&N):",
    "対象アダプタ(&A):",
    "メモ(&M):",
    "現在設定を取り込む(&G)",
    "保存(&S)",
    "キャンセル(&C)",
    "IPv4 モード(&4):",
    "IPv4 アドレス(&I):",
    "サブネットマスク(&K):",
    "ゲートウェイ(&W):",
    "DNS モード(&D):",
    "DNS 選択(&R):",
    "優先 DNS(&1):",
    "代替 DNS(&2):",
    "IPv6 モード(&6):",
    "IPv6 アドレス(&V):",
    "プレフィックス長(&P):",
    "ゲートウェイ(&Y):",
    "DNSv6 モード(&E):",
    "DNSv6 選択(&T):",
    "優先 DNSv6(&3):",
    "代替 DNSv6(&5):",
];

fn find_missing_adapter_guid(
    initial: &NetworkProfile,
    adapters: &[NetworkAdapterInfo],
) -> Option<String> {
    let guid = initial.preferred_adapter_guid.as_deref()?;
    let exists = adapters
        .iter()
        .any(|a| a.adapter_guid.eq_ignore_ascii_case(guid));
    if exists { None } else { Some(guid.to_string()) }
}

fn resolve_selected_adapter_guid(
    combo_sel: usize,
    adapters: &[NetworkAdapterInfo],
    missing_adapter_guid: Option<&str>,
) -> Option<String> {
    if combo_sel == 0 {
        return None;
    }
    if let Some(adapter) = adapters.get(combo_sel - 1) {
        return Some(adapter.adapter_guid.clone());
    }
    if combo_sel == adapters.len() + 1 {
        return missing_adapter_guid.map(ToString::to_string);
    }
    None
}

fn configure_edit(hwnd: HWND, max_chars: usize, cue: &str) {
    if hwnd == 0 {
        return;
    }
    let cue_w = to_wide(cue);
    // SAFETY: EDIT の文字数上限と Cue Banner を設定する。
    unsafe {
        SendMessageW(hwnd, EM_SETLIMITTEXT, max_chars, 0);
        SendMessageW(hwnd, EM_SETCUEBANNER, 0, cue_w.as_ptr() as isize);
    }
}

const fn ipv4_mode_to_index(mode: Ipv4Mode) -> usize {
    match mode {
        Ipv4Mode::Unchanged => 0,
        Ipv4Mode::Dhcp => 1,
        Ipv4Mode::Static => 2,
    }
}

const fn index_to_ipv4_mode(idx: usize) -> Ipv4Mode {
    match idx {
        1 => Ipv4Mode::Dhcp,
        2 => Ipv4Mode::Static,
        _ => Ipv4Mode::Unchanged,
    }
}

const fn ipv6_mode_to_index(mode: Ipv6Mode) -> usize {
    match mode {
        Ipv6Mode::Unchanged => 0,
        Ipv6Mode::Auto => 1,
        Ipv6Mode::Static => 2,
    }
}

const fn index_to_ipv6_mode(idx: usize) -> Ipv6Mode {
    match idx {
        1 => Ipv6Mode::Auto,
        2 => Ipv6Mode::Static,
        _ => Ipv6Mode::Unchanged,
    }
}

const fn dns_mode_to_index(mode: DnsMode) -> usize {
    match mode {
        DnsMode::Unchanged => 0,
        DnsMode::Auto => 1,
        DnsMode::Manual => 2,
    }
}

const fn index_to_dns_mode(idx: usize) -> DnsMode {
    match idx {
        1 => DnsMode::Auto,
        2 => DnsMode::Manual,
        _ => DnsMode::Unchanged,
    }
}

fn parse_opt_addr<T: FromStr>(
    hwnd: HWND,
    field: &'static str,
    label: &str,
    proto: &str,
) -> Result<Option<T>, (&'static str, String)> {
    let s = get_window_text(hwnd).trim().to_string();
    if s.is_empty() {
        Ok(None)
    } else {
        s.parse::<T>()
            .map(Some)
            .map_err(|_| (field, format!("{label} の {proto} 形式が不正です。")))
    }
}

struct ProfileEditHandler<'a> {
    profile_id: String,
    adapters: &'a [NetworkAdapterInfo],
    missing_adapter_guid: Option<String>,
    current_adapter: Option<&'a NetworkAdapterInfo>,
    pending_confirm_profile: Option<NetworkProfile>,
    result: Option<NetworkProfile>,
    done: bool,

    h_name: HWND,
    h_adapter: HWND,
    h_memo: HWND,
    h_v4_mode: HWND,
    h_v4_addr: HWND,
    h_v4_mask: HWND,
    h_v4_gw: HWND,
    h_v4_dns_mode: HWND,
    h_v4_dns_preset: HWND,
    h_v4_dns1: HWND,
    h_v4_dns2: HWND,
    h_v4_dns_hint: HWND,
    h_v6_mode: HWND,
    h_v6_addr: HWND,
    h_v6_prefix: HWND,
    h_v6_gw: HWND,
    h_v6_dns_mode: HWND,
    h_v6_dns_preset: HWND,
    h_v6_dns1: HWND,
    h_v6_dns2: HWND,
}

impl ProfileEditHandler<'_> {
    fn sync_enabled_fields(&self, dlg: HWND, announce_correction: bool) {
        let v4_static = index_to_ipv4_mode(get_combo_sel(self.h_v4_mode)) == Ipv4Mode::Static;
        let v4_dns_mode = index_to_dns_mode(get_combo_sel(self.h_v4_dns_mode));
        // 仕様書 §5.1: IPv4 Static 選択時に DNS Auto(1) が選ばれていたら Manual(2) へ自動補正
        if v4_static && v4_dns_mode == DnsMode::Auto {
            // SAFETY: コンボ選択を Manual(2) へ補正。
            unsafe {
                SendMessageW(
                    self.h_v4_dns_mode,
                    CB_SETCURSEL,
                    dns_mode_to_index(DnsMode::Manual),
                    0,
                );
            }
            if announce_correction {
                set_window_text(
                    self.h_v4_dns_hint,
                    "※固定IPのためDNSを手動へ自動変更しました",
                );
                notify_screen_reader(
                    dlg,
                    "IPv4 固定設定のため DNS モードを手動指定へ変更しました。",
                );
            }
        } else if announce_correction {
            set_window_text(self.h_v4_dns_hint, "※固定IP時はDNS自動不可");
        }
        let v4_dns_manual = index_to_dns_mode(get_combo_sel(self.h_v4_dns_mode)) == DnsMode::Manual;

        let v6_static = index_to_ipv6_mode(get_combo_sel(self.h_v6_mode)) == Ipv6Mode::Static;
        let v6_dns_manual = index_to_dns_mode(get_combo_sel(self.h_v6_dns_mode)) == DnsMode::Manual;

        let controls = [
            (self.h_v4_addr, v4_static),
            (self.h_v4_mask, v4_static),
            (self.h_v4_gw, v4_static),
            (self.h_v4_dns_preset, v4_dns_manual),
            (self.h_v4_dns1, v4_dns_manual),
            (self.h_v4_dns2, v4_dns_manual),
            (self.h_v6_addr, v6_static),
            (self.h_v6_prefix, v6_static),
            (self.h_v6_gw, v6_static),
            (self.h_v6_dns_preset, v6_dns_manual),
            (self.h_v6_dns1, v6_dns_manual),
            (self.h_v6_dns2, v6_dns_manual),
        ];

        // SAFETY: フォーカスが無効化対象にあれば h_name へ退避してから EnableWindow する。
        unsafe {
            let focused = GetFocus();
            for (h, en) in controls {
                if !en && focused == h {
                    SetFocus(self.h_name);
                }
                EnableWindow(h, if en { 1 } else { 0 });
            }
        }
    }

    fn populate_from_profile(&self, dlg: HWND, p: &NetworkProfile) {
        set_window_text(self.h_name, &p.name);
        set_window_text(self.h_memo, &p.memo);

        let adapter_sel = p
            .preferred_adapter_guid
            .as_deref()
            .and_then(|g| {
                self.adapters
                    .iter()
                    .position(|a| a.adapter_guid.eq_ignore_ascii_case(g))
                    .map(|idx| idx + 1)
                    .or_else(|| {
                        self.missing_adapter_guid
                            .as_deref()
                            .filter(|mg| mg.eq_ignore_ascii_case(g))
                            .map(|_| self.adapters.len() + 1)
                    })
            })
            .unwrap_or(0);
        // SAFETY: ComboBox 選択反映。
        unsafe {
            SendMessageW(self.h_adapter, CB_SETCURSEL, adapter_sel, 0);
            SendMessageW(
                self.h_v4_mode,
                CB_SETCURSEL,
                ipv4_mode_to_index(p.ipv4.ip_mode),
                0,
            );
            SendMessageW(
                self.h_v4_dns_mode,
                CB_SETCURSEL,
                dns_mode_to_index(p.ipv4.dns_mode),
                0,
            );
            SendMessageW(
                self.h_v6_mode,
                CB_SETCURSEL,
                ipv6_mode_to_index(p.ipv6.ip_mode),
                0,
            );
            SendMessageW(
                self.h_v6_dns_mode,
                CB_SETCURSEL,
                dns_mode_to_index(p.ipv6.dns_mode),
                0,
            );
        }

        set_window_text(
            self.h_v4_addr,
            &p.ipv4.address.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_mask,
            &p.ipv4
                .subnet_mask
                .map(|a| a.to_string())
                .unwrap_or_else(|| "255.255.255.0".to_string()),
        );
        set_window_text(
            self.h_v4_gw,
            &p.ipv4.gateway.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_dns1,
            &p.ipv4
                .primary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );
        set_window_text(
            self.h_v4_dns2,
            &p.ipv4
                .secondary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );

        set_window_text(
            self.h_v6_addr,
            &p.ipv6.address.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_prefix,
            &p.ipv6
                .prefix_length
                .map(|v| v.to_string())
                .unwrap_or_else(|| "64".to_string()),
        );
        set_window_text(
            self.h_v6_gw,
            &p.ipv6.gateway.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_dns1,
            &p.ipv6
                .primary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );
        set_window_text(
            self.h_v6_dns2,
            &p.ipv6
                .secondary_dns
                .map(|a| a.to_string())
                .unwrap_or_default(),
        );

        let v4_preset = match_ipv4_dns_preset(p.ipv4.primary_dns, p.ipv4.secondary_dns);
        let v6_preset = match_ipv6_dns_preset(p.ipv6.primary_dns, p.ipv6.secondary_dns);
        // SAFETY: DNS プリセットコンボの初期選択を既存値と同期する。
        unsafe {
            SendMessageW(self.h_v4_dns_preset, CB_SETCURSEL, v4_preset, 0);
            SendMessageW(self.h_v6_dns_preset, CB_SETCURSEL, v6_preset, 0);
        }

        self.sync_enabled_fields(dlg, false);
    }

    fn sync_v4_dns_preset_from_edits(&self) {
        let p = get_window_text(self.h_v4_dns1);
        let s = get_window_text(self.h_v4_dns2);
        let target = match_ipv4_dns_preset_str(&p, &s);
        if get_combo_sel(self.h_v4_dns_preset) != target {
            // SAFETY: 入力欄と一致するプリセット位置へコンボ選択を同期する。
            unsafe {
                SendMessageW(self.h_v4_dns_preset, CB_SETCURSEL, target, 0);
            }
        }
    }

    fn sync_v6_dns_preset_from_edits(&self) {
        let p = get_window_text(self.h_v6_dns1);
        let s = get_window_text(self.h_v6_dns2);
        let target = match_ipv6_dns_preset_str(&p, &s);
        if get_combo_sel(self.h_v6_dns_preset) != target {
            // SAFETY: 入力欄と一致するプリセット位置へコンボ選択を同期する。
            unsafe {
                SendMessageW(self.h_v6_dns_preset, CB_SETCURSEL, target, 0);
            }
        }
    }

    fn focus_field(&self, field: &str) {
        let target = match field {
            "name" => self.h_name,
            "memo" => self.h_memo,
            "v4_addr" => self.h_v4_addr,
            "v4_mask" => self.h_v4_mask,
            "v4_gw" => self.h_v4_gw,
            "v4_dns_mode" => self.h_v4_dns_mode,
            "v4_dns1" => self.h_v4_dns1,
            "v4_dns2" => self.h_v4_dns2,
            "v6_addr" => self.h_v6_addr,
            "v6_prefix" => self.h_v6_prefix,
            "v6_gw" => self.h_v6_gw,
            "v6_dns1" => self.h_v6_dns1,
            "v6_dns2" => self.h_v6_dns2,
            _ => self.h_name,
        };
        // SAFETY: エラー欄へフォーカス移動＋全選択。
        unsafe {
            SetFocus(target);
            SendMessageW(target, EM_SETSEL, 0, -1);
        }
    }

    fn try_collect(&self) -> Result<NetworkProfile, (&'static str, String)> {
        let name = get_window_text(self.h_name).trim().to_string();
        let memo = get_window_text(self.h_memo).trim().to_string();
        let adapter_sel = get_combo_sel(self.h_adapter);
        let preferred_adapter_guid = resolve_selected_adapter_guid(
            adapter_sel,
            self.adapters,
            self.missing_adapter_guid.as_deref(),
        );

        let v4_ip_mode = index_to_ipv4_mode(get_combo_sel(self.h_v4_mode));
        let v4_dns_mode = index_to_dns_mode(get_combo_sel(self.h_v4_dns_mode));

        let (v4_addr, v4_mask, v4_gw) = if v4_ip_mode == Ipv4Mode::Static {
            (
                parse_opt_addr::<Ipv4Addr>(self.h_v4_addr, "v4_addr", "IPv4 アドレス", "IPv4")?,
                parse_opt_addr::<Ipv4Addr>(
                    self.h_v4_mask,
                    "v4_mask",
                    "IPv4 サブネットマスク",
                    "IPv4",
                )?,
                parse_opt_addr::<Ipv4Addr>(
                    self.h_v4_gw,
                    "v4_gw",
                    "IPv4 デフォルトゲートウェイ",
                    "IPv4",
                )?,
            )
        } else {
            (None, None, None)
        };
        let (v4_dns1, v4_dns2) = if v4_dns_mode == DnsMode::Manual {
            (
                parse_opt_addr::<Ipv4Addr>(self.h_v4_dns1, "v4_dns1", "IPv4 優先 DNS", "IPv4")?,
                parse_opt_addr::<Ipv4Addr>(self.h_v4_dns2, "v4_dns2", "IPv4 代替 DNS", "IPv4")?,
            )
        } else {
            (None, None)
        };

        let v6_ip_mode = index_to_ipv6_mode(get_combo_sel(self.h_v6_mode));
        let v6_dns_mode = index_to_dns_mode(get_combo_sel(self.h_v6_dns_mode));

        let (v6_addr, v6_prefix, v6_gw) = if v6_ip_mode == Ipv6Mode::Static {
            let pref_s = get_window_text(self.h_v6_prefix).trim().to_string();
            let pref = if pref_s.is_empty() {
                None
            } else {
                Some(pref_s.parse::<u8>().map_err(|_| {
                    (
                        "v6_prefix",
                        "IPv6 プレフィックス長は 1〜128 の数値で入力してください。".to_string(),
                    )
                })?)
            };
            (
                parse_opt_addr::<Ipv6Addr>(self.h_v6_addr, "v6_addr", "IPv6 アドレス", "IPv6")?,
                pref,
                parse_opt_addr::<Ipv6Addr>(
                    self.h_v6_gw,
                    "v6_gw",
                    "IPv6 デフォルトゲートウェイ",
                    "IPv6",
                )?,
            )
        } else {
            (None, None, None)
        };
        let (v6_dns1, v6_dns2) = if v6_dns_mode == DnsMode::Manual {
            (
                parse_opt_addr::<Ipv6Addr>(self.h_v6_dns1, "v6_dns1", "IPv6 優先 DNS", "IPv6")?,
                parse_opt_addr::<Ipv6Addr>(self.h_v6_dns2, "v6_dns2", "IPv6 代替 DNS", "IPv6")?,
            )
        } else {
            (None, None)
        };

        let prof = NetworkProfile {
            id: self.profile_id.clone(),
            name,
            preferred_adapter_guid,
            memo,
            ipv4: Ipv4Profile {
                ip_mode: v4_ip_mode,
                address: v4_addr,
                subnet_mask: v4_mask,
                gateway: v4_gw,
                dns_mode: v4_dns_mode,
                primary_dns: v4_dns1,
                secondary_dns: v4_dns2,
            },
            ipv6: Ipv6Profile {
                ip_mode: v6_ip_mode,
                address: v6_addr,
                prefix_length: v6_prefix,
                gateway: v6_gw,
                dns_mode: v6_dns_mode,
                primary_dns: v6_dns1,
                secondary_dns: v6_dns2,
            },
        };

        validate_profile(&prof).map_err(|e| (e.field, e.message))?;
        Ok(prof)
    }
}

impl ModalHandler for ProfileEditHandler<'_> {
    fn on_command(&mut self, dlg: HWND, ctrl_id: u16, notify_code: u16) -> ModalCommandResult {
        if notify_code == CBN_SELCHANGE {
            if matches!(
                ctrl_id,
                IDC_ED_V4_MODE | IDC_ED_V4_DNS_MODE | IDC_ED_V6_MODE | IDC_ED_V6_DNS_MODE
            ) {
                self.sync_enabled_fields(dlg, true);
                return ModalCommandResult::Handled;
            }
            if ctrl_id == IDC_ED_V4_DNS_PRESET {
                let sel = get_combo_sel(self.h_v4_dns_preset);
                if let Some(preset) = dns_preset_by_combo_index(sel) {
                    set_window_text(self.h_v4_dns1, &preset.ipv4_primary.to_string());
                    set_window_text(self.h_v4_dns2, &preset.ipv4_secondary.to_string());
                    notify_screen_reader(
                        dlg,
                        &format!("IPv4 DNS に {} を設定しました。", preset.name),
                    );
                }
                return ModalCommandResult::Handled;
            }
            if ctrl_id == IDC_ED_V6_DNS_PRESET {
                let sel = get_combo_sel(self.h_v6_dns_preset);
                if let Some(preset) = dns_preset_by_combo_index(sel) {
                    set_window_text(self.h_v6_dns1, &preset.ipv6_primary.to_string());
                    set_window_text(self.h_v6_dns2, &preset.ipv6_secondary.to_string());
                    notify_screen_reader(
                        dlg,
                        &format!("IPv6 DNS に {} を設定しました。", preset.name),
                    );
                }
                return ModalCommandResult::Handled;
            }
        }
        if notify_code == EN_CHANGE {
            if matches!(ctrl_id, IDC_ED_V4_DNS1 | IDC_ED_V4_DNS2) {
                self.sync_v4_dns_preset_from_edits();
                return ModalCommandResult::Handled;
            }
            if matches!(ctrl_id, IDC_ED_V6_DNS1 | IDC_ED_V6_DNS2) {
                self.sync_v6_dns_preset_from_edits();
                return ModalCommandResult::Handled;
            }
        }
        if ctrl_id == IDC_ED_BTN_IMPORT_CUR {
            if let Some(adapter) = self.current_adapter {
                let current_name = get_window_text(self.h_name);
                let name = if current_name.trim().is_empty() {
                    adapter.friendly_name.clone()
                } else {
                    current_name
                };
                let current_memo = get_window_text(self.h_memo);
                let mut imported = profile_from_adapter(self.profile_id.clone(), name, adapter);
                if !current_memo.trim().is_empty() {
                    imported.memo = current_memo;
                }
                self.populate_from_profile(dlg, &imported);
            }
            return ModalCommandResult::Handled;
        }
        if ctrl_id == IDOK as u16 {
            return match self.try_collect() {
                Ok(profile) => {
                    if profile.is_all_unchanged() {
                        self.pending_confirm_profile = Some(profile);
                        return ModalCommandResult::ConfirmThenCommit {
                            title: "保存の確認",
                            message: "IPv4・IPv6・DNS のすべての設定が「変更しない」になっています。\r\nこのままプロファイルを保存しますか？".to_string(),
                        };
                    }
                    self.result = Some(profile);
                    self.done = true;
                    ModalCommandResult::Handled
                }
                Err((field, msg)) => ModalCommandResult::ShowValidationError {
                    title: "入力エラー",
                    message: msg,
                    focus_field: field,
                },
            };
        }
        ModalCommandResult::Unhandled
    }

    fn focus_field_by_name(&mut self, field: &'static str) {
        self.focus_field(field);
    }

    fn on_confirm_accepted(&mut self) {
        self.result = self.pending_confirm_profile.take();
        self.done = true;
    }

    fn is_done(&self) -> bool {
        self.done
    }

    fn mark_cancel(&mut self) {
        self.pending_confirm_profile = None;
        self.result = None;
        self.done = true;
    }
}

struct DialogBuilder {
    dlg: HWND,
    font: HFONT,
    dpi: u32,
}

impl DialogBuilder {
    fn s(&self, v: i32) -> i32 {
        scale_dpi(v, self.dpi)
    }

    fn ctrl(
        &self,
        class: &str,
        text: &str,
        style: u32,
        ex_style: u32,
        id: usize,
        rect: (i32, i32, i32, i32),
    ) -> HWND {
        make_control(&ControlSpec {
            parent: self.dlg,
            font: self.font,
            class,
            text,
            style,
            ex_style,
            id,
            x: self.s(rect.0),
            y: self.s(rect.1),
            w: self.s(rect.2),
            h: self.s(rect.3),
        })
    }

    fn label(&self, text: &str, style: u32, x: i32, y: i32, w: i32) -> HWND {
        self.ctrl("STATIC", text, style, 0, 0, (x, y, w, 22))
    }

    fn edit(&self, id: u16, extra_style: u32, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.ctrl(
            "EDIT",
            "",
            ES_LEFT | ES_AUTOHSCROLL | WS_TABSTOP | extra_style,
            WS_EX_CLIENTEDGE,
            id as usize,
            (x, y, w, h),
        )
    }

    fn combo(&self, id: u16, extra_style: u32, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.ctrl(
            "COMBOBOX",
            "",
            CBS_DROPDOWNLIST | CBS_HASSTRINGS | WS_TABSTOP | extra_style,
            0,
            id as usize,
            (x, y, w, h),
        )
    }

    fn group(&self, title: &str, x: i32, y: i32, w: i32, h: i32) {
        self.ctrl("BUTTON", title, BS_GROUPBOX | WS_GROUP, 0, 0, (x, y, w, h));
    }

    fn button(&self, id: usize, text: &str, style: u32, rect: (i32, i32, i32, i32)) -> HWND {
        self.ctrl("BUTTON", text, style | WS_TABSTOP, 0, id, rect)
    }

    fn labeled_ip_edit(
        &self,
        label: &str,
        id: u16,
        lbl_col: (i32, i32),
        edit_col: (i32, i32),
        y: i32,
    ) -> HWND {
        self.label(label, SS_LEFT, lbl_col.0, y + 4, lbl_col.1);
        self.edit(id, 0, edit_col.0, y, edit_col.1, 26)
    }
}

fn build_basic_section(
    b: &DialogBuilder,
    adapters: &[NetworkAdapterInfo],
    missing_adapter_guid: Option<&str>,
) -> (HWND, HWND, HWND) {
    b.label(
        PROFILE_EDIT_ACCEL_LABELS[0],
        SS_LEFT,
        BASIC_LABEL_X,
        16,
        BASIC_LABEL_W,
    );
    let h_name = b.edit(IDC_ED_NAME, 0, BASIC_INPUT_X, 12, BASIC_INPUT_W, 26);
    configure_edit(h_name, 64, "例: 自宅 / 職場LAN");

    b.label(
        PROFILE_EDIT_ACCEL_LABELS[1],
        SS_LEFT,
        BASIC_LABEL_X,
        48,
        BASIC_LABEL_W,
    );
    let h_adapter = b.combo(
        IDC_ED_ADAPTER,
        WS_VSCROLL,
        BASIC_INPUT_X,
        44,
        BASIC_INPUT_W,
        220,
    );
    let mut adapter_labels = vec!["(実行時に画面で選択中のアダプタ)".to_string()];
    for a in adapters {
        adapter_labels.push(a.display_label());
    }
    if let Some(guid) = missing_adapter_guid {
        adapter_labels.push(format!("(未検出のアダプタ: {guid})"));
    }
    let label_refs: Vec<&str> = adapter_labels.iter().map(String::as_str).collect();
    add_combo_items(h_adapter, &label_refs, 0);

    b.label(
        PROFILE_EDIT_ACCEL_LABELS[2],
        SS_LEFT,
        BASIC_LABEL_X,
        80,
        BASIC_LABEL_W,
    );
    let h_memo = b.edit(IDC_ED_MEMO, 0, BASIC_INPUT_X, 76, BASIC_INPUT_W, 26);
    configure_edit(h_memo, 256, "用途や設置場所などのメモ（任意）");
    (h_name, h_adapter, h_memo)
}

struct ProtoFields {
    mode: HWND,
    dns_mode: HWND,
    dns_preset: HWND,
    addr: HWND,
    dns1: HWND,
    mask_or_prefix: HWND,
    dns2: HWND,
    gw: HWND,
    hint: HWND,
}

fn build_ipv4_section(b: &DialogBuilder) -> ProtoFields {
    b.group("IPv4 設定", GROUP_X, V4_GROUP_Y, GROUP_W, GROUP_H);

    // 左列（IP 設定一式）を Tab 順で連続生成
    b.label(
        PROFILE_EDIT_ACCEL_LABELS[6],
        SS_LEFT,
        LEFT_LABEL_X,
        136,
        LEFT_LABEL_W,
    );
    let mode = b.combo(IDC_ED_V4_MODE, 0, LEFT_INPUT_X, 132, LEFT_INPUT_W, 140);
    add_combo_items(mode, &["変更しない", "DHCP (自動取得)", "固定 IP"], 0);

    let addr = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[7],
        IDC_ED_V4_ADDR,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        164,
    );
    configure_edit(addr, 32, "例: 192.168.1.50");
    let mask_or_prefix = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[8],
        IDC_ED_V4_MASK,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        196,
    );
    configure_edit(mask_or_prefix, 32, "例: 255.255.255.0");
    let gw = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[9],
        IDC_ED_V4_GW,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        228,
    );
    configure_edit(gw, 32, "例: 192.168.1.1（任意）");

    // 右列（DNS 設定一式）を Tab 順で連続生成
    b.label(
        PROFILE_EDIT_ACCEL_LABELS[10],
        SS_LEFT,
        RIGHT_LABEL_X,
        136,
        RIGHT_LABEL_W,
    );
    let dns_mode = b.combo(
        IDC_ED_V4_DNS_MODE,
        0,
        RIGHT_INPUT_X,
        132,
        RIGHT_INPUT_W,
        140,
    );
    add_combo_items(
        dns_mode,
        &["変更しない", "自動取得 (DHCP時のみ)", "手動指定"],
        0,
    );

    b.label(
        PROFILE_EDIT_ACCEL_LABELS[11],
        SS_LEFT,
        RIGHT_LABEL_X,
        168,
        RIGHT_LABEL_W,
    );
    let dns_preset = b.combo(
        IDC_ED_V4_DNS_PRESET,
        WS_VSCROLL,
        RIGHT_INPUT_X,
        164,
        RIGHT_INPUT_W,
        260,
    );
    let v4_preset_labels = ipv4_dns_preset_labels();
    add_combo_items(dns_preset, &v4_preset_labels, 0);
    // SAFETY: ドロップダウン展開時の最小幅を 320px（DPI スケール済み）に設定する。
    unsafe {
        SendMessageW(
            dns_preset,
            CB_SETDROPPEDWIDTH,
            b.s(DNS_PRESET_DROPPED_MIN_W) as usize,
            0,
        );
    }

    let dns1 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[12],
        IDC_ED_V4_DNS1,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        196,
    );
    configure_edit(dns1, 32, "例: 1.1.1.1");
    let dns2 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[13],
        IDC_ED_V4_DNS2,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        228,
    );
    configure_edit(dns2, 32, "例: 8.8.8.8（任意）");
    let hint = b.label(
        "※固定IP時はDNS自動不可",
        SS_LEFT | SS_NOPREFIX,
        RIGHT_LABEL_X,
        262,
        RIGHT_HINT_W,
    );

    ProtoFields {
        mode,
        dns_mode,
        dns_preset,
        addr,
        dns1,
        mask_or_prefix,
        dns2,
        gw,
        hint,
    }
}

fn build_ipv6_section(b: &DialogBuilder) -> ProtoFields {
    b.group("IPv6 設定", GROUP_X, V6_GROUP_Y, GROUP_W, GROUP_H);

    // 左列（IPv6 設定一式）を Tab 順で連続生成
    b.label(
        PROFILE_EDIT_ACCEL_LABELS[14],
        SS_LEFT,
        LEFT_LABEL_X,
        342,
        LEFT_LABEL_W,
    );
    let mode = b.combo(IDC_ED_V6_MODE, 0, LEFT_INPUT_X, 338, LEFT_INPUT_W, 140);
    add_combo_items(mode, &["変更しない", "自動 (SLAAC/DHCPv6)", "固定 IP"], 0);

    let addr = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[15],
        IDC_ED_V6_ADDR,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        370,
    );
    configure_edit(addr, 45, "例: 2001:db8::50");
    let mask_or_prefix = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[16],
        IDC_ED_V6_PREFIX,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        402,
    );
    configure_edit(mask_or_prefix, 3, "例: 64");
    let gw = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[17],
        IDC_ED_V6_GW,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        434,
    );
    configure_edit(gw, 45, "例: fe80::1（任意）");

    // 右列（DNSv6 設定一式）を Tab 順で連続生成
    b.label(
        PROFILE_EDIT_ACCEL_LABELS[18],
        SS_LEFT,
        RIGHT_LABEL_X,
        342,
        RIGHT_LABEL_W,
    );
    let dns_mode = b.combo(
        IDC_ED_V6_DNS_MODE,
        0,
        RIGHT_INPUT_X,
        338,
        RIGHT_INPUT_W,
        140,
    );
    add_combo_items(dns_mode, &["変更しない", "自動取得", "手動指定"], 0);

    b.label(
        PROFILE_EDIT_ACCEL_LABELS[19],
        SS_LEFT,
        RIGHT_LABEL_X,
        374,
        RIGHT_LABEL_W,
    );
    let dns_preset = b.combo(
        IDC_ED_V6_DNS_PRESET,
        WS_VSCROLL,
        RIGHT_INPUT_X,
        370,
        RIGHT_INPUT_W,
        260,
    );
    let v6_preset_labels = ipv6_dns_preset_labels();
    add_combo_items(dns_preset, &v6_preset_labels, 0);
    // SAFETY: ドロップダウン展開時の最小幅を 320px（DPI スケール済み）に設定する。
    unsafe {
        SendMessageW(
            dns_preset,
            CB_SETDROPPEDWIDTH,
            b.s(DNS_PRESET_DROPPED_MIN_W) as usize,
            0,
        );
    }

    let dns1 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[20],
        IDC_ED_V6_DNS1,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        402,
    );
    configure_edit(dns1, 45, "例: 2606:4700:4700::1111");
    let dns2 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[21],
        IDC_ED_V6_DNS2,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        434,
    );
    configure_edit(dns2, 45, "例: 2001:4860:4860::8888（任意）");
    let hint = b.label(
        "※固定IPv6時はRA無効化",
        SS_LEFT | SS_NOPREFIX,
        RIGHT_LABEL_X,
        468,
        RIGHT_HINT_W,
    );

    ProtoFields {
        mode,
        dns_mode,
        dns_preset,
        addr,
        dns1,
        mask_or_prefix,
        dns2,
        gw,
        hint,
    }
}

fn build_footer_buttons(b: &DialogBuilder, has_current_adapter: bool) {
    let btn_imp = b.button(
        IDC_ED_BTN_IMPORT_CUR as usize,
        PROFILE_EDIT_ACCEL_LABELS[3],
        BS_PUSHBUTTON,
        BTN_IMPORT_RECT,
    );
    if !has_current_adapter {
        // SAFETY: アダプタ未選択時は取り込みボタンを無効化。
        unsafe {
            EnableWindow(btn_imp, 0);
        }
    }
    b.button(
        IDOK as usize,
        PROFILE_EDIT_ACCEL_LABELS[4],
        BS_DEFPUSHBUTTON,
        BTN_SAVE_RECT,
    );
    b.button(
        IDCANCEL as usize,
        PROFILE_EDIT_ACCEL_LABELS[5],
        BS_PUSHBUTTON,
        BTN_CANCEL_RECT,
    );
}

/// プロファイル作成・編集モーダルダイアログを表示し、保存時は検証済みプロファイルを返す。
pub fn prompt_edit_profile(
    parent: HWND,
    font: HFONT,
    title: &str,
    initial: &NetworkProfile,
    adapters: &[NetworkAdapterInfo],
    current_adapter: Option<&NetworkAdapterInfo>,
) -> Option<NetworkProfile> {
    let dpi = get_window_dpi(parent);
    let dlg = create_modal_window(parent, title, DLG_CLIENT_W, DLG_CLIENT_H, dpi);
    if dlg == 0 {
        return None;
    }

    let missing_adapter_guid = find_missing_adapter_guid(initial, adapters);
    let b = DialogBuilder { dlg, font, dpi };
    let (h_name, h_adapter, h_memo) =
        build_basic_section(&b, adapters, missing_adapter_guid.as_deref());
    let v4 = build_ipv4_section(&b);
    let v6 = build_ipv6_section(&b);
    build_footer_buttons(&b, current_adapter.is_some());

    let mut handler = ProfileEditHandler {
        profile_id: initial.id.clone(),
        adapters,
        missing_adapter_guid,
        current_adapter,
        pending_confirm_profile: None,
        result: None,
        done: false,
        h_name,
        h_adapter,
        h_memo,
        h_v4_mode: v4.mode,
        h_v4_addr: v4.addr,
        h_v4_mask: v4.mask_or_prefix,
        h_v4_gw: v4.gw,
        h_v4_dns_mode: v4.dns_mode,
        h_v4_dns_preset: v4.dns_preset,
        h_v4_dns1: v4.dns1,
        h_v4_dns2: v4.dns2,
        h_v4_dns_hint: v4.hint,
        h_v6_mode: v6.mode,
        h_v6_addr: v6.addr,
        h_v6_prefix: v6.mask_or_prefix,
        h_v6_gw: v6.gw,
        h_v6_dns_mode: v6.dns_mode,
        h_v6_dns_preset: v6.dns_preset,
        h_v6_dns1: v6.dns1,
        h_v6_dns2: v6.dns2,
    };
    handler.populate_from_profile(dlg, initial);
    run_modal_loop(parent, dlg, h_name, &mut handler);
    handler.result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_combo_mode_index_roundtrip() {
        for mode in [Ipv4Mode::Unchanged, Ipv4Mode::Dhcp, Ipv4Mode::Static] {
            assert_eq!(index_to_ipv4_mode(ipv4_mode_to_index(mode)), mode);
        }
        for mode in [Ipv6Mode::Unchanged, Ipv6Mode::Auto, Ipv6Mode::Static] {
            assert_eq!(index_to_ipv6_mode(ipv6_mode_to_index(mode)), mode);
        }
        for mode in [DnsMode::Unchanged, DnsMode::Auto, DnsMode::Manual] {
            assert_eq!(index_to_dns_mode(dns_mode_to_index(mode)), mode);
        }
    }

    #[test]
    fn test_resolve_selected_adapter_guid_and_missing_detection() {
        let a1 = NetworkAdapterInfo {
            adapter_guid: "{11111111-1111-1111-1111-111111111111}".to_string(),
            friendly_name: "LAN".to_string(),
            ..Default::default()
        };
        let adapters = vec![a1];
        let missing = "{22222222-2222-2222-2222-222222222222}";

        let prof_missing = NetworkProfile {
            preferred_adapter_guid: Some(missing.to_string()),
            ..Default::default()
        };
        assert_eq!(
            find_missing_adapter_guid(&prof_missing, &adapters),
            Some(missing.to_string())
        );
        let prof_present = NetworkProfile {
            preferred_adapter_guid: Some("{11111111-1111-1111-1111-111111111111}".to_string()),
            ..Default::default()
        };
        assert_eq!(find_missing_adapter_guid(&prof_present, &adapters), None);

        assert_eq!(
            resolve_selected_adapter_guid(0, &adapters, Some(missing)),
            None
        );
        assert_eq!(
            resolve_selected_adapter_guid(1, &adapters, Some(missing)),
            Some("{11111111-1111-1111-1111-111111111111}".to_string())
        );
        assert_eq!(
            resolve_selected_adapter_guid(2, &adapters, Some(missing)),
            Some(missing.to_string())
        );
        assert_eq!(
            resolve_selected_adapter_guid(3, &adapters, Some(missing)),
            None
        );
    }

    #[test]
    fn test_profile_edit_accelerators_have_no_conflicts() {
        let mut seen = std::collections::HashSet::new();
        for label in PROFILE_EDIT_ACCEL_LABELS {
            let mut chars = label.chars().peekable();
            let mut accel = None;
            while let Some(c) = chars.next() {
                if c == '&'
                    && let Some(&next) = chars.peek()
                {
                    if next == '&' {
                        chars.next();
                    } else {
                        accel = Some(next.to_ascii_uppercase());
                        break;
                    }
                }
            }
            let ch = accel.expect("label must have accelerator");
            assert!(seen.insert(ch), "duplicate accelerator '&{ch}' in {label}");
        }
        assert_eq!(seen.len(), 22);
    }

    #[test]
    fn test_profile_edit_layout_bounds_have_no_overlap_or_overflow() {
        let right_edge = GROUP_X + GROUP_W;
        assert_eq!(right_edge, 750);
        assert_eq!(BASIC_INPUT_X + BASIC_INPUT_W, right_edge);
        assert_eq!(BTN_CANCEL_RECT.0 + BTN_CANCEL_RECT.2, right_edge);
        assert!(right_edge < DLG_CLIENT_W);

        // 左列・右列の重なりなし＋グループボックス左右対称 12px 余白
        assert_eq!(LEFT_LABEL_X - GROUP_X, 12);
        const {
            assert!(LEFT_LABEL_X + LEFT_LABEL_W < LEFT_INPUT_X);
            assert!(LEFT_INPUT_X + LEFT_INPUT_W < RIGHT_LABEL_X);
            assert!(RIGHT_LABEL_X + RIGHT_LABEL_W < RIGHT_INPUT_X);
        }
        assert_eq!(right_edge - (RIGHT_INPUT_X + RIGHT_INPUT_W), 12);
        assert_eq!(RIGHT_LABEL_X + RIGHT_HINT_W, RIGHT_INPUT_X + RIGHT_INPUT_W);

        // 縦方向: IPv4 グループ・IPv6 グループ・フッターが重ならず下端余白 14px を確保
        let v4_bottom = V4_GROUP_Y + GROUP_H;
        let v6_bottom = V6_GROUP_Y + GROUP_H;
        assert!(262 + 22 < v4_bottom);
        assert!(v4_bottom < V6_GROUP_Y);
        assert!(468 + 22 < v6_bottom);
        assert!(v6_bottom < FOOTER_Y);
        assert_eq!(DLG_CLIENT_H - (FOOTER_Y + FOOTER_H), 14);
        assert!(BTN_IMPORT_RECT.0 + BTN_IMPORT_RECT.2 < BTN_SAVE_RECT.0);
        assert!(BTN_SAVE_RECT.0 + BTN_SAVE_RECT.2 < BTN_CANCEL_RECT.0);
    }
}
