//! プロファイル作成・編集モーダルダイアログのコントロール定義と DPI 対応タブレイアウト構築。

use netprofile_lib::model::{NetworkAdapterInfo, ipv4_dns_preset_labels, ipv6_dns_preset_labels};

use super::super::super::ffi::{
    BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON, CB_SETDROPPEDWIDTH, CBS_DROPDOWNLIST,
    CBS_HASSTRINGS, EM_SETCUEBANNER, EM_SETLIMITTEXT, ES_AUTOHSCROLL, ES_LEFT, EnableWindow, HFONT,
    HWND, IDCANCEL, IDOK, SS_LEFT, SS_NOPREFIX, SendMessageW, TCIF_TEXT, TCITEMW, TCM_INSERTITEMW,
    TCS_TABS, WS_EX_CLIENTEDGE, WS_GROUP, WS_TABSTOP, WS_VSCROLL,
};
use super::super::super::helpers::{scale_dpi, to_wide};
use super::super::super::theme::install_tab_dark_subclass;
use super::super::modal::{ControlSpec, add_combo_items, make_control};

pub(super) const IDC_ED_NAME: u16 = 4001;
pub(super) const IDC_ED_ADAPTER: u16 = 4002;
pub(super) const IDC_ED_MEMO: u16 = 4003;
pub(super) const IDC_ED_TAB: u16 = 4005;
pub(super) const IDC_ED_SUMMARY: u16 = 4006;
pub(super) const IDC_ED_V4_MODE: u16 = 4010;
pub(super) const IDC_ED_V4_ADDR: u16 = 4011;
pub(super) const IDC_ED_V4_MASK: u16 = 4012;
pub(super) const IDC_ED_V4_GW: u16 = 4013;
pub(super) const IDC_ED_V4_DNS_MODE: u16 = 4014;
pub(super) const IDC_ED_V4_DNS1: u16 = 4015;
pub(super) const IDC_ED_V4_DNS2: u16 = 4016;
pub(super) const IDC_ED_V4_DNS_PRESET: u16 = 4017;
pub(super) const IDC_ED_V6_MODE: u16 = 4020;
pub(super) const IDC_ED_V6_ADDR: u16 = 4021;
pub(super) const IDC_ED_V6_PREFIX: u16 = 4022;
pub(super) const IDC_ED_V6_GW: u16 = 4023;
pub(super) const IDC_ED_V6_DNS_MODE: u16 = 4024;
pub(super) const IDC_ED_V6_DNS1: u16 = 4025;
pub(super) const IDC_ED_V6_DNS2: u16 = 4026;
pub(super) const IDC_ED_V6_DNS_PRESET: u16 = 4027;
pub(super) const IDC_ED_BTN_IMPORT_CUR: u16 = 4030;

// 96 DPI 基準レイアウト定数（境界テストでも参照）
pub(super) const DLG_CLIENT_W: i32 = 764;
pub(super) const DLG_CLIENT_H: i32 = 432;
const BASIC_LABEL_X: i32 = 14;
const BASIC_LABEL_W: i32 = 130;
const BASIC_INPUT_X: i32 = 150;
const BASIC_INPUT_W: i32 = 600;
const TAB_X: i32 = 14;
const TAB_Y: i32 = 110;
const TAB_W: i32 = 736;
const TAB_H: i32 = 28;
const GROUP_X: i32 = 14;
const GROUP_Y: i32 = 142;
const GROUP_W: i32 = 736;
const GROUP_H: i32 = 210;
const LEFT_LABEL_X: i32 = 26;
const LEFT_LABEL_W: i32 = 114;
const LEFT_INPUT_X: i32 = 144;
const LEFT_INPUT_W: i32 = 206;
const RIGHT_LABEL_X: i32 = 366;
const RIGHT_LABEL_W: i32 = 116;
const RIGHT_INPUT_X: i32 = 486;
const RIGHT_INPUT_W: i32 = 252;
const RIGHT_HINT_W: i32 = 372;
const ROW_Y0: i32 = 166;
const ROW_STEP: i32 = 34;
const HINT_Y: i32 = 312;
const DNS_PRESET_DROPPED_MIN_W: i32 = 320;
const SUMMARY_Y: i32 = 360;
const SUMMARY_H: i32 = 20;
const FOOTER_Y: i32 = 388;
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

