//! Screen text recognition (docs/PLAN.md §3, Text Extractor).
//!
//! The pipeline is PP-OCRv5's two models on ONNX Runtime, wrapped in
//! screen-specific steps:
//!
//! 1. [`prep`]: invert dark themes and enlarge small regions, because the
//!    models were trained mostly on dark text on light, larger than UI text.
//! 2. [`detect`]: the detection model marks where text lines are.
//! 3. [`recognize`]: the recognition model reads each line.
//! 4. [`layout`]: lines become text, in reading order, keeping the
//!    indentation of code and blank lines between paragraphs.
//!
//! It runs in the `kairo-ocr` worker process, so model memory is freed when
//! the worker exits and a runtime crash can't take the UI down.

mod detect;
pub mod layout;
mod prep;
mod recognize;

use std::path::{Path, PathBuf};

use image::RgbImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

pub use detect::Rect;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not determine the user's data directory")]
    NoDataDir,
    #[error(
        "OCR model missing: {0} (reinstall Kairo, or put the models in ~/.local/share/kairo/models)"
    )]
    MissingModel(PathBuf),
    #[error("{0}: no character list found")]
    BadDictionary(PathBuf),
    #[error("OCR runtime: {0}")]
    Ort(#[from] ort::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// One recognised line, in the coordinates of the image passed to
/// [`Engine::read`].
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub rect: Rect,
    /// Mean probability of the recognised characters, 0–1.
    pub confidence: f32,
}

pub struct Engine {
    _env: Environment,
    det: Session,
    rec: Session,
    /// The recogniser's characters; class `i + 1` is `dict[i]`.
    dict: Vec<String>,
}

impl Engine {
    /// Where the models are: `kairo/models` under `$XDG_DATA_HOME` (models
    /// the user added), then under each of `$XDG_DATA_DIRS` (the package's,
    /// in `/usr/share`). Each holds `det/` and `rec-en/` with PaddlePaddle's
    /// `inference.onnx` and `inference.yml`. With none found, returns the
    /// user's directory so the error names it.
    pub fn default_models_dir() -> Result<PathBuf, Error> {
        let user = directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|dirs| dirs.data_dir().join("models"))
            .ok_or(Error::NoDataDir)?;
        let system_dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
        let found = std::iter::once(user.clone())
            .chain(
                system_dirs
                    .split(':')
                    .filter(|d| !d.is_empty())
                    .map(|d| Path::new(d).join("kairo/models")),
            )
            .find(|dir| dir.join("det/inference.onnx").exists());
        Ok(found.unwrap_or(user))
    }

    pub fn load(models: &Path) -> Result<Self, Error> {
        let det_path = models.join("det/inference.onnx");
        let rec_path = models.join("rec-en/inference.onnx");
        let dict_path = models.join("rec-en/inference.yml");
        for path in [&det_path, &rec_path, &dict_path] {
            if !path.exists() {
                return Err(Error::MissingModel(path.clone()));
            }
        }
        let dict = parse_dictionary(&std::fs::read_to_string(&dict_path)?)
            .ok_or_else(|| Error::BadDictionary(dict_path.clone()))?;
        let env = ort::init().with_name("kairo-ocr").build()?;
        Ok(Self {
            det: session(&env, &det_path)?,
            rec: session(&env, &rec_path)?,
            dict,
            _env: env,
        })
    }

    /// Finds and reads every text line in `image`.
    pub fn read(&mut self, image: &RgbImage) -> Result<Vec<Line>, Error> {
        let prepared = prep::for_detection(image);
        let boxes = detect::detect(&mut self.det, &prepared.image)?;
        // Read from the enlarged image: more pixels per character helps the
        // recogniser as much as the detector. Report boxes at input scale.
        let mut lines = recognize::recognize(&mut self.rec, &self.dict, &prepared.image, &boxes)?;
        for line in &mut lines {
            line.rect = line.rect.scaled(1.0 / prepared.scale);
        }
        lines.retain(|l| !l.text.trim().is_empty());
        Ok(lines)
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

/// The `character_dict` list from PaddlePaddle's `inference.yml`: one YAML
/// scalar per line, single-quoted where needed (`''''` is an apostrophe).
fn parse_dictionary(yaml: &str) -> Option<Vec<String>> {
    let mut lines = yaml.lines().skip_while(|l| l.trim() != "character_dict:");
    lines.next()?;
    let dict: Vec<String> = lines
        .map_while(|l| l.strip_prefix("  - "))
        .map(
            |item| match item.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                Some(quoted) => quoted.replace("''", "'"),
                None => match item.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    Some(quoted) => quoted.replace("\\\"", "\"").replace("\\\\", "\\"),
                    None => item.to_owned(),
                },
            },
        )
        .collect();
    (!dict.is_empty()).then_some(dict)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paddle_dictionary() {
        let yaml = "PostProcess:\n  name: CTCLabelDecode\n  character_dict:\n  - '0'\n  - A\n  - ''''\n  - '\"'\n  - ☺\nNext: 1\n";
        assert_eq!(parse_dictionary(yaml).unwrap(), ["0", "A", "'", "\"", "☺"]);
        assert!(parse_dictionary("x: 1").is_none());
    }
}
