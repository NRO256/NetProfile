//! キーボードショートカット一覧・読み取り専用テキスト閲覧モーダルダイアログ。

use std::cell::Cell;

use super::super::ffi::{
    BS_DEFPUSHBUTTON, EM_SETLIMITTEXT, ES_AUTOVSCROLL, ES_LEFT, ES_MULTILINE, ES_READONLY, HFONT,
    HWND, IDOK, SS_LEFT, SS_NOPREFIX, SendMessageW, WS_EX_CLIENTEDGE, WS_TABSTOP, WS_VSCROLL,
};
use super::super::helpers::{
    get_window_dpi, install_readonly_multiline_tab_subclass, scale_dpi, set_window_text,
};
use super::modal::{
    ControlSpec, ModalCommandResult, ModalHandler, create_modal_window, make_control,
    run_modal_loop,
};

struct TextViewHandler {
    done: Cell<bool>,
}

impl ModalHandler for TextViewHandler {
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

pub fn show_readonly_text_dialog(parent: HWND, font: HFONT, title: &str, body: &str) {
    let dpi = get_window_dpi(parent);
    let s = |v: i32| scale_dpi(v, dpi);
    let dlg = create_modal_window(parent, title, 540, 360, dpi);
    if dlg == 0 {
        return;
    }

    let label_text = format!("{title}:");
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "STATIC",
        text: &label_text,
        style: SS_LEFT | SS_NOPREFIX,
        ex_style: 0,
        id: 3099,
        x: s(12),
        y: s(10),
        w: s(516),
        h: s(20),
    });
    let edit = make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "EDIT",
        text: "",
        style: ES_LEFT | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_TABSTOP,
        ex_style: WS_EX_CLIENTEDGE,
        id: 3100,
        x: s(12),
        y: s(32),
        w: s(516),
        h: s(278),
    });
    // SAFETY: 32KB 制限を先に解除してから本文を設定する。
    unsafe {
        SendMessageW(edit, EM_SETLIMITTEXT, 0x7FFF_FFFE, 0);
    }
    set_window_text(edit, body);
    install_readonly_multiline_tab_subclass(edit);
    make_control(&ControlSpec {
        parent: dlg,
        font,
        class: "BUTTON",
        text: "閉じる(&X)",
        style: BS_DEFPUSHBUTTON | WS_TABSTOP,
        ex_style: 0,
        id: IDOK as usize,
        x: s(438),
        y: s(318),
        w: s(90),
        h: s(30),
    });

    let mut handler = TextViewHandler {
        done: Cell::new(false),
    };
    run_modal_loop(parent, dlg, edit, &mut handler);
}
