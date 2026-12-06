//! プロファイル作成・編集モーダルダイアログ。

use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use netprofile_lib::config::profile_from_adapter;
use netprofile_lib::model::{
    DnsMode, Ipv4Mode, Ipv4Profile, Ipv6Mode, Ipv6Profile, NetworkAdapterInfo, NetworkProfile,
};
use netprofile_lib::validation::validate_profile;

use super::super::ffi::{
    BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST,
    CBS_HASSTRINGS, EM_SETSEL, ES_AUTOHSCROLL, ES_LEFT, EnableWindow, GetFocus, HFONT, HWND,
    IDCANCEL, IDOK, SS_LEFT, SS_NOPREFIX, SendMessageW, SetFocus, WS_BORDER, WS_EX_CLIENTEDGE,
    WS_GROUP, WS_TABSTOP, WS_VSCROLL,
};
use super::super::helpers::{get_window_dpi, get_window_text, scale_dpi, set_window_text};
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
const IDC_ED_V6_MODE: u16 = 4020;
const IDC_ED_V6_ADDR: u16 = 4021;
const IDC_ED_V6_PREFIX: u16 = 4022;
const IDC_ED_V6_GW: u16 = 4023;
const IDC_ED_V6_DNS_MODE: u16 = 4024;
const IDC_ED_V6_DNS1: u16 = 4025;
const IDC_ED_V6_DNS2: u16 = 4026;
const IDC_ED_BTN_IMPORT_CUR: u16 = 4030;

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
    current_adapter: Option<&'a NetworkAdapterInfo>,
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
    h_v4_dns1: HWND,
    h_v4_dns2: HWND,
    h_v6_mode: HWND,
    h_v6_addr: HWND,
    h_v6_prefix: HWND,
    h_v6_gw: HWND,
    h_v6_dns_mode: HWND,
    h_v6_dns1: HWND,
    h_v6_dns2: HWND,
}

