//! Color Picker: capture → freeze-frame overlay → copy → editor.

mod editor;
mod overlay;
mod pixels;

use std::path::PathBuf;

use adw::prelude::*;
use gtk::{gdk, glib};
use kairo_color::Rgb;
use kairo_config::{ColorHistory, Config};
use kairo_platform::capture::{self, CaptureError};

use crate::daemon;

/// Captures the screen and opens the picker overlay.
pub fn start(app: &adw::Application) {
    // One picker at a time: a second trigger while it is open does nothing.
    if app
        .windows()
        .iter()
        .any(|w| w.widget_name() == overlay::WINDOW_NAME)
    {
        return;
    }
    // Keep the process alive while no window exists yet.
    let hold = app.hold();
    let app = app.clone();
    glib::spawn_future_local(async move {
        let _hold = hold;
        match grab_screen().await {
            Ok(texture) => overlay::present(&app, texture, move |app, picked| {
                if let Some(color) = picked {
                    on_picked(app, color);
                }
            }),
            Err(CaptureError::Cancelled) => {}
            Err(e) => show_error(&e.to_string()),
        }
    });
}

async fn grab_screen() -> Result<gdk::Texture, CaptureError> {
    let (path, owned) = capture_path().await?;
    let texture = gdk::Texture::from_filename(&path);
    if owned {
        // The portal wrote this file for us; don't leave it in ~/Pictures.
        let _ = std::fs::remove_file(&path);
    }
    texture.map_err(|e| CaptureError::NotLocal(format!("{}: {e}", path.display())))
}

/// Returns the screenshot path and whether we own (and should delete) it.
async fn capture_path() -> Result<(PathBuf, bool), CaptureError> {
    // Development aid: pick from a fixed image instead of the screen.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("KAIRO_CAPTURE_FILE") {
        return Ok((PathBuf::from(path), false));
    }
    daemon::run_async(capture::capture_screen())
        .await
        .unwrap_or_else(|| Err(CaptureError::NotLocal("capture task failed".to_owned())))
        .map(|path| (path, true))
}

fn on_picked(app: &adw::Application, color: Rgb) {
    let config = Config::load().unwrap_or_default().color_picker;
    if let Some(display) = gdk::Display::default() {
        display
            .clipboard()
            .set_text(&config.copy_format.format(color));
    }

    let mut history = ColorHistory::load();
    history.push(&color.hex());
    let _ = history.save();

    if config.open_editor {
        editor::present(app, color);
    }
}

fn show_error(message: &str) {
    let dialog = adw::AlertDialog::new(Some("Couldn't capture the screen"), Some(message));
    dialog.add_response("close", "Close");
    dialog.present(None::<&gtk::Widget>);
}
