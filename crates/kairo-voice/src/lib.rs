//! Offline voice typing (docs/PLAN.md, Voice Typing).
//!
//! 1. [`audio`]: microphone audio is cleaned by RNNoise (which also says
//!    how likely each 10 ms is speech) and brought to 16 kHz.
//! 2. [`vad`]: decides when you've finished speaking.
//! 3. [`moonshine`] on ONNX Runtime, or [`tinyasr`], turns the audio into text.
//! 4. [`models`]: the downloadable models and where they live.
//!
//! It runs in the `kairo-voice` worker process, so model memory is freed
//! when the worker exits and a runtime crash can't take the UI down.

#[cfg(feature = "engine")]
pub mod audio;
pub mod languages;
pub mod models;
#[cfg(feature = "engine")]
pub mod moonshine;
#[cfg(feature = "engine")]
pub mod tinyasr;
#[cfg(feature = "engine")]
mod tokenizer;
#[cfg(feature = "engine")]
pub mod vad;

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not determine the user's data directory")]
    NoDataDir,
    #[error("voice model missing: {0} (download one in Kairo → Voice Typing)")]
    MissingModel(PathBuf),
    #[error("{0}: not a voice model Kairo can read")]
    BadModel(PathBuf),
    #[error("the voice model gave no {0}")]
    Output(&'static str),
    #[cfg(feature = "engine")]
    #[error("speech runtime: {0}")]
    Ort(#[from] ort::Error),
    #[error("download failed: {0}")]
    Download(String),
    #[error("{0} didn't match its checksum; try again")]
    Checksum(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
