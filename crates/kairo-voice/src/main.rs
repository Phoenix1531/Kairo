//! kairo-voice: records from the microphone until told to stop (or you
//! pause), then prints what was said. Run by Voice Typing, once per
//! dictation.
//!
//! Usage: `kairo-voice --model DIR [--language CODE] [--no-denoise] [--silence-ms N] [--file F.wav]`
//!
//! With `--language`, DIR holds TinyASR; without, Moonshine.
//!
//! Writes one line per event to stdout:
//! - `level 0.42`: loudness for the meter, about 20 times a second;
//! - `transcribing`: recording has stopped;
//! - `text …`: the result, on one line (nothing after `text` if nothing
//!   was said);
//! - `cancelled`, or `error …`.
//!
//! Reads `stop` or `cancel` on stdin. Closing stdin cancels, so recording
//! never outlives the window that started it.

use std::io::{BufRead, Read};
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc;

use kairo_voice::audio::{self, Cleaner, RATE_IN};
use kairo_voice::{Error, moonshine, tinyasr};
use kairo_voice::vad::Endpoint;

type Transcribe = Box<dyn FnOnce(&[f32]) -> Result<String, Error> + Send>;

enum Event {
    Audio(Vec<f32>),
    /// The recording (or file) ended.
    End,
    Stop,
    Cancel,
}

/// Five minutes is longer than any dictation; past it, stop.
const MAX_SECONDS: usize = 300;
/// Speech is kept from a little before it starts to a little after it
/// ends, in 10 ms frames.
const LEAD_FRAMES: usize = 30;
const TAIL_FRAMES: usize = 40;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut model, mut language, mut denoise, mut silence_ms, mut file) = (None, None, true, 2_000u32, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model = args.next().map(PathBuf::from),
            "--language" => language = args.next(),
            "--no-denoise" => denoise = false,
            "--silence-ms" => silence_ms = args.next().and_then(|v| v.parse().ok()).unwrap_or(silence_ms),
            "--file" => file = args.next().map(PathBuf::from),
            _ => return fail(&format!("unknown argument {arg}")),
        }
    }
    let Some(model) = model else { return fail("--model DIR is required") };

    // The model loads while you speak, so nothing said early is lost.
    let loader = std::thread::spawn(move || -> Result<Transcribe, Error> {
        Ok(match language {
            Some(language) => {
                let model = tinyasr::Model::load(&model, &language)?;
                Box::new(move |audio| Ok(model.transcribe(audio)))
            }
            None => {
                let mut model = moonshine::Model::load(&model)?;
                Box::new(move |audio| model.transcribe(audio))
            }
        })
    });
    let (tx, rx) = mpsc::channel();
    let mut recorder: Option<Child> = None;
    match file {
        Some(path) => {
            let samples = match std::fs::read(&path).ok().and_then(|b| audio::read_wav(&b)) {
                Some(s) => s,
                None => return fail(&format!("{}: not a 16-bit 16 or 48 kHz WAV", path.display())),
            };
            let tx = tx.clone();
            std::thread::spawn(move || {
                // At the pace a microphone would deliver it.
                for chunk in samples.chunks(RATE_IN as usize / 10) {
                    let _ = tx.send(Event::Audio(chunk.to_vec()));
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = tx.send(Event::End);
            });
        }
        None => match record(tx.clone()) {
            Ok(child) => recorder = Some(child),
            Err(e) => return fail(&format!("can't record from the microphone: {e}")),
        },
    }
    let commands = tx;
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            match line.as_deref().map(str::trim) {
                Ok("stop") => {
                    let _ = commands.send(Event::Stop);
                }
                Ok("cancel") | Err(_) => break,
                Ok(_) => {}
            }
        }
        let _ = commands.send(Event::Cancel);
    });

    let mut cleaner = Cleaner::new(denoise);
    let mut endpoint = Endpoint::new(silence_ms);
    let (mut frames, mut peak) = (0usize, 0f32);
    let max_frames = MAX_SECONDS * 100;
    'listen: while let Ok(event) = rx.recv() {
        match event {
            Event::Audio(samples) => {
                for frame in cleaner.push(&samples) {
                    frames += 1;
                    peak = peak.max(frame.level);
                    if frames % 5 == 0 {
                        println!("level {peak:.2}");
                        peak = 0.0;
                    }
                    if endpoint.update(frame.speech) || frames >= max_frames {
                        break 'listen;
                    }
                }
            }
            Event::End | Event::Stop => break,
            Event::Cancel => {
                stop(recorder);
                println!("cancelled");
                return ExitCode::SUCCESS;
            }
        }
    }
    stop(recorder);
    println!("transcribing");

    let (Some(first), Some(last)) = (endpoint.first, endpoint.last) else {
        println!("text ");
        return ExitCode::SUCCESS;
    };
    // Frames are 10 ms: 160 samples at 16 kHz.
    let start = first.saturating_sub(LEAD_FRAMES) * 160;
    let end = ((last + 1 + TAIL_FRAMES) * 160).min(cleaner.out.len());
    let transcribe = match loader.join() {
        Ok(Ok(transcribe)) => transcribe,
        Ok(Err(e)) => return fail(&e.to_string()),
        Err(_) => return fail("the voice model failed to load"),
    };
    match transcribe(&cleaner.out[start.min(end)..end]) {
        Ok(text) => {
            println!("text {}", text.replace(['\n', '\r'], " "));
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

/// Starts PipeWire's recorder on the default microphone: 48 kHz mono
/// 32-bit float, raw on stdout. It's on every Ubuntu with PipeWire, so
/// there's no audio library to build against.
fn record(tx: mpsc::Sender<Event>) -> std::io::Result<Child> {
    let mut child = Command::new("pw-record")
        .args(["--rate", "48000", "--channels", "1", "--format", "f32", "--latency", "20ms"])
        .args(["--media-category", "Capture", "--media-role", "Communication", "-P", "{ media.name = \"Kairo Voice Typing\" }", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut out = child.stdout.take().ok_or_else(|| std::io::Error::other("no output"))?;
    std::thread::spawn(move || {
        // 20 ms of samples per read.
        let mut buf = vec![0u8; 960 * 4];
        let mut carry = Vec::new();
        loop {
            match out.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    carry.extend_from_slice(&buf[..n]);
                    let whole = carry.len() / 4 * 4;
                    let samples = carry[..whole].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                    carry.drain(..whole);
                    if tx.send(Event::Audio(samples)).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = tx.send(Event::End);
    });
    Ok(child)
}

fn stop(recorder: Option<Child>) {
    if let Some(mut child) = recorder {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn fail(message: &str) -> ExitCode {
    println!("error {message}");
    ExitCode::FAILURE
}
