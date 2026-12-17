//! バージョン情報モーダルダイアログ（MEMORY.md 共通規約準拠: ソフトウェア名・作成者・バージョン・ライセンスと閉じるボタンのみ）。

use std::cell::Cell;

use super::super::ffi::{
    BS_DEFPUSHBUTTON, ES_LEFT, ES_MULTILINE, ES_READONLY, HFONT, HWND, IDOK, SS_LEFT, SS_NOPREFIX,
    WS_EX_CLIENTEDGE, WS_TABSTOP,
};
use super::super::helpers::{get_window_dpi, install_readonly_multiline_tab_subclass, scale_dpi};
use super::modal::{
    ControlSpec, ModalCommandResult, ModalHandler, create_modal_window, make_control,
    run_modal_loop,
};

struct AboutHandler {
    done: Cell<bool>,
}

impl ModalHandler for AboutHandler {
    fn on_command(&mut self, _dlg: HWND, ctrl_id: u16, _notify_code: u16) -> ModalCommandResult {
        if ctrl_id == IDOK as u16 {
            self.done.set(true);
            return ModalCommandResult::Handled;
        }
        ModalCommandResult::Unhandled
    }

    fn is_done(&self) -> bool {
        self.done.get()
    }

    fn mark_cancel(&mut self) {
        self.done.set(true);
    }
}

/// シンプルなバージョン情報ダイアログ（ソフトウェア名・作成者・バージョン番号・ライセンス・閉じるボタンのみ）。
pub fn show_about_dialog(parent: HWND, font: HFONT) {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, "バージョン情報", 360, 178, dpi);
    if dlg == 0 {
        return;
    }

    let info_text = format!(
        "ソフトウェア名: NetProfile\r\n作成者: NRO / Antigravity\r\nバージョン: v{}\r\nライセンス: MIT License",
        env!("CARGO_PKG_VERSION"),
    );
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "STATIC",
        text: "バージョン情報:",
        style: SS_LEFT | SS_NOPREFIX,
        ex_style: 0,
        id: 2999,
        x: s(14),
        y: s(10),
        w: s(332),
        h: s(20),
    });
    let edit = make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "EDIT",
        text: &info_text,
        style: ES_LEFT | ES_MULTILINE | ES_READONLY | WS_TABSTOP,
        ex_style: WS_EX_CLIENTEDGE,
        id: 3000,
        x: s(14),
        y: s(32),
        w: s(332),
        h: s(94),
    });
    install_readonly_multiline_tab_subclass(edit);
    let btn_ok = make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "BUTTON",
        text: "閉じる(&X)",
        style: BS_DEFPUSHBUTTON | WS_TABSTOP,
        ex_style: 0,
        id: IDOK as usize,
        x: s(256),
        y: s(136),
        w: s(90),
        h: s(30),
    });

    let mut handler = AboutHandler {
        done: Cell::new(false),
    };
    run_modal_loop(parent, dlg, btn_ok, &mut handler);
}
