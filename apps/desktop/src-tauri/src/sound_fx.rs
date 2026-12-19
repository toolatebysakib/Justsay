use std::f32::consts::PI;
use std::sync::OnceLock;

const SAMPLE_RATE: u32 = 44_100;

/// Epidemic Sound — Pack A (Minimal Bubbly), normalized to 48kHz 16-bit PCM stereo WAV.
/// Start: "User Interface, Click, UI Buttons, Bubbly, Select" (197 ms)
/// End:   "User Interface, Click, UI Buttons, Bubbly, Option" (263 ms)
const START_PACK_A_WAV: &[u8] = include_bytes!("../sounds/start.wav");
const END_PACK_A_WAV: &[u8] = include_bytes!("../sounds/end.wav");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Start,
    End,
    Cancel,
}

static CANCEL_WAV: OnceLock<Vec<u8>> = OnceLock::new();

pub fn wav_bytes_for_cue(cue: SoundCue) -> &'static [u8] {
    match cue {
        SoundCue::Start => START_PACK_A_WAV,
        SoundCue::End => END_PACK_A_WAV,
        SoundCue::Cancel => CANCEL_WAV.get_or_init(synthesize_cancel_click).as_slice(),
    }
}

pub fn play(cue: SoundCue, enabled: bool) {
    if !enabled {
        return;
    }
    let _wav = wav_bytes_for_cue(cue);

    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        unsafe {
            PlaySoundW(
                _wav.as_ptr() as *const u16,
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
}

fn synthesize_cancel_click() -> Vec<u8> {
    // Subtle muted low click (330 Hz, 60ms, ~0.16 gain)
    let total_samples = ((SAMPLE_RATE as f32) * 0.060) as usize;
    let mut pcm = Vec::with_capacity(total_samples);
    let mut phase = 0.0f32;
    for i in 0..total_samples {
        let t_norm = i as f32 / total_samples as f32;
        let freq = 330.0 - 90.0 * t_norm;
        phase += 2.0 * PI * freq / SAMPLE_RATE as f32;
        let attack = (i as f32 / (SAMPLE_RATE as f32 * 0.005)).min(1.0);
        let decay = (-6.0 * t_norm).exp();
        let s = phase.sin() * attack * decay * 0.16;
        pcm.push((s.clamp(-1.0, 1.0) * 32767.0) as i16);
    }
    encode_wav_pcm16(&pcm)
}

fn encode_wav_pcm16(samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Channels = 1
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // ByteRate
    out.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
    out.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_and_cancel_cues_have_valid_wav_headers() {
        for cue in [SoundCue::Start, SoundCue::End, SoundCue::Cancel] {
            let wav = wav_bytes_for_cue(cue);
            assert!(wav.len() > 44);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[12..16], b"fmt ");
            assert_eq!(&wav[36..40], b"data");
            let audio_fmt = u16::from_le_bytes([wav[20], wav[21]]);
            assert_eq!(audio_fmt, 1, "expected standard Microsoft PCM WAV");
            let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
            assert_eq!(data_len + 44, wav.len());
            assert!(data_len > 2000);
        }
    }
}