pub(super) struct DialogBuilder {
    pub dlg: HWND,
    pub font: HFONT,
    pub dpi: u32,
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

    fn group(&self, title: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.ctrl("BUTTON", title, BS_GROUPBOX | WS_GROUP, 0, 0, (x, y, w, h))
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
        page_hwnds: &mut Vec<HWND>,
    ) -> HWND {
        let lbl = self.label(label, SS_LEFT, lbl_col.0, y + 4, lbl_col.1);
        let edt = self.edit(id, 0, edit_col.0, y, edit_col.1, 26);
        page_hwnds.push(lbl);
        page_hwnds.push(edt);
        edt
    }
}

pub(super) struct ProtoFields {
    pub mode: HWND,
    pub dns_mode: HWND,
    pub dns_preset: HWND,
    pub addr: HWND,
    pub dns1: HWND,
    pub mask_or_prefix: HWND,
    pub dns2: HWND,
    pub gw: HWND,
    pub hint: HWND,
    pub page_hwnds: Vec<HWND>,
}

pub(super) fn build_basic_section(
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

/// IPv4 / IPv6 切替用タブストリップ（`SysTabControl32`）を生成する。
pub(super) fn build_protocol_tabs(b: &DialogBuilder) -> HWND {
    let tab = b.ctrl(
        "SysTabControl32",
        "",
        TCS_TABS | WS_TABSTOP,
        0,
        IDC_ED_TAB as usize,
        (TAB_X, TAB_Y, TAB_W, TAB_H),
    );
    if tab != 0 {
        install_tab_dark_subclass(tab);
        for (idx, title) in ["IPv4 設定", "IPv6 設定"].iter().enumerate() {
            let mut title_w = to_wide(title);
            let mut tci = TCITEMW {
                mask: TCIF_TEXT,
                psz_text: title_w.as_mut_ptr(),
                ..Default::default()
            };
            // SAFETY: タブ項目を追加する。
            unsafe {
                SendMessageW(tab, TCM_INSERTITEMW, idx, (&raw mut tci) as isize);
            }
        }
    }
    tab
}

/// IPv4 / IPv6 タブで共有するプロトコル設定グループボックスを生成する（`WS_EX_TRANSPARENT` 重複防止）。
pub(super) fn build_protocol_group(b: &DialogBuilder) -> HWND {
    b.group("IPv4 設定", GROUP_X, GROUP_Y, GROUP_W, GROUP_H)
}

pub(super) fn build_ipv4_section(b: &DialogBuilder) -> ProtoFields {
    let mut page_hwnds = Vec::with_capacity(20);

    // 左列（IP 設定一式）を Tab 順で連続生成
    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[6],
        SS_LEFT,
        LEFT_LABEL_X,
        ROW_Y0 + 4,
        LEFT_LABEL_W,
    ));
    let mode = b.combo(IDC_ED_V4_MODE, 0, LEFT_INPUT_X, ROW_Y0, LEFT_INPUT_W, 140);
    add_combo_items(mode, &["変更しない", "DHCP (自動取得)", "固定 IP"], 0);
    page_hwnds.push(mode);

    let addr = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[7],
        IDC_ED_V4_ADDR,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP,
        &mut page_hwnds,
    );
    configure_edit(addr, 32, "例: 192.168.1.50");
    let mask_or_prefix = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[8],
        IDC_ED_V4_MASK,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP * 2,
        &mut page_hwnds,
    );
    configure_edit(mask_or_prefix, 32, "例: 255.255.255.0");
    let gw = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[9],
        IDC_ED_V4_GW,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP * 3,
        &mut page_hwnds,
    );
    configure_edit(gw, 32, "例: 192.168.1.1（任意）");

    // 右列（DNS 設定一式）を Tab 順で連続生成
    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[10],
        SS_LEFT,
        RIGHT_LABEL_X,
        ROW_Y0 + 4,
        RIGHT_LABEL_W,
    ));
    let dns_mode = b.combo(
        IDC_ED_V4_DNS_MODE,
        0,
        RIGHT_INPUT_X,
        ROW_Y0,
        RIGHT_INPUT_W,
        140,
    );
    add_combo_items(
        dns_mode,
        &["変更しない", "自動取得 (DHCP時のみ)", "手動指定"],
        0,
    );
    page_hwnds.push(dns_mode);

    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[11],
        SS_LEFT,
        RIGHT_LABEL_X,
        ROW_Y0 + ROW_STEP + 4,
        RIGHT_LABEL_W,
    ));
    let dns_preset = b.combo(
        IDC_ED_V4_DNS_PRESET,
        WS_VSCROLL,
        RIGHT_INPUT_X,
        ROW_Y0 + ROW_STEP,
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
    page_hwnds.push(dns_preset);

    let dns1 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[12],
        IDC_ED_V4_DNS1,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        ROW_Y0 + ROW_STEP * 2,
        &mut page_hwnds,
    );
    configure_edit(dns1, 32, "例: 1.1.1.1");
    let dns2 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[13],
        IDC_ED_V4_DNS2,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        ROW_Y0 + ROW_STEP * 3,
        &mut page_hwnds,
    );
    configure_edit(dns2, 32, "例: 8.8.8.8（任意）");
    let hint = b.label(
        "※固定IP時はDNS自動不可",
        SS_LEFT | SS_NOPREFIX,
        RIGHT_LABEL_X,
        HINT_Y,
        RIGHT_HINT_W,
    );
    page_hwnds.push(hint);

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
        page_hwnds,
    }
}

