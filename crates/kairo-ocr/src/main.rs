//! kairo-ocr — the OCR worker.
//!
//! `kairo-ocr [--models DIR] [--lines] IMAGE.png` prints the text found in
//! the image. The UI runs it per extraction, so the models' memory goes away
//! as soon as the text is back (docs/PLAN.md §2).

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use kairo_ocr::{Engine, layout};

fn main() -> ExitCode {
    let mut models = None;
    let mut image = None;
    let mut show_lines = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--models" => models = args.next().map(PathBuf::from),
            // Debug aid: one line per box with position and confidence.
            "--lines" => show_lines = true,
            _ if image.is_none() => image = Some(PathBuf::from(arg)),
            _ => return usage(),
        }
    }
    let Some(image) = image else { return usage() };

    match run(models, &image, show_lines) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kairo-ocr: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(models: Option<PathBuf>, image: &PathBuf, show_lines: bool) -> Result<(), String> {
    let start = Instant::now();
    let models = match models {
        Some(dir) => dir,
        None => Engine::default_models_dir().map_err(|e| e.to_string())?,
    };
    let picture = image::open(image)
        .map_err(|e| format!("{}: {e}", image.display()))?
        .to_rgb8();
    let mut engine = Engine::load(&models).map_err(|e| e.to_string())?;
    let loaded = start.elapsed();
    let lines = engine.read(&picture).map_err(|e| e.to_string())?;
    let read = start.elapsed() - loaded;

    if show_lines {
        for l in &lines {
            println!(
                "{:6.0} {:6.0} {:5.0}x{:<4.0} {:.2}  {}",
                l.rect.x, l.rect.y, l.rect.w, l.rect.h, l.confidence, l.text
            );
        }
    } else {
        println!("{}", layout::to_text(&lines));
    }
    if std::env::var_os("KAIRO_OCR_TIMING").is_some() {
        eprintln!(
            "kairo-ocr: {}x{} px, {} lines, load {:.0} ms, read {:.0} ms",
            picture.width(),
            picture.height(),
            lines.len(),
            loaded.as_secs_f64() * 1000.0,
            read.as_secs_f64() * 1000.0
        );
    }
    Ok(())
}

fn usage() -> ExitCode {
    eprintln!("usage: kairo-ocr [--models DIR] [--lines] IMAGE.png");
    ExitCode::from(2)
}
