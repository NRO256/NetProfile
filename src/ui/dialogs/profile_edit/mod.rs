//! プロファイル作成・編集モーダルダイアログ（状態管理・入力検証・イベント処理）。

mod layout;

use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use netprofile_lib::config::profile_from_adapter;
use netprofile_lib::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkAdapterInfo, NetworkProfile,
    dns_preset_by_combo_index, match_ipv4_dns_preset, match_ipv4_dns_preset_str,
    match_ipv6_dns_preset, match_ipv6_dns_preset_str,
};
use netprofile_lib::validation::validate_profile;

use super::super::a11y::notify_screen_reader;
use super::super::ffi::{
    BN_CLICKED, CB_SETCURSEL, CBN_SELCHANGE, EM_SETSEL, EN_CHANGE, EnableWindow, GetFocus,
    GetKeyState, HFONT, HWND, IDOK, InvalidateRect, LPARAM, LRESULT, NMHDR, SW_HIDE, SW_SHOW,
    SendMessageW, SetFocus, ShowWindow, TCM_GETCURSEL, TCM_SETCURSEL, TCN_SELCHANGE, UpdateWindow,
    VK_CONTROL, VK_MENU, VK_NEXT, VK_PRIOR, VK_TAB, WPARAM,
};
use super::super::helpers::{get_window_dpi, get_window_text, set_window_text};
use super::modal::{
    ModalCommandResult, ModalHandler, create_modal_window, get_combo_sel, run_modal_loop,
};
use layout::{
    DLG_CLIENT_H, DLG_CLIENT_W, DialogBuilder, IDC_ED_BTN_IMPORT_CUR, IDC_ED_TAB,
    IDC_ED_V4_DNS_MODE, IDC_ED_V4_DNS_PRESET, IDC_ED_V4_DNS1, IDC_ED_V4_DNS2, IDC_ED_V4_MODE,
    IDC_ED_V6_DNS_MODE, IDC_ED_V6_DNS_PRESET, IDC_ED_V6_DNS1, IDC_ED_V6_DNS2, IDC_ED_V6_MODE,
    build_basic_section, build_footer_buttons, build_ipv4_section, build_ipv6_section,
    build_protocol_group, build_protocol_tabs, build_summary_bar,
};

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
    h_tab: HWND,
    h_proto_group: HWND,
    h_summary: HWND,
    active_tab: usize,
    v4_hwnds: Vec<HWND>,
    v6_hwnds: Vec<HWND>,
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
    fn switch_tab(&mut self, dlg: HWND, next_tab: usize, announce_uia: bool) {
        let tab = if next_tab == 1 { 1 } else { 0 };
        self.active_tab = tab;
        if self.h_tab != 0 {
            // SAFETY: タブ選択状態を同期する。
            unsafe {
                SendMessageW(self.h_tab, TCM_SETCURSEL, tab, 0);
            }
        }
        let show_v4 = tab == 0;
        let show_v6 = tab == 1;
        // SAFETY: 選択タブのページのみ表示し、非表示タブのコントロールへフォーカスが残らないよう退避する。
        unsafe {
            let focused = GetFocus();
            for &h in &self.v4_hwnds {
                if !show_v4 && focused == h {
                    SetFocus(self.h_tab);
                }
                ShowWindow(h, if show_v4 { SW_SHOW } else { SW_HIDE });
            }
            for &h in &self.v6_hwnds {
                if !show_v6 && focused == h {
                    SetFocus(self.h_tab);
                }
                ShowWindow(h, if show_v6 { SW_SHOW } else { SW_HIDE });
            }
            if self.h_proto_group != 0 {
                set_window_text(
                    self.h_proto_group,
                    if show_v4 {
                        "IPv4 設定"
                    } else {
                        "IPv6 設定"
                    },
                );
            }
            // 親背景と共有グループボックス枠を確実に再描画する。
            InvalidateRect(dlg, std::ptr::null(), 1);
            UpdateWindow(dlg);
            if self.h_proto_group != 0 {
                InvalidateRect(self.h_proto_group, std::ptr::null(), 1);
                UpdateWindow(self.h_proto_group);
            }
        }
        if announce_uia {
            notify_screen_reader(
                dlg,
                if tab == 0 {
                    "IPv4 設定タブに切り替えました。"
                } else {
                    "IPv6 設定タブに切り替えました。"
                },
            );
        }
    }

    fn update_summary_bar(&self) {
        if self.h_summary == 0 {
            return;
        }
        let v4_ip = index_to_ipv4_mode(get_combo_sel(self.h_v4_mode));
        let v4_dns = index_to_dns_mode(get_combo_sel(self.h_v4_dns_mode));
        let v6_ip = index_to_ipv6_mode(get_combo_sel(self.h_v6_mode));
        let v6_dns = index_to_dns_mode(get_combo_sel(self.h_v6_dns_mode));
        let summary = format!(
            "現在の設定要約 — IPv4: {} / DNS: {}  |  IPv6: {} / DNS: {}",
            v4_ip.label_ja(),
            v4_dns.label_ja(),
            v6_ip.label_ja(),
            v6_dns.label_ja(),
        );
        set_window_text(self.h_summary, &summary);
    }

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
        } else {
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
        self.update_summary_bar();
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

    fn focus_field(&mut self, dlg: HWND, field: &str) {
        let target_tab = match field {
            "v4_addr" | "v4_mask" | "v4_gw" | "v4_dns_mode" | "v4_dns1" | "v4_dns2" => Some(0),
            "v6_addr" | "v6_prefix" | "v6_gw" | "v6_dns1" | "v6_dns2" => Some(1),
            _ => None,
        };
        if let Some(tab) = target_tab
            && self.active_tab != tab
        {
            self.switch_tab(dlg, tab, true);
        }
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
        if notify_code == BN_CLICKED && ctrl_id == IDC_ED_BTN_IMPORT_CUR {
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
                notify_screen_reader(
                    dlg,
                    &format!("{} の現在の設定を取り込みました。", adapter.friendly_name),
                );
            }
            return ModalCommandResult::Handled;
        }
        if notify_code == BN_CLICKED && ctrl_id == IDOK as u16 {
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

    fn on_notify(&mut self, dlg: HWND, lparam: LPARAM) -> Option<LRESULT> {
        if lparam == 0 {
            return None;
        }
        // SAFETY: WM_NOTIFY の lparam は NMHDR ポインタ。
        let hdr = unsafe { &*(lparam as *const NMHDR) };
        if hdr.id_from == IDC_ED_TAB as usize && hdr.code == TCN_SELCHANGE {
            // SAFETY: タブの現在選択インデックスを取得する。
            let sel = unsafe { SendMessageW(self.h_tab, TCM_GETCURSEL, 0, 0) };
            let next = if sel == 1 { 1 } else { 0 };
            self.switch_tab(dlg, next, true);
            return Some(0);
        }
        None
    }

    fn on_keydown(&mut self, dlg: HWND, wparam: WPARAM) -> bool {
        if matches!(wparam, VK_TAB | VK_PRIOR | VK_NEXT) {
            // SAFETY: Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+PageUp / Ctrl+PageDown で IPv4 / IPv6 タブを切り替える。
            let ctrl = unsafe { GetKeyState(VK_CONTROL) < 0 };
            let alt = unsafe { GetKeyState(VK_MENU) < 0 };
            if ctrl && !alt {
                let next = (self.active_tab + 1) % 2;
                self.switch_tab(dlg, next, true);
                // SAFETY: タブ自体へフォーカスを移す。
                unsafe {
                    SetFocus(self.h_tab);
                }
                return true;
            }
        }
        false
    }

    fn on_syskeydown(&mut self, dlg: HWND, wparam: WPARAM) -> bool {
        // SAFETY: Alt+4 / Alt+6 で該当タブへ切り替え、モードコンボへフォーカスする。
        let (alt, ctrl) = unsafe { (GetKeyState(VK_MENU) < 0, GetKeyState(VK_CONTROL) < 0) };
        if !alt || ctrl {
            return false;
        }
        match wparam {
            0x34 => {
                // Alt+4: IPv4 タブ
                self.switch_tab(dlg, 0, true);
                unsafe {
                    SetFocus(self.h_v4_mode);
                }
                true
            }
            0x36 => {
                // Alt+6: IPv6 タブ
                self.switch_tab(dlg, 1, true);
                unsafe {
                    SetFocus(self.h_v6_mode);
                }
                true
            }
            _ => false,
        }
    }

    fn focus_field_by_name(&mut self, dlg: HWND, field: &'static str) {
        self.focus_field(dlg, field);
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
    let h_tab = build_protocol_tabs(&b);
    let h_proto_group = build_protocol_group(&b);
    let v4 = build_ipv4_section(&b);
    let v6 = build_ipv6_section(&b);
    let h_summary = build_summary_bar(&b);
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
        h_tab,
        h_proto_group,
        h_summary,
        active_tab: 0,
        v4_hwnds: v4.page_hwnds,
        v6_hwnds: v6.page_hwnds,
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
    handler.switch_tab(dlg, 0, false);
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
}