pub(super) fn build_ipv6_section(b: &DialogBuilder) -> ProtoFields {
    let mut page_hwnds = Vec::with_capacity(20);

    // 左列（IPv6 設定一式）を Tab 順で連続生成
    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[14],
        SS_LEFT,
        LEFT_LABEL_X,
        ROW_Y0 + 4,
        LEFT_LABEL_W,
    ));
    let mode = b.combo(IDC_ED_V6_MODE, 0, LEFT_INPUT_X, ROW_Y0, LEFT_INPUT_W, 140);
    add_combo_items(mode, &["変更しない", "自動 (SLAAC/DHCPv6)", "固定 IP"], 0);
    page_hwnds.push(mode);

    let addr = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[15],
        IDC_ED_V6_ADDR,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP,
        &mut page_hwnds,
    );
    configure_edit(addr, 45, "例: 2001:db8::50");
    let mask_or_prefix = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[16],
        IDC_ED_V6_PREFIX,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP * 2,
        &mut page_hwnds,
    );
    configure_edit(mask_or_prefix, 3, "例: 64");
    let gw = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[17],
        IDC_ED_V6_GW,
        (LEFT_LABEL_X, LEFT_LABEL_W),
        (LEFT_INPUT_X, LEFT_INPUT_W),
        ROW_Y0 + ROW_STEP * 3,
        &mut page_hwnds,
    );
    configure_edit(gw, 45, "例: fe80::1（任意）");

    // 右列（DNSv6 設定一式）を Tab 順で連続生成
    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[18],
        SS_LEFT,
        RIGHT_LABEL_X,
        ROW_Y0 + 4,
        RIGHT_LABEL_W,
    ));
    let dns_mode = b.combo(
        IDC_ED_V6_DNS_MODE,
        0,
        RIGHT_INPUT_X,
        ROW_Y0,
        RIGHT_INPUT_W,
        140,
    );
    add_combo_items(dns_mode, &["変更しない", "自動取得", "手動指定"], 0);
    page_hwnds.push(dns_mode);

    page_hwnds.push(b.label(
        PROFILE_EDIT_ACCEL_LABELS[19],
        SS_LEFT,
        RIGHT_LABEL_X,
        ROW_Y0 + ROW_STEP + 4,
        RIGHT_LABEL_W,
    ));
    let dns_preset = b.combo(
        IDC_ED_V6_DNS_PRESET,
        WS_VSCROLL,
        RIGHT_INPUT_X,
        ROW_Y0 + ROW_STEP,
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
    page_hwnds.push(dns_preset);

    let dns1 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[20],
        IDC_ED_V6_DNS1,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        ROW_Y0 + ROW_STEP * 2,
        &mut page_hwnds,
    );
    configure_edit(dns1, 45, "例: 2606:4700:4700::1111");
    let dns2 = b.labeled_ip_edit(
        PROFILE_EDIT_ACCEL_LABELS[21],
        IDC_ED_V6_DNS2,
        (RIGHT_LABEL_X, RIGHT_LABEL_W),
        (RIGHT_INPUT_X, RIGHT_INPUT_W),
        ROW_Y0 + ROW_STEP * 3,
        &mut page_hwnds,
    );
    configure_edit(dns2, 45, "例: 2001:4860:4860::8888（任意）");
    let hint = b.label(
        "※固定IPv6時はRA無効化",
        SS_LEFT | SS_NOPREFIX,
        RIGHT_LABEL_X,
        HINT_Y,
        RIGHT_HINT_W,
    );
    page_hwnds.push(hint);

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
        page_hwnds,
    }
}

