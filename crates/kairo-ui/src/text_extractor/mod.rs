//! Text Extractor: capture → drag a region on the frozen screen → read it in
//! the `kairo-ocr` worker → copy.

mod overlay;
mod result;

use std::path::{Path, PathBuf};

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_platform::capture::CaptureError;

use crate::screen;

/// Captures the screen and opens the selection overlay.
pub fn start(app: &adw::Application) {
    // One selection at a time: a second trigger while it is open does nothing.
    if app
        .windows()
        .iter()
        .any(|w| w.widget_name() == overlay::WINDOW_NAME && w.is_visible())
    {
        return;
    }
    let hold = app.hold();
    let app = app.clone();
    glib::spawn_future_local(async move {
        let _hold = hold;
        match screen::grab().await {
            Ok(texture) => overlay::present(&app, texture),
            Err(CaptureError::Cancelled) => {}
            Err(e) => screen::show_error(&e.to_string()),
        }
    });
}

/// Runs the OCR worker on `image` and returns the text it found.
pub async fn read(image: &Path) -> Result<String, String> {
    let worker = worker_binary("kairo-ocr");
    let process = gio::Subprocess::newv(
        &[worker.as_os_str(), image.as_os_str()],
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|e| format!("couldn't start {}: {e}", worker.display()))?;
    let (stdout, stderr) = process
        .communicate_utf8_future(None)
        .await
        .map_err(|e| e.to_string())?;
    if process.is_successful() {
        Ok(stdout.map(|s| s.trim_end().to_owned()).unwrap_or_default())
    } else {
        let message = stderr.map(|s| s.trim().to_owned()).unwrap_or_default();
        let message = message.strip_prefix("kairo-ocr: ").unwrap_or(&message);
        Err(if message.is_empty() {
            "the OCR worker failed".to_owned()
        } else {
            message.to_owned()
        })
    }
}

/// Workers (`kairo-ocr`, `kairo-voice`) are installed next to `kairo-ui`;
/// fall back to `$PATH`.
pub(crate) fn worker_binary(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from(name))
}
