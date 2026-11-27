//! Volume Booster: the speakers louder than 100%. PipeWire can amplify
//! past full scale in software (as pavucontrol does); GNOME's own volume
//! stops at 100% unless its over-amplification is on, so Kairo turns that
//! on when you boost, or GNOME's keys and slider would pull it back.

use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::widgets;

const WINDOW_NAME: &str = "kairo-volume-booster";
const SINK: &str = "@DEFAULT_AUDIO_SINK@";
/// Twice full scale: past this, most speakers only distort more.
const MAX: f64 = 200.0;
const PRESETS: [f64; 4] = [100.0, 125.0, 150.0, 200.0];

struct Booster {
    device: gtk::Label,
    percent: gtk::Label,
    scale: gtk::Scale,
    warning: gtk::Label,
    /// Setting the slider from the system: not a change to apply.
    loading: Cell<bool>,
    /// A volume change waiting to be applied, so dragging doesn't run
    /// wpctl for every pixel.
    pending: RefCell<Option<glib::SourceId>>,
}

pub fn present(app: &adw::Application) {
    if let Some(window) = app.windows().into_iter().find(|w| w.widget_name() == WINDOW_NAME) {
        window.present();
        return;
    }
    let device = widgets::label("", &["clip-subtitle"]);
    device.set_xalign(0.5);
    let percent = widgets::label("", &["stat-value", "booster-percent"]);
    percent.set_xalign(0.5);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, MAX, 1.0);
    scale.set_draw_value(false);
    scale.set_hexpand(true);
    scale.add_mark(100.0, gtk::PositionType::Bottom, Some("100%"));
    scale.add_mark(150.0, gtk::PositionType::Bottom, Some("150%"));
    let presets = gtk::Box::builder().homogeneous(true).halign(gtk::Align::Center).css_classes(["linked"]).build();
    let warning = widgets::wrapping_label(
        "Boosted in software: very loud passages can distort, and high levels can strain small speakers.",
        &["picker-hint"],
    );
    warning.set_xalign(0.5);
    warning.set_justify(gtk::Justification::Center);

    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .margin_top(18)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    body.append(&device);
    body.append(&percent);
    body.append(&scale);
    body.append(&presets);
    body.append(&warning);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Volume Booster")
        .default_width(420)
        .resizable(false)
        .content(&view)
        .build();
    window.set_widget_name(WINDOW_NAME);

    let booster = Rc::new(Booster {
        device,
        percent,
        scale: scale.clone(),
        warning,
        loading: Cell::new(false),
        pending: RefCell::new(None),
    });
    for value in PRESETS {
        let button = gtk::Button::builder().label(format!("{value:.0}%")).build();
        let scale = scale.clone();
        button.connect_clicked(move |_| scale.set_value(value));
        presets.append(&button);
    }
    let b = booster.clone();
    scale.connect_value_changed(move |scale| {
        b.show(scale.value());
        if !b.loading.get() {
            b.apply_soon(scale.value());
        }
    });
    // Changed elsewhere (keys, GNOME's slider) while it was closed or away.
    let b = booster.clone();
    window.connect_is_active_notify(move |window| {
        if window.is_active() {
            b.load();
        }
    });
    booster.load();
    window.present();
}

impl Booster {
    /// Shows the system's volume.
    fn load(&self) {
        let Some(volume) = read() else {
            self.device.set_label("Couldn't read the volume: is PipeWire running?");
            return;
        };
        self.device.set_label(&volume.device);
        self.loading.set(true);
        self.scale.set_value(volume.percent);
        self.loading.set(false);
        self.show(volume.percent);
        if volume.muted {
            self.percent.set_label(&format!("{:.0}% · muted", volume.percent));
        }
    }

    fn show(&self, percent: f64) {
        self.percent.set_label(&format!("{percent:.0}%"));
        self.warning.set_visible(percent > 100.0);
    }

    fn apply_soon(self: &Rc<Self>, percent: f64) {
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(60), move || {
            if let Some(b) = weak.upgrade() {
                b.pending.take();
                set(percent);
            }
        });
        self.pending.replace(Some(id));
    }
}

struct Volume {
    percent: f64,
    muted: bool,
    device: String,
}

/// The default output's volume, from WirePlumber.
fn read() -> Option<Volume> {
    let out = Command::new("wpctl").args(["get-volume", SINK]).output().ok()?;
    let (percent, muted) = parse_volume(&String::from_utf8_lossy(&out.stdout))?;
    let inspect = Command::new("wpctl").args(["inspect", SINK]).output().ok();
    let device = inspect
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.trim().trim_start_matches("* ").strip_prefix("node.description = ").map(|d| d.trim_matches('"').to_owned()))
        })
        .unwrap_or_else(|| "Speakers".to_owned());
    Some(Volume { percent, muted, device })
}

/// `Volume: 0.45 [MUTED]` as (45.0, true).
fn parse_volume(line: &str) -> Option<(f64, bool)> {
    let value: f64 = line.trim().strip_prefix("Volume:")?.split_whitespace().next()?.parse().ok()?;
    Some(((value * 100.0).round(), line.contains("[MUTED]")))
}

/// Sets the default output to `percent` and unmutes it; above 100%, lets
/// GNOME's own volume go there too.
fn set(percent: f64) {
    if percent > 100.0 {
        allow_over_amplification();
    }
    let level = format!("{:.2}", percent / 100.0);
    for args in [vec!["set-volume", SINK, &level], vec!["set-mute", SINK, "0"]] {
        if let Err(e) = Command::new("wpctl").args(&args).status() {
            eprintln!("kairo: volume: {e}");
        }
    }
}

fn allow_over_amplification() {
    const SCHEMA: &str = "org.gnome.desktop.sound";
    const KEY: &str = "allow-volume-above-100-percent";
    let installed = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(SCHEMA, true)).is_some_and(|s| s.has_key(KEY));
    if installed {
        let settings = gio::Settings::new(SCHEMA);
        if !settings.boolean(KEY) {
            let _ = settings.set_boolean(KEY, true);
            gio::Settings::sync();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wpctl_volume() {
        assert_eq!(parse_volume("Volume: 0.30\n"), Some((30.0, false)));
        assert_eq!(parse_volume("Volume: 1.50 [MUTED]"), Some((150.0, true)));
        assert_eq!(parse_volume("nothing"), None);
    }
}