/// IPv4 / IPv6 両方の設定状態を常時確認できる要約バーを作成する。
pub(super) fn build_summary_bar(b: &DialogBuilder) -> HWND {
    b.ctrl(
        "STATIC",
        "",
        SS_LEFT | SS_NOPREFIX,
        0,
        IDC_ED_SUMMARY as usize,
        (GROUP_X, SUMMARY_Y, GROUP_W, SUMMARY_H),
    )
}

pub(super) fn build_footer_buttons(b: &DialogBuilder, has_current_adapter: bool) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(TAB_X + TAB_W, right_edge);
        assert_eq!(BTN_CANCEL_RECT.0 + BTN_CANCEL_RECT.2, right_edge);
        assert!(right_edge < DLG_CLIENT_W);

        // 左列・右列の重なりなし＋グループボックス左右対称 12px 余白
        assert_eq!(LEFT_LABEL_X - GROUP_X, 12);
        const {
            assert!(LEFT_LABEL_X + LEFT_LABEL_W < LEFT_INPUT_X);
            assert!(LEFT_INPUT_X + LEFT_INPUT_W < RIGHT_LABEL_X);
            assert!(RIGHT_LABEL_X + RIGHT_LABEL_W < RIGHT_INPUT_X);
            assert!(TAB_Y + TAB_H < GROUP_Y);
            assert!(ROW_Y0 + ROW_STEP * 3 + 26 < HINT_Y);
            assert!(HINT_Y + 22 < GROUP_Y + GROUP_H);
            assert!(GROUP_Y + GROUP_H < SUMMARY_Y);
            assert!(SUMMARY_Y + SUMMARY_H < FOOTER_Y);
        }
        assert_eq!(right_edge - (RIGHT_INPUT_X + RIGHT_INPUT_W), 12);
        assert_eq!(RIGHT_LABEL_X + RIGHT_HINT_W, RIGHT_INPUT_X + RIGHT_INPUT_W);

        // 下端余白 14px とフッターボタン非重複
        assert_eq!(DLG_CLIENT_H - (FOOTER_Y + FOOTER_H), 14);
        assert!(BTN_IMPORT_RECT.0 + BTN_IMPORT_RECT.2 < BTN_SAVE_RECT.0);
        assert!(BTN_SAVE_RECT.0 + BTN_SAVE_RECT.2 < BTN_CANCEL_RECT.0);
    }
}
