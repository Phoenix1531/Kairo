//! TinyASR, Telegram's speech recognition, in the language you speak.

use std::path::Path;

use tinyasr::{DEFAULT_BEAM, Files, Models, Transcription};

use crate::{Error, languages};

pub struct Model {
    models: Models,
    code: &'static str,
}

impl Model {
    pub fn load(dir: &Path, language: &str) -> Result<Self, Error> {
        let (_, code, pack) = languages::language(language);
        let read = |name| std::fs::read(dir.join(name)).map_err(|_| Error::MissingModel(dir.join(name)));
        let (asr, vad) = (read(pack.0)?, read(languages::VAD.0)?);
        let mut models = Models::load(Files { asr: &asr, vad: &vad }).map_err(|_| Error::BadModel(dir.join(pack.0)))?;
        models.set_threads(std::thread::available_parallelism().map_or(4, |n| n.get().min(4)));
        Ok(Self { models, code })
    }

    /// The text spoken in `audio` (16 kHz mono, -1..1).
    pub fn transcribe(&self, audio: &[f32]) -> String {
        let mut text = String::new();
        for word in Transcription::new(&self.models, audio, &[self.code], DEFAULT_BEAM).flatten() {
            // Not every language puts spaces between words.
            if !text.is_empty() && !word.join {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        text
    }
}
