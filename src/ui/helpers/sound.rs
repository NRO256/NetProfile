//! 非同期ビープ音声通知モジュール。

use std::sync::atomic::{AtomicBool, Ordering};

use super::super::ffi::{Beep, MB_ICONERROR, MB_ICONINFORMATION, MessageBeep};

static SOUND_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_sound_enabled(enabled: bool) {
    SOUND_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_sound_enabled() -> bool {
    SOUND_ENABLED.load(Ordering::Relaxed)
}

pub fn play_sound_success() {
    if !is_sound_enabled() {
        return;
    }
    std::thread::spawn(|| unsafe {
        MessageBeep(MB_ICONINFORMATION);
        Beep(880, 90);
        Beep(1318, 120);
    });
}

pub fn play_sound_error() {
    if !is_sound_enabled() {
        return;
    }
    std::thread::spawn(|| unsafe {
        MessageBeep(MB_ICONERROR);
        Beep(440, 140);
        Beep(330, 180);
    });
}