impl ProfileEditHandler<'_> {
    fn sync_enabled_fields(&self) {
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
        }
        let v4_dns_manual = index_to_dns_mode(get_combo_sel(self.h_v4_dns_mode)) == DnsMode::Manual;

        let v6_static = index_to_ipv6_mode(get_combo_sel(self.h_v6_mode)) == Ipv6Mode::Static;
        let v6_dns_manual = index_to_dns_mode(get_combo_sel(self.h_v6_dns_mode)) == DnsMode::Manual;

        let controls = [
            (self.h_v4_addr, v4_static),
            (self.h_v4_mask, v4_static),
            (self.h_v4_gw, v4_static),
            (self.h_v4_dns1, v4_dns_manual),
            (self.h_v4_dns2, v4_dns_manual),
            (self.h_v6_addr, v6_static),
            (self.h_v6_prefix, v6_static),
            (self.h_v6_gw, v6_static),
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

    fn populate_from_profile(&self, p: &NetworkProfile) {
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

        self.sync_enabled_fields();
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
        let preferred_adapter_guid = if adapter_sel > 0 {
            self.adapters
                .get(adapter_sel - 1)
                .map(|a| a.adapter_guid.clone())
        } else {
            None
        };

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
    fn on_command(&mut self, _dlg: HWND, ctrl_id: u16, notify_code: u16) -> ModalCommandResult {
        if notify_code == CBN_SELCHANGE
            && matches!(
                ctrl_id,
                IDC_ED_V4_MODE | IDC_ED_V4_DNS_MODE | IDC_ED_V6_MODE | IDC_ED_V6_DNS_MODE
            )
        {
            self.sync_enabled_fields();
            return ModalCommandResult::Handled;
        }
        if ctrl_id == IDC_ED_BTN_IMPORT_CUR {
            if let Some(adapter) = self.current_adapter {
                let current_name = get_window_text(self.h_name);
                let name = if current_name.trim().is_empty() {
                    adapter.friendly_name.clone()
                } else {
                    current_name
                };
                let imported = profile_from_adapter(self.profile_id.clone(), name, adapter);
                self.populate_from_profile(&imported);
            }
            return ModalCommandResult::Handled;
        }
        if ctrl_id == IDOK as u16 {
            return match self.try_collect() {
                Ok(profile) => {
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

    fn is_done(&self) -> bool {
        self.done
    }

    fn mark_cancel(&mut self) {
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

    fn label(&self, text: &str, style: u32, x: i32, y: i32, w: i32) {
        self.ctrl("STATIC", text, style, 0, 0, (x, y, w, 22));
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
        self.label(label, SS_LEFT | SS_NOPREFIX, lbl_col.0, y + 4, lbl_col.1);
        self.edit(id, 0, edit_col.0, y, edit_col.1, 24)
    }
}

fn build_basic_section(b: &DialogBuilder, adapters: &[NetworkAdapterInfo]) -> (HWND, HWND, HWND) {
    b.label("プロファイル名(&N):", SS_LEFT, 14, 16, 130);
    let h_name = b.edit(IDC_ED_NAME, WS_BORDER, 150, 12, 454, 26);

    b.label("対象アダプタ(&A):", SS_LEFT, 14, 48, 130);
    let h_adapter = b.combo(IDC_ED_ADAPTER, WS_VSCROLL, 150, 44, 454, 220);
    let mut adapter_labels = vec!["(実行時に画面で選択中のアダプタ)".to_string()];
    for a in adapters {
        adapter_labels.push(a.display_label());
    }
    let label_refs: Vec<&str> = adapter_labels.iter().map(String::as_str).collect();
    add_combo_items(h_adapter, &label_refs, 0);

    b.label("メモ(&M):", SS_LEFT, 14, 80, 130);
    let h_memo = b.edit(IDC_ED_MEMO, WS_BORDER, 150, 76, 454, 26);
    (h_name, h_adapter, h_memo)
}

struct ProtoFields {
    mode: HWND,
    dns_mode: HWND,
    addr: HWND,
    dns1: HWND,
    mask_or_prefix: HWND,
    dns2: HWND,
    gw: HWND,
}

fn build_ipv4_section(b: &DialogBuilder) -> ProtoFields {
    b.group("IPv4 設定", 14, 112, 590, 172);
    b.label("IPv4 モード:", SS_LEFT | SS_NOPREFIX, 26, 136, 110);
    let mode = b.combo(IDC_ED_V4_MODE, 0, 144, 132, 170, 140);
    add_combo_items(mode, &["変更しない", "DHCP (自動取得)", "固定 IP"], 0);

    b.label("DNS モード:", SS_LEFT | SS_NOPREFIX, 328, 136, 86);
    let dns_mode = b.combo(IDC_ED_V4_DNS_MODE, 0, 418, 132, 174, 140);
    add_combo_items(
        dns_mode,
        &["変更しない", "自動取得 (DHCP時のみ)", "手動指定"],
        0,
    );

    let addr = b.labeled_ip_edit("IPv4 アドレス:", IDC_ED_V4_ADDR, (26, 110), (144, 170), 164);
    let dns1 = b.labeled_ip_edit("優先 DNS:", IDC_ED_V4_DNS1, (328, 86), (418, 174), 164);
    let mask_or_prefix = b.labeled_ip_edit(
        "サブネットマスク:",
        IDC_ED_V4_MASK,
        (26, 114),
        (144, 170),
        196,
    );
    let dns2 = b.labeled_ip_edit("代替 DNS:", IDC_ED_V4_DNS2, (328, 86), (418, 174), 196);
    let gw = b.labeled_ip_edit("ゲートウェイ:", IDC_ED_V4_GW, (26, 110), (144, 170), 228);
    b.label(
        "※固定IP時はDNS自動不可",
        SS_LEFT | SS_NOPREFIX,
        328,
        232,
        264,
    );

    ProtoFields {
        mode,
        dns_mode,
        addr,
        dns1,
        mask_or_prefix,
        dns2,
        gw,
    }
}

fn build_ipv6_section(b: &DialogBuilder) -> ProtoFields {
    b.group("IPv6 設定", 14, 294, 590, 172);
    b.label("IPv6 モード:", SS_LEFT | SS_NOPREFIX, 26, 318, 110);
    let mode = b.combo(IDC_ED_V6_MODE, 0, 144, 314, 170, 140);
    add_combo_items(mode, &["変更しない", "自動 (SLAAC/DHCPv6)", "固定 IP"], 0);

    b.label("DNSv6 モード:", SS_LEFT | SS_NOPREFIX, 328, 318, 86);
    let dns_mode = b.combo(IDC_ED_V6_DNS_MODE, 0, 418, 314, 174, 140);
    add_combo_items(dns_mode, &["変更しない", "自動取得", "手動指定"], 0);

    let addr = b.labeled_ip_edit("IPv6 アドレス:", IDC_ED_V6_ADDR, (26, 110), (144, 170), 346);
    let dns1 = b.labeled_ip_edit("優先 DNSv6:", IDC_ED_V6_DNS1, (328, 86), (418, 174), 346);
    let mask_or_prefix = b.labeled_ip_edit(
        "プレフィックス長:",
        IDC_ED_V6_PREFIX,
        (26, 114),
        (144, 170),
        378,
    );
    let dns2 = b.labeled_ip_edit("代替 DNSv6:", IDC_ED_V6_DNS2, (328, 86), (418, 174), 378);
    let gw = b.labeled_ip_edit("ゲートウェイ:", IDC_ED_V6_GW, (26, 110), (144, 170), 410);
    b.label(
        "※固定IPv6時はRA無効化",
        SS_LEFT | SS_NOPREFIX,
        328,
        414,
        264,
    );

    ProtoFields {
        mode,
        dns_mode,
        addr,
        dns1,
        mask_or_prefix,
        dns2,
        gw,
    }
}

fn build_footer_buttons(b: &DialogBuilder, has_current_adapter: bool) {
    let btn_imp = b.button(
        IDC_ED_BTN_IMPORT_CUR as usize,
        "現在設定を取り込む(&G)",
        BS_PUSHBUTTON,
        (14, 478, 180, 30),
    );
    if !has_current_adapter {
        // SAFETY: アダプタ未選択時は取り込みボタンを無効化。
        unsafe {
            EnableWindow(btn_imp, 0);
        }
    }
    b.button(
        IDOK as usize,
        "保存(&S)",
        BS_DEFPUSHBUTTON,
        (416, 478, 90, 30),
    );
    b.button(
        IDCANCEL as usize,
        "キャンセル",
        BS_PUSHBUTTON,
        (514, 478, 90, 30),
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
    let dlg = create_modal_window(parent, title, 620, 520, dpi);
    if dlg == 0 {
        return None;
    }

    let b = DialogBuilder { dlg, font, dpi };
    let (h_name, h_adapter, h_memo) = build_basic_section(&b, adapters);
    let v4 = build_ipv4_section(&b);
    let v6 = build_ipv6_section(&b);
    build_footer_buttons(&b, current_adapter.is_some());

    let mut handler = ProfileEditHandler {
        profile_id: initial.id.clone(),
        adapters,
        current_adapter,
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
        h_v4_dns1: v4.dns1,
        h_v4_dns2: v4.dns2,
        h_v6_mode: v6.mode,
        h_v6_addr: v6.addr,
        h_v6_prefix: v6.mask_or_prefix,
        h_v6_gw: v6.gw,
        h_v6_dns_mode: v6.dns_mode,
        h_v6_dns1: v6.dns1,
        h_v6_dns2: v6.dns2,
    };
    handler.populate_from_profile(initial);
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
}
