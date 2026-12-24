//! Tiny synthesised sound effects, played through the Windows mixer.

use chesscore::board::*;

pub struct Sound {
    step: &'static [u8],
    take: &'static [u8],
    check: &'static [u8],
    good: &'static [u8],
    alert: &'static [u8],
    end: &'static [u8],
}

const RATE: usize = 22_050;

/// Build a mono 16-bit WAV from a function of time in seconds.
/// Leaked on purpose: Windows reads the buffer while it plays, and there are only six.
fn wav(secs: f32, f: impl Fn(f32, f32) -> f32) -> &'static [u8] {
    let n = (secs * RATE as f32) as usize;
    let mut out = Vec::with_capacity(44 + n * 2);
    out.extend(b"RIFF");
    out.extend((36 + n as u32 * 2).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend((RATE as u32).to_le_bytes());
    out.extend((RATE as u32 * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((n as u32 * 2).to_le_bytes());
    let mut seed = 9;
    for i in 0..n {
        let noise = (splitmix(&mut seed) % 2001) as f32 / 1000.0 - 1.0;
        let v = f(i as f32 / RATE as f32, noise).clamp(-1.0, 1.0);
        out.extend(((v * 32000.0) as i16).to_le_bytes());
    }
    Box::leak(out.into_boxed_slice())
}

fn tone(t: f32, hz: f32) -> f32 {
    (t * hz * std::f32::consts::TAU).sin()
}
/// A note that starts at `at` and rings out.
fn note(t: f32, at: f32, hz: f32) -> f32 {
    if t < at { 0.0 } else { (tone(t, hz) + 0.3 * tone(t, hz * 2.0)) * (-(t - at) * 14.0).exp() * ((t - at) * 400.0).min(1.0) }
}
/// A wooden knock.
fn knock(t: f32, noise: f32, hz: f32) -> f32 {
    noise * 0.5 * (-t * 420.0).exp() + (tone(t, hz) * 0.6 + tone(t, hz * 2.7) * 0.25) * (-t * 75.0).exp()
}

impl Sound {
    pub fn new() -> Sound {
        Sound {
            step: wav(0.10, |t, n| 0.55 * knock(t, n, 330.0)),
            take: wav(0.13, |t, n| 0.7 * knock(t, n, 230.0) + if t > 0.035 { 0.4 * knock(t - 0.035, n, 420.0) } else { 0.0 }),
            check: wav(0.22, |t, n| 0.5 * knock(t, n, 330.0) + 0.16 * note(t, 0.02, 880.0)),
            good: wav(0.45, |t, _| 0.17 * (note(t, 0.0, 659.0) + note(t, 0.09, 988.0))),
            alert: wav(0.40, |t, _| 0.2 * (note(t, 0.0, 311.0) + note(t, 0.12, 233.0))),
            end: wav(0.75, |t, _| 0.15 * (note(t, 0.0, 523.0) + note(t, 0.12, 659.0) + note(t, 0.24, 784.0))),
        }
    }

    fn play(&self, data: &'static [u8], on: bool) {
        if !on {
            return;
        }
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Media::Audio::*;
            // SAFETY: with SND_MEMORY the pointer is a WAV image, and it lives forever.
            PlaySoundW(data.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
        #[cfg(not(windows))]
        let _ = data;
    }

    pub fn play_for(&self, before: &Position, m: Move, on: bool) {
        let s = if before.make(m).in_check() {
            self.check
        } else if m.is_capture() {
            self.take
        } else {
            self.step
        };
        self.play(s, on);
    }
    pub fn play_good(&self, on: bool) {
        self.play(self.good, on);
    }
    pub fn play_alert(&self, on: bool) {
        self.play(self.alert, on);
    }
    pub fn play_end(&self, on: bool) {
        self.play(self.end, on);
    }
}
