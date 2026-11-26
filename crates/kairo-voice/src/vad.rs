//! When you've finished speaking, from RNNoise's per-frame speech
//! probability: some speech, then a long enough pause.

/// Each [`crate::audio::Frame`] is 10 ms.
const FRAME_MS: u32 = 10;
const SPEECH: f32 = 0.6;
const QUIET: f32 = 0.3;
/// Speech must last this long to count, so a click or a cough doesn't.
const MIN_SPEECH_MS: u32 = 150;

#[derive(Debug, Clone)]
pub struct Endpoint {
    /// Pause that ends the dictation; 0 never ends it.
    silence_ms: u32,
    run_ms: u32,
    quiet_ms: u32,
    heard: bool,
    frame: usize,
    /// First and last frame of speech, to trim silence before the model.
    pub first: Option<usize>,
    pub last: Option<usize>,
}

impl Endpoint {
    pub fn new(silence_ms: u32) -> Self {
        Self { silence_ms, run_ms: 0, quiet_ms: 0, heard: false, frame: 0, first: None, last: None }
    }

    /// Whether anything that counts as speech has been heard.
    pub fn heard(&self) -> bool {
        self.heard
    }

    /// Feeds one frame's speech probability; true once a pause after
    /// speech is long enough to stop.
    pub fn update(&mut self, speech: f32) -> bool {
        let frame = self.frame;
        self.frame += 1;
        if speech >= SPEECH {
            self.run_ms += FRAME_MS;
            self.quiet_ms = 0;
            if self.run_ms >= MIN_SPEECH_MS {
                if !self.heard {
                    self.first = Some(frame + 1 - (self.run_ms / FRAME_MS) as usize);
                }
                self.heard = true;
            }
            if self.heard {
                self.last = Some(frame);
            }
        } else if speech < QUIET {
            self.run_ms = 0;
            self.quiet_ms += FRAME_MS;
        }
        self.heard && self.silence_ms > 0 && self.quiet_ms >= self.silence_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_after_speech_then_a_pause() {
        let mut e = Endpoint::new(2_000);
        // A long quiet start never stops it: nothing said yet.
        assert!((0..300).all(|_| !e.update(0.05)));
        // A 50 ms blip isn't speech.
        assert!((0..5).all(|_| !e.update(0.9)));
        assert!((0..10).all(|_| !e.update(0.1)));
        assert!(!e.heard());
        assert!((0..100).all(|_| !e.update(0.9)));
        assert!(e.heard());
        assert_eq!(e.first, Some(315));
        // 1.99 s of pause: not yet; 2 s: done.
        assert!((0..199).all(|_| !e.update(0.1)));
        assert!(e.update(0.1));
        assert_eq!(e.last, Some(414));
    }

    #[test]
    fn zero_never_stops() {
        let mut e = Endpoint::new(0);
        (0..50).for_each(|_| {
            e.update(0.9);
        });
        assert!((0..1_000).all(|_| !e.update(0.0)));
    }
}
