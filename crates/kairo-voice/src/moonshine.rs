//! Moonshine speech recognition on ONNX Runtime: the encoder turns 16 kHz
//! audio into features once; the decoder then writes one token at a time,
//! reusing its key/value cache, until it says it's done.

use std::borrow::Cow;
use std::path::Path;

use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor};

use crate::Error;
use crate::tokenizer::Tokenizer;

const START: i64 = 1;
const END: i64 = 2;
const RATE: usize = 16_000;
/// Moonshine is trained on clips up to about 30 s; longer dictations are
/// cut at their quietest moment between 20 and 30 s.
const MAX_CHUNK: usize = 30 * RATE;
const MIN_CHUNK: usize = 20 * RATE;

pub struct Model {
    _env: Environment,
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    layers: usize,
    heads: usize,
    head_dim: usize,
}

impl Model {
    pub fn load(dir: &Path) -> Result<Self, Error> {
        let files = ["encoder.onnx", "decoder.onnx", "tokenizer.json"].map(|name| dir.join(name));
        for path in &files {
            if !path.exists() {
                return Err(Error::MissingModel(path.clone()));
            }
        }
        let tokenizer = Tokenizer::from_json(&std::fs::read_to_string(&files[2])?).ok_or_else(|| Error::BadModel(files[2].clone()))?;
        let env = ort::init().with_name("kairo-voice").build()?;
        let encoder = session(&env, &files[0])?;
        let decoder = session(&env, &files[1])?;
        // Sizes differ between Tiny and Base: read them from the decoder.
        let cache: Vec<_> = decoder.inputs().iter().filter(|i| i.name().ends_with(".decoder.key")).collect();
        let shape = cache.first().and_then(|i| i.dtype().tensor_shape()).ok_or_else(|| Error::BadModel(files[1].clone()))?;
        let (heads, head_dim) = (shape[1] as usize, shape[3] as usize);
        Ok(Self { layers: cache.len(), heads, head_dim, _env: env, encoder, decoder, tokenizer })
    }

    /// The text spoken in `audio` (16 kHz mono, -1..1).
    pub fn transcribe(&mut self, audio: &[f32]) -> Result<String, Error> {
        let mut text = Vec::new();
        for chunk in chunks(audio) {
            let ids = self.decode(chunk)?;
            let piece = self.tokenizer.decode(&ids);
            if !piece.trim().is_empty() {
                text.push(piece.trim().to_owned());
            }
        }
        Ok(text.join(" "))
    }

    fn decode(&mut self, audio: &[f32]) -> Result<Vec<i64>, Error> {
        // Under 0.1 s there's nothing to read.
        if audio.len() < RATE / 10 {
            return Ok(Vec::new());
        }
        let mut encoded = self.encoder.run(ort::inputs![Tensor::from_array(([1usize, audio.len()], audio.to_vec()))?])?;
        let hidden = encoded.remove("last_hidden_state").ok_or(Error::Output("last_hidden_state"))?;
        drop(encoded);

        let empty = || Tensor::from_array(([1usize, self.heads, 0, self.head_dim], Vec::<f32>::new())).map(|t| t.into_dyn());
        let mut cache: Vec<(String, DynValue)> = Vec::new();
        for layer in 0..self.layers {
            for part in ["decoder.key", "decoder.value", "encoder.key", "encoder.value"] {
                cache.push((format!("past_key_values.{layer}.{part}"), empty()?));
            }
        }
        // Moonshine's own rule of thumb: about 6 tokens a second.
        let max_tokens = (audio.len() as f32 / RATE as f32 * 6.5).ceil() as usize + 4;
        let (mut tokens, mut last) = (Vec::new(), START);
        for step in 0..max_tokens {
            let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
                ("input_ids".into(), Tensor::from_array(([1usize, 1], vec![last]))?.into()),
                ("encoder_hidden_states".into(), (&hidden).into()),
                ("use_cache_branch".into(), Tensor::from_array(([1usize], vec![step > 0]))?.into()),
            ];
            inputs.extend(cache.iter().map(|(name, value)| (Cow::from(name.as_str()), value.into())));
            let mut outputs = self.decoder.run(inputs)?;
            let (shape, logits) = outputs["logits"].try_extract_tensor::<f32>()?;
            let vocab = *shape.last().ok_or(Error::Output("logits"))? as usize;
            let row = &logits[logits.len() - vocab..];
            let next = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(END, |(i, _)| i as i64);
            for (name, value) in &mut cache {
                // The encoder's part of the cache is made once, on the first step.
                if step == 0 || name.contains(".decoder.") {
                    let present = name.replace("past_key_values", "present");
                    *value = outputs.remove(&present).ok_or(Error::Output("present"))?;
                }
            }
            if next == END {
                break;
            }
            tokens.push(next);
            last = next;
        }
        Ok(tokens)
    }
}

fn session(env: &Environment, path: &Path) -> Result<Session, Error> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(4));
    Ok(Session::builder(env)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(ort::Error::from)?
        .with_intra_threads(threads)
        .map_err(ort::Error::from)?
        .commit_from_file(path)?)
}

/// `audio` in pieces of at most 30 s, each cut where it's quietest.
fn chunks(audio: &[f32]) -> Vec<&[f32]> {
    let mut out = Vec::new();
    let mut rest = audio;
    while rest.len() > MAX_CHUNK {
        let window = RATE / 10;
        let cut = (MIN_CHUNK..MAX_CHUNK - window)
            .step_by(window)
            .min_by(|&a, &b| energy(&rest[a..a + window]).total_cmp(&energy(&rest[b..b + window])))
            .map_or(MAX_CHUNK, |at| at + window / 2);
        let (head, tail) = rest.split_at(cut);
        out.push(head);
        rest = tail;
    }
    out.push(rest);
    out
}

fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_audio_is_cut_in_its_quietest_pause() {
        assert_eq!(chunks(&vec![0.1; 10 * RATE]).len(), 1);
        let mut audio = vec![0.5f32; 50 * RATE];
        // A pause at 25 s.
        audio[25 * RATE..25 * RATE + RATE / 2].fill(0.0);
        let parts = chunks(&audio);
        assert_eq!(parts.len(), 2);
        assert!((25 * RATE..25 * RATE + RATE / 2).contains(&parts[0].len()), "cut at {}", parts[0].len());
        assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), audio.len());
    }
}
