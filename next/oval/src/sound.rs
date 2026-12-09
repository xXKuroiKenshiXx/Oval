//! Tiny interface sounds, synthesized in code (no audio files to ship).

use std::sync::OnceLock;

const RATE: u32 = 22_050;

#[derive(Clone, Copy)]
pub enum Sound {
    /// A download finished.
    Done,
    /// Something was selected.
    Tick,
}

/// A frequency that stands for filtered noise (the grit of an impact).
const NOISE: f32 = 0.0;

/// One struck note: (frequency Hz, start s, length s, volume 0..1).
type Note = (f32, f32, f32, f32);

fn notes(s: Sound) -> &'static [Note] {
    match s {
        Sound::Done => &[(1046.5, 0.0, 0.35, 0.30), (1568.0, 0.11, 0.55, 0.34)],
        // A hammer knocking on rock: a low body plus two uneven overtones
        // that die almost at once, over a click of noise.
        Sound::Tick => &[(190.0, 0.0, 0.11, 0.42), (437.0, 0.0, 0.06, 0.18), (1130.0, 0.0, 0.022, 0.09), (NOISE, 0.0, 0.016, 0.30)],
    }
}

fn samples(notes: &[Note]) -> Vec<i16> {
    let end = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max);
    let mut mix = vec![0.0f32; (end * RATE as f32) as usize];
    for &(freq, start, len, volume) in notes {
        let first = (start * RATE as f32) as usize;
        let count = (len * RATE as f32) as usize;
        // Fixed seed: the sound is the same every time.
        let (mut seed, mut grit) = (0x2545_f491u32, 0.0f32);
        for i in 0..count {
            let Some(slot) = mix.get_mut(first + i) else { break };
            let t = i as f32 / RATE as f32;
            // Struck things start at once and fade fast; bells ease in.
            let attack = if freq < 600.0 || freq == NOISE { 0.001 } else { 0.004 };
            let envelope = (t / attack).min(1.0) * (-5.0 * t / len).exp();
            let wave = if freq == NOISE {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                // One-pole low-pass: stone, not hiss.
                grit += 0.35 * ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0 - grit);
                grit
            } else {
                (std::f32::consts::TAU * freq * t).sin()
            };
            *slot += wave * envelope * volume;
        }
    }
    mix.iter().map(|v| (v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).collect()
}

fn wav(notes: &[Note]) -> Vec<u8> {
    let data: Vec<u8> = samples(notes).iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

/// The sound's bytes live as long as the app: Windows plays them in the
/// background straight from this memory.
fn bytes(s: Sound) -> &'static [u8] {
    static DONE: OnceLock<Vec<u8>> = OnceLock::new();
    static TICK: OnceLock<Vec<u8>> = OnceLock::new();
    let cell = match s {
        Sound::Done => &DONE,
        Sound::Tick => &TICK,
    };
    cell.get_or_init(|| wav(notes(s)))
}

#[cfg(windows)]
pub fn play(s: Sound) {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u8, module: *const u8, flags: u32) -> i32;
    }
    const ASYNC: u32 = 0x1;
    const NODEFAULT: u32 = 0x2;
    const MEMORY: u32 = 0x4;
    // SAFETY: the buffer is a complete WAV with a 'static lifetime.
    unsafe {
        PlaySoundW(bytes(s).as_ptr(), std::ptr::null(), ASYNC | NODEFAULT | MEMORY);
    }
}

/// PulseAudio/PipeWire or ALSA's player; silent when neither exists.
#[cfg(not(windows))]
pub fn play(s: Sound) {
    let name = match s {
        Sound::Done => "oval-done.wav",
        Sound::Tick => "oval-tick.wav",
    };
    let file = std::env::temp_dir().join(name);
    if std::fs::write(&file, bytes(s)).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for player in ["paplay", "aplay"] {
            if std::process::Command::new(player).arg(&file).status().is_ok_and(|s| s.success()) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_valid_audible_wav() {
        for s in [Sound::Done, Sound::Tick] {
            let w = bytes(s);
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize, w.len() - 44);
            assert!(samples(notes(s)).iter().any(|v| v.unsigned_abs() > 1000));
        }
    }
}
