//! Microphone audio on its way to the model: RNNoise noise suppression at
//! 48 kHz, which also says how likely each 10 ms frame is speech, then
//! down to the 16 kHz Moonshine expects.

use nnnoiseless::DenoiseState;

/// RNNoise's frame: 10 ms at 48 kHz.
pub const FRAME: usize = DenoiseState::FRAME_SIZE;
pub const RATE_IN: u32 = 48_000;
pub const RATE_OUT: u32 = 16_000;
/// How much of RNNoise's output the model hears, the rest being the raw
/// signal. Fully denoised audio has artifacts that cost Moonshine more
/// accuracy than the noise did (measured on noisy speech: at 0 dB SNR,
/// 100% made "fellow Americans" into "fellow nurse"; 30% matched the raw
/// audio while softening the noise).
const CLEANUP: f32 = 0.3;

/// One 10 ms frame's loudness (0–1, for the level meter) and how likely
/// it is speech (0–1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub level: f32,
    pub speech: f32,
}

pub struct Cleaner {
    rnnoise: Box<DenoiseState<'static>>,
    /// Whether the model hears some of RNNoise's output ([`CLEANUP`]) or
    /// only the raw input. Speech detection uses RNNoise either way.
    denoise: bool,
    pending: Vec<f32>,
    /// DC blocker state: some microphones sit far off zero.
    dc_in: f32,
    dc_out: f32,
    down: Downsampler,
    /// Cleaned audio at 16 kHz.
    pub out: Vec<f32>,
}

impl Cleaner {
    pub fn new(denoise: bool) -> Self {
        Self { rnnoise: DenoiseState::new(), denoise, pending: Vec::new(), dc_in: 0.0, dc_out: 0.0, down: Downsampler::new(), out: Vec::new() }
    }

    /// Takes 48 kHz mono samples (-1..1); returns a [`Frame`] per whole
    /// 10 ms frame processed.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Frame> {
        // A one-pole high-pass at ~10 Hz removes any DC offset.
        for &s in samples {
            self.dc_out = s - self.dc_in + 0.9987 * self.dc_out;
            self.dc_in = s;
            self.pending.push(self.dc_out);
        }
        let mut frames = Vec::new();
        let mut input = [0f32; FRAME];
        let mut output = [0f32; FRAME];
        let whole = self.pending.len() / FRAME * FRAME;
        for chunk in self.pending[..whole].chunks_exact(FRAME) {
            // RNNoise works in 16-bit sample units.
            for (i, s) in chunk.iter().enumerate() {
                input[i] = s * 32768.0;
            }
            let speech = self.rnnoise.process_frame(&mut output, &input);
            let mix = if self.denoise { CLEANUP } else { 0.0 };
            let cleaned: Vec<f32> = output.iter().zip(&input).map(|(o, i)| (o * mix + i * (1.0 - mix)) / 32768.0).collect();
            self.out.extend(self.down.push(&cleaned));
            let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / FRAME as f32).sqrt();
            frames.push(Frame { level: level(rms), speech });
        }
        self.pending.drain(..whole);
        frames
    }
}

