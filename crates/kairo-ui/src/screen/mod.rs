//! The frozen screen shared by the freeze-frame utilities (Color Picker,
//! Text Extractor): capture it once, then read exact pixels from the copy.

mod pixels;

use std::path::PathBuf;

use adw::prelude::*;
use gtk::{cairo, gdk};
use kairo_platform::capture::{self, CaptureError};

pub use pixels::Pixels;

use crate::daemon;

/// Captures every monitor as one texture, in physical pixels.
pub async fn grab() -> Result<gdk::Texture, CaptureError> {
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
    // Development aid: work on a fixed image instead of the screen.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("KAIRO_CAPTURE_FILE") {
        return Ok((PathBuf::from(path), false));
    }
    let shell = daemon::run_async(async {
        let conn = zbus::Connection::session().await?;
        capture::capture_via_shell(&conn).await
    })
    .await;
    match shell {
        Some(Ok(path)) => return Ok((path, true)),
        // No extension, or one from before this method: use the portal.
        Some(Err(zbus::Error::MethodError(name, _, _)))
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.UnknownMethod"
            ) => {}
        Some(Err(e)) => {
            eprintln!("kairo: capture through GNOME Shell failed, using the portal: {e}")
        }
        None => {}
    }
    daemon::run_async(capture::capture_screen())
        .await
        .unwrap_or_else(|| Err(CaptureError::NotLocal("capture task failed".to_owned())))
        .map(|path| (path, true))
}

pub fn monitors() -> Vec<gdk::Monitor> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let list = display.monitors();
    (0..list.n_items())
        .filter_map(|i| list.item(i).and_downcast::<gdk::Monitor>())
        .collect()
}

pub fn show_error(message: &str) {
    let dialog = adw::AlertDialog::new(Some("Couldn't capture the screen"), Some(message));
    dialog.add_response("close", "Close");
    dialog.present(None::<&gtk::Widget>);
}

/// The freeze-frame intro, in milliseconds: the glow (and the Text
/// Extractor's dimming) rises quickly, then the glow fades out slowly.
const RISE_MS: u32 = 230;
const FADE_MS: u32 = 1500;
const INTRO_MS: u32 = RISE_MS + FADE_MS;
/// Share of the intro spent rising.
const INTRO_RISE: f64 = RISE_MS as f64 / INTRO_MS as f64;
/// How far the edge glow reaches in from each edge, in logical pixels.
const GLOW_DEPTH: f64 = 16.0;
/// The glow's opacity at its peak.
const GLOW_PEAK: f64 = 0.3;

/// Plays the freeze-frame intro once `window` is shown, calling `on_progress`
/// with 0 → 1 each frame. With animations turned off in GNOME it jumps
/// straight to 1.
pub fn play_intro(window: &gtk::Window, on_progress: impl Fn(f64) + 'static) {
    let target = adw::CallbackAnimationTarget::new(on_progress);
    let animation = adw::TimedAnimation::builder()
        .widget(window)
        .value_from(0.0)
        .value_to(1.0)
        .duration(INTRO_MS)
        .easing(adw::Easing::Linear)
        .target(&target)
        .build();
    // Animations on an unmapped widget are skipped, so wait for the map.
    window.connect_map(move |_| animation.play());
}

/// How far the intro's fade-in has come, 0 → 1, eased.
pub fn intro_fade(progress: f64) -> f64 {
    ease_out((progress / INTRO_RISE).min(1.0))
}

/// A soft Iris glow along the edges: it rises with the intro, then fades
/// away, leaving only the frozen screen.
pub fn draw_edge_glow(cr: &cairo::Context, width: i32, height: i32, progress: f64) {
    let fade = ease_out(((progress - INTRO_RISE) / (1.0 - INTRO_RISE)).clamp(0.0, 1.0));
    let alpha = intro_fade(progress) * GLOW_PEAK * (1.0 - fade);
    if alpha <= 0.0 {
        return;
    }
    let (w, h, d) = (f64::from(width), f64::from(height), GLOW_DEPTH);
    // (gradient start, gradient end, rectangle) per edge.
    let edges = [
        ((0.0, 0.0), (0.0, d), (0.0, 0.0, w, d)),
        ((0.0, h), (0.0, h - d), (0.0, h - d, w, d)),
        ((0.0, 0.0), (d, 0.0), (0.0, 0.0, d, h)),
        ((w, 0.0), (w - d, 0.0), (w - d, 0.0, d, h)),
    ];
    for ((x0, y0), (x1, y1), (rx, ry, rw, rh)) in edges {
        let gradient = cairo::LinearGradient::new(x0, y0, x1, y1);
        // Iris, from the Eclipse palette.
        gradient.add_color_stop_rgba(0.0, 0.655, 0.545, 0.980, alpha);
        gradient.add_color_stop_rgba(1.0, 0.655, 0.545, 0.980, 0.0);
        if cr.set_source(&gradient).is_ok() {
            cr.rectangle(rx, ry, rw, rh);
            let _ = cr.fill();
        }
    }
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}
