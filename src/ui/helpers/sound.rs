//! インメモリ PCM サイン波（`winmm::PlaySoundW`）による控えめな音声通知モジュール。

use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::super::ffi::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

const SAMPLE_RATE: u32 = 22_050;
const NOTE_GAP_MS: u32 = 15;
const AMPLITUDE: f64 = 0.08;

static SOUND_ENABLED: AtomicBool = AtomicBool::new(true);
static SUCCESS_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static ERROR_WAV: OnceLock<Vec<u8>> = OnceLock::new();

pub fn set_sound_enabled(enabled: bool) {
    SOUND_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn is_sound_enabled() -> bool {
    SOUND_ENABLED.load(Ordering::Relaxed)
}

/// 再生中の非同期効果音を即座に停止する（アプリ終了時に呼ぶ）。
pub fn stop_all_sounds() {
    // SAFETY: NULL 指定で現在の非同期 PlaySoundW 再生を停止する。
    unsafe {
        PlaySoundW(std::ptr::null(), 0, 0);
    }
}

/// 指定周波数・時間（ms）の列から 16bit モノラル 22,050Hz PCM WAV バイト列を合成する。
/// 各音符にサイン二乗フェードイン/アウトを施し、クリックノイズを抑える。
fn build_pcm_wav(notes: &[(f64, u32)], amplitude: f64) -> Vec<u8> {
    let gap_samples = ((SAMPLE_RATE * NOTE_GAP_MS) / 1000) as usize;
    let mut pcm: Vec<i16> = Vec::new();
    let clamped_amp = amplitude.clamp(0.0, 0.99) * f64::from(i16::MAX);

    for (note_idx, &(freq, ms)) in notes.iter().enumerate() {
        if note_idx > 0 {
            pcm.resize(pcm.len() + gap_samples, 0);
        }
        let n_samples = ((SAMPLE_RATE as u64 * u64::from(ms)) / 1000) as usize;
        if n_samples == 0 {
            continue;
        }
        let fade = ((SAMPLE_RATE / 100) as usize).min(n_samples / 2);
        for i in 0..n_samples {
            let env = if fade > 0 && i < fade {
                let s = ((i as f64 / fade as f64) * FRAC_PI_2).sin();
                s * s
            } else if fade > 0 && i >= n_samples - fade {
                let rem = n_samples - 1 - i;
                let s = ((rem as f64 / fade as f64) * FRAC_PI_2).sin();
                s * s
            } else {
                1.0
            };
            let phase = TAU * freq * (i as f64) / f64::from(SAMPLE_RATE);
            let sample = (phase.sin() * clamped_amp * env).round();
            pcm.push(sample.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16);
        }
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = SAMPLE_RATE * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt チャンクサイズ
    wav.extend_from_slice(&1u16.to_le_bytes()); // フォーマット ID = 1 (PCM)
    wav.extend_from_slice(&1u16.to_le_bytes()); // チャンネル数 = 1 (モノラル)
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // ブロックアライン
    wav.extend_from_slice(&16u16.to_le_bytes()); // ビット深度
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

fn play_static_wav(wav: &'static [u8], sync: bool) {
    let mode = if sync { SND_SYNC } else { SND_ASYNC };
    // SAFETY: wav は OnceLock によりプロセス終了まで生存する有効なインメモリ WAV バッファ。
    unsafe {
        PlaySoundW(
            wav.as_ptr().cast::<u16>(),
            0,
            SND_MEMORY | mode | SND_NODEFAULT,
        );
    }
}

pub fn play_sound_success() {
    if !is_sound_enabled() {
        return;
    }
    let wav = SUCCESS_WAV.get_or_init(|| build_pcm_wav(&[(660.0, 50), (880.0, 70)], AMPLITUDE));
    play_static_wav(wav, false);
}

pub fn play_sound_error() {
    if !is_sound_enabled() {
        return;
    }
    let wav = ERROR_WAV.get_or_init(|| build_pcm_wav(&[(440.0, 80), (330.0, 110)], AMPLITUDE));
    play_static_wav(wav, false);
}

/// CLI 非ポップアップ終了時にプロセス終了で音が途切れないよう同期再生する。
pub fn play_sound_success_sync() {
    if !is_sound_enabled() {
        return;
    }
    let wav = SUCCESS_WAV.get_or_init(|| build_pcm_wav(&[(660.0, 50), (880.0, 70)], AMPLITUDE));
    play_static_wav(wav, true);
}

/// CLI 非ポップアップ終了時にプロセス終了で音が途切れないよう同期再生する。
pub fn play_sound_error_sync() {
    if !is_sound_enabled() {
        return;
    }
    let wav = ERROR_WAV.get_or_init(|| build_pcm_wav(&[(440.0, 80), (330.0, 110)], AMPLITUDE));
    play_static_wav(wav, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_pcm_wav_header_and_amplitude() {
        let wav = build_pcm_wav(&[(660.0, 50), (880.0, 70)], AMPLITUDE);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");

        let riff_size = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize;
        let data_size = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(riff_size, wav.len() - 8);
        assert_eq!(data_size, wav.len() - 44);
        assert_eq!(data_size % 2, 0);

        let mut peak = 0i32;
        for chunk in wav[44..].as_chunks::<2>().0 {
            let sample = i16::from_le_bytes(*chunk);
            peak = peak.max(i32::from(sample).abs());
        }
        assert!(peak > 1000 && peak <= 3276, "unexpected peak: {peak}");
    }
}
