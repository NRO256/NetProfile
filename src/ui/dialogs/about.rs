//! バージョン情報モーダルダイアログ（MEMORY.md 規約準拠: 名前・作成者・版数・DLリンクのみ）。

use std::cell::Cell;

use super::super::ffi::{
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, ES_LEFT, ES_MULTILINE, ES_READONLY, HFONT, HWND, IDOK,
    WS_EX_CLIENTEDGE, WS_TABSTOP,
};
use super::super::helpers::{copy_text_to_clipboard, get_window_dpi, open_with_shell, scale_dpi};
use super::modal::{
    ControlSpec, ModalCommandResult, ModalHandler, create_modal_window, make_control,
    run_modal_loop,
};

const DOWNLOAD_URL: &str = "https://github.com/NRO256/NetProfile/releases";
const IDC_ABOUT_OPEN_DL: u16 = 3001;
const IDC_ABOUT_COPY_DL: u16 = 3002;

struct AboutHandler {
    done: Cell<bool>,
}

impl ModalHandler for AboutHandler {
    fn on_command(&mut self, dlg: HWND, ctrl_id: u16, _notify_code: u16) -> ModalCommandResult {
        match ctrl_id {
            IDC_ABOUT_OPEN_DL => {
                open_with_shell(dlg, DOWNLOAD_URL);
                ModalCommandResult::Handled
            }
            IDC_ABOUT_COPY_DL => {
                copy_text_to_clipboard(dlg, DOWNLOAD_URL);
                ModalCommandResult::Handled
            }
            x if x == IDOK as u16 => {
                self.done.set(true);
                ModalCommandResult::Handled
            }
            _ => ModalCommandResult::Unhandled,
        }
    }

    fn is_done(&self) -> bool {
        self.done.get()
    }

    fn mark_cancel(&mut self) {
        self.done.set(true);
    }
}

/// シンプルなバージョン情報ダイアログ（ソフトウェア名・作成者・バージョン番号・ダウンロード先リンクのみ）。
pub fn show_about_dialog(parent: HWND, font: HFONT) {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, "バージョン情報", 440, 178, dpi);
    if dlg == 0 {
        return;
    }

    let info_text = format!(
        "ソフトウェア名: NetProfile\r\n作成者: NRO / Antigravity\r\nバージョン: v{}\r\nダウンロード先: {}",
        env!("CARGO_PKG_VERSION"),
        DOWNLOAD_URL
    );
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "EDIT",
        text: &info_text,
        style: ES_LEFT | ES_MULTILINE | ES_READONLY | WS_TABSTOP,
        ex_style: WS_EX_CLIENTEDGE,
        id: 3000,
        x: s(14),
        y: s(14),
        w: s(412),
        h: s(108),
    });
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "BUTTON",
        text: "ダウンロード先を開く(&D)",
        style: BS_PUSHBUTTON | WS_TABSTOP,
        ex_style: 0,
        id: IDC_ABOUT_OPEN_DL as usize,
        x: s(14),
        y: s(134),
        w: s(176),
        h: s(30),
    });
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "BUTTON",
        text: "URLコピー(&C)",
        style: BS_PUSHBUTTON | WS_TABSTOP,
        ex_style: 0,
        id: IDC_ABOUT_COPY_DL as usize,
        x: s(198),
        y: s(134),
        w: s(110),
        h: s(30),
    });
    let btn_ok = make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "BUTTON",
        text: "閉じる(&X)",
        style: BS_DEFPUSHBUTTON | WS_TABSTOP,
        ex_style: 0,
        id: IDOK as usize,
        x: s(336),
        y: s(134),
        w: s(90),
        h: s(30),
    });

    let mut handler = AboutHandler {
        done: Cell::new(false),
    };
    run_modal_loop(parent, dlg, btn_ok, &mut handler);
}
