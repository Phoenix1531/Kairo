//! Color Picker: capture → freeze-frame overlay → copy → editor.

mod editor;
mod overlay;

pub(crate) use overlay::rounded_rect;

use adw::prelude::*;
use gtk::{gdk, glib};
use kairo_color::Rgb;
use kairo_config::{ColorHistory, Config};
use kairo_platform::capture::CaptureError;

use crate::screen;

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
        match screen::grab().await {
            Ok(texture) => overlay::present(&app, texture, move |app, picked| {
                if let Some(color) = picked {
                    on_picked(app, color);
                }
            }),
            Err(CaptureError::Cancelled) => {}
            Err(e) => screen::show_error(&e.to_string()),
        }
    });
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