/// Loudness for a meter: -60 dBFS and below is 0, full scale is 1.
fn level(rms: f32) -> f32 {
    ((20.0 * rms.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// 48 kHz to 16 kHz: a windowed-sinc low-pass at 7.2 kHz, then every
/// third sample.
pub struct Downsampler {
    taps: Vec<f32>,
    history: Vec<f32>,
    phase: usize,
}

impl Downsampler {
    pub fn new() -> Self {
        const N: usize = 63;
        let cutoff = 7_200.0 / RATE_IN as f32;
        let mid = (N / 2) as f32;
        let mut taps: Vec<f32> = (0..N)
            .map(|i| {
                let x = i as f32 - mid;
                let sinc = if x == 0.0 { 2.0 * cutoff } else { (2.0 * std::f32::consts::PI * cutoff * x).sin() / (std::f32::consts::PI * x) };
                let window = 0.42 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos()
                    + 0.08 * (4.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos();
                sinc * window
            })
            .collect();
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Self { history: vec![0.0; N - 1], taps, phase: 0 }
    }

    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(input.len() / 3 + 1);
        for &s in input {
            self.history.push(s);
            if self.phase == 0 {
                let start = self.history.len() - self.taps.len();
                out.push(self.history[start..].iter().zip(&self.taps).map(|(h, t)| h * t).sum());
            }
            self.phase = (self.phase + 1) % 3;
            // Keep only what the next output needs.
            if self.history.len() > 4096 {
                let keep = self.taps.len() - 1;
                self.history.drain(..self.history.len() - keep);
            }
        }
        out
    }
}

impl Default for Downsampler {
    fn default() -> Self {
        Self::new()
    }
}

/// A WAV file as 48 kHz mono samples: 16-bit PCM, any channel count, at
/// 16 or 48 kHz (16 kHz is stretched, so files take the microphone's path).
pub fn read_wav(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut channels, mut rate, mut bits, mut data) = (0u16, 0u32, 0u16, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = bytes.get(at + 8..(at + 8 + len).min(bytes.len()))?;
        match id {
            b"fmt " => {
                channels = u16::from_le_bytes(body.get(2..4)?.try_into().ok()?);
                rate = u32::from_le_bytes(body.get(4..8)?.try_into().ok()?);
                bits = u16::from_le_bytes(body.get(14..16)?.try_into().ok()?);
            }
            b"data" => data = Some(body),
            _ => {}
        }
        at += 8 + len + len % 2;
    }
    let data = data?;
    if bits != 16 || channels == 0 || !(rate == RATE_IN || rate == RATE_OUT) {
        return None;
    }
    let mono: Vec<f32> = data
        .chunks_exact(2 * channels as usize)
        .map(|f| f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).sum::<f32>() / channels as f32)
        .collect();
    if rate == RATE_IN {
        return Some(mono);
    }
    // 16 kHz: three samples each, linearly between neighbours.
    let mut up = Vec::with_capacity(mono.len() * 3);
    for (i, &s) in mono.iter().enumerate() {
        let next = mono.get(i + 1).copied().unwrap_or(s);
        up.extend([s, s + (next - s) / 3.0, s + 2.0 * (next - s) / 3.0]);
    }
    Some(up)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, secs: f32) -> Vec<f32> {
        (0..(RATE_IN as f32 * secs) as usize).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / RATE_IN as f32).sin() * 0.5).collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn downsampler_keeps_speech_and_drops_what_would_alias() {
        let low = Downsampler::new().push(&tone(1_000.0, 0.5));
        let high = Downsampler::new().push(&tone(10_000.0, 0.5));
        assert_eq!(low.len(), 8_000);
        // Past the filter's start-up.
        assert!((rms(&low[200..]) - 0.5 / 2f32.sqrt()).abs() < 0.02, "1 kHz kept: {}", rms(&low[200..]));
        assert!(rms(&high[200..]) < 0.01, "10 kHz removed: {}", rms(&high[200..]));
    }

    #[test]
    fn cleaner_frames_and_levels() {
        let mut cleaner = Cleaner::new(true);
        let frames = cleaner.push(&tone(440.0, 0.1));
        assert_eq!(frames.len(), 10);
        assert_eq!(cleaner.out.len(), 1_600);
        assert!(frames[5].level > 0.8);
        assert!(Cleaner::new(true).push(&vec![0.0; FRAME])[0].level == 0.0);
        // A constant offset reads as silence once the blocker settles.
        let mut offset = Cleaner::new(true);
        let frames = offset.push(&vec![-0.73; RATE_IN as usize]);
        assert!(frames.last().unwrap().level < 0.05, "{:?}", frames.last());
    }

    #[test]
    fn reads_16_khz_wav_at_48() {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(16_000u32.to_le_bytes());
        wav.extend(32_000u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(4u32.to_le_bytes());
        wav.extend(0i16.to_le_bytes());
        wav.extend(16_384i16.to_le_bytes());
        let samples = read_wav(&wav).unwrap();
        assert_eq!(samples.len(), 6);
        assert!((samples[3] - 0.5).abs() < 1e-6);
    }
}
