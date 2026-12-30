//! Voice Typing: press the shortcut in any text box, speak, and the words
//! are typed there. This popup shows the microphone level; the
//! `kairo-voice` worker records, cleans and transcribes, all offline.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::Config;
use kairo_core::UtilityId;
use kairo_voice::models::Size;

/// The extension places the window by this title.
const TITLE: &str = "Voice Typing";
const WINDOW_NAME: &str = "kairo-voice-typing";
/// Bars in the level meter, newest on the right.
const BARS: usize = 28;

thread_local! {
    static CURRENT: RefCell<Option<Rc<Popup>>> = const { RefCell::new(None) };
}

struct Popup {
    window: adw::ApplicationWindow,
    status: gtk::Label,
    meter: gtk::DrawingArea,
    spinner: gtk::Spinner,
    action: gtk::Button,
    levels: RefCell<VecDeque<f64>>,
    stdin: RefCell<Option<gio::OutputStream>>,
    /// Text delivered, cancelled or failed: nothing more to do on close.
    finished: Cell<bool>,
    paste: bool,
}

/// Opens the popup and starts listening; pressing the shortcut again
/// while it listens finishes, like Done.
pub fn present(app: &adw::Application) {
    if let Some(popup) = CURRENT.with_borrow(Clone::clone) {
        popup.stop();
        return;
    }
    let config = Config::load().unwrap_or_default().voice_typing;
    let size = Size::parse(&config.model).unwrap_or(Size::Base);

    let mic = gtk::Image::builder().icon_name("kairo-voice-typing").pixel_size(22).valign(gtk::Align::Center).css_classes(["voice-mic"]).build();
    let status = gtk::Label::builder().label("Listening…").xalign(0.0).css_classes(["voice-status"]).build();
    let meter = gtk::DrawingArea::builder().content_height(22).hexpand(true).build();
    let spinner = gtk::Spinner::builder().visible(false).halign(gtk::Align::Start).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).valign(gtk::Align::Center).build();
    text.append(&status);
    text.append(&meter);
    text.append(&spinner);
    let action = gtk::Button::builder().label("Done").valign(gtk::Align::Center).tooltip_text("Type it now (Enter)").css_classes(["voice-done"]).build();
    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Cancel (Esc)")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .build();
    let content = gtk::Box::builder().spacing(14).margin_start(18).margin_end(12).margin_top(12).margin_bottom(12).build();
    content.append(&mic);
    content.append(&text);
    content.append(&action);
    content.append(&close);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(TITLE)
        .default_width(420)
        .resizable(false)
        .content(&content)
        .css_classes(["voice-popup"])
        .build();
    window.set_widget_name(WINDOW_NAME);

    let popup = Rc::new(Popup {
        window: window.clone(),
        status,
        meter: meter.clone(),
        spinner,
        action: action.clone(),
        levels: RefCell::new(VecDeque::from(vec![0.0; BARS])),
        stdin: RefCell::new(None),
        finished: Cell::new(false),
        paste: config.paste,
    });
    CURRENT.set(Some(popup.clone()));

    let p = popup.clone();
    meter.set_draw_func(move |_, cr, w, h| p.draw_meter(cr, w, h));
    let p = popup.clone();
    action.connect_clicked(move |_| p.stop());
    let w = window.clone();
    close.connect_clicked(move |_| w.close());
    let keys = gtk::EventControllerKey::new();
    let (p, w) = (popup.clone(), window.clone());
    keys.connect_key_pressed(move |_, key, _, _| match key {
        gtk::gdk::Key::Escape => {
            w.close();
            glib::Propagation::Stop
        }
        gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter => {
            p.stop();
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    window.add_controller(keys);
    // Clicking elsewhere changes where the text would go: cancel.
    crate::widgets::close_on_focus_loss(&window);
    let p = popup.clone();
    window.connect_close_request(move |_| {
        if !p.finished.replace(true) {
            // Closing the worker's stdin cancels it.
            p.stdin.take();
        }
        CURRENT.set(None);
        glib::Propagation::Proceed
    });

    if size.installed(&config.language) {
        if let Some(dir) = size.dir() {
            popup.start(size, dir, &config);
        }
    } else {
        popup.no_model(size.download_size(&config.language));
    }
    window.present();
}

impl Popup {
    fn start(self: &Rc<Self>, size: Size, model: std::path::PathBuf, config: &kairo_config::VoiceTypingConfig) {
        let mut argv: Vec<OsString> =
            vec![crate::text_extractor::worker_binary("kairo-voice").into(), "--model".into(), model.into()];
        if size == Size::TinyAsr {
            argv.extend(["--language".into(), config.language.clone().into()]);
        }
        if !config.noise_suppression {
            argv.push("--no-denoise".into());
        }
        argv.extend(["--silence-ms".into(), if config.auto_stop { "2000" } else { "0" }.into()]);
        // Development aid: a recording instead of the microphone, for tests.
        #[cfg(debug_assertions)]
        if let Some(file) = std::env::var_os("KAIRO_VOICE_FILE") {
            argv.extend(["--file".into(), file]);
        }
        let argv: Vec<&std::ffi::OsStr> = argv.iter().map(OsString::as_os_str).collect();
        let process = match gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE) {
            Ok(p) => p,
            Err(e) => return self.fail(&format!("Couldn't start voice typing: {e}")),
        };
        self.stdin.replace(process.stdin_pipe());
        let Some(stdout) = process.stdout_pipe() else { return };
        let lines = gio::DataInputStream::new(&stdout);
        let popup = self.clone();
        glib::spawn_future_local(async move {
            while let Ok(Some(line)) = lines.read_line_utf8_future(glib::Priority::DEFAULT).await {
                popup.handle(&line);
            }
            if !popup.finished.get() {
                popup.fail("Voice typing stopped unexpectedly");
            }
        });
    }

    fn handle(self: &Rc<Self>, line: &str) {
        let (event, rest) = line.split_once(' ').unwrap_or((line, ""));
        match event {
            "level" => {
                let mut levels = self.levels.borrow_mut();
                levels.push_back(rest.parse().unwrap_or(0.0));
                while levels.len() > BARS {
                    levels.pop_front();
                }
                drop(levels);
                self.meter.queue_draw();
            }
            "transcribing" => {
                self.status.set_label("Writing it down…");
                self.meter.set_visible(false);
                self.spinner.set_visible(true);
                self.spinner.start();
                self.action.set_sensitive(false);
            }
            "text" if rest.trim().is_empty() => {
                self.finished.set(true);
                self.status.set_label("Didn't catch that. Try again");
                self.spinner.set_visible(false);
                let window = self.window.clone();
                glib::timeout_add_local_once(Duration::from_millis(1500), move || window.close());
            }
            "text" => {
                self.finished.set(true);
                // Copy while our window still has focus; Wayland ignores
                // clipboard writes from unfocused surfaces.
                self.window.clipboard().set_text(rest.trim());
                crate::paste::close_then_paste(&self.window, self.paste);
            }
            "cancelled" => {
                self.finished.set(true);
                self.window.close();
            }
            "error" => self.fail(rest),
            _ => {}
        }
    }

    /// Finishes listening and writes down what was said.
    fn stop(&self) {
        let Some(stdin) = self.stdin.borrow().clone() else { return };
        glib::spawn_future_local(async move {
            let _ = stdin.write_all_future(b"stop\n".to_vec(), glib::Priority::DEFAULT).await;
        });
    }

    fn fail(&self, message: &str) {
        self.finished.set(true);
        self.stdin.take();
        self.status.set_label(message);
        self.status.set_wrap(true);
        self.meter.set_visible(false);
        self.spinner.set_visible(false);
        self.action.set_label("Close");
        self.action.set_sensitive(true);
        let window = self.window.clone();
        self.action.connect_clicked(move |_| window.close());
    }

    /// Without a model there's nothing to listen with: point to the hub.
    fn no_model(&self, bytes: u64) {
        self.finished.set(true);
        self.status.set_label(&format!("Download a voice model first ({} MB)", (bytes + 500_000) / 1_000_000));
        self.meter.set_visible(false);
        self.action.set_label("Get a model");
        let window = self.window.clone();
        self.action.connect_clicked(move |_| {
            if let Some(app) = window.application().and_downcast::<adw::Application>() {
                crate::shell::present_utility(&app, UtilityId::VoiceTyping);
            }
            window.close();
        });
    }

    fn draw_meter(&self, cr: &gtk::cairo::Context, w: i32, h: i32) {
        let levels = self.levels.borrow();
        let (w, h) = (f64::from(w), f64::from(h));
        let slot = w / BARS as f64;
        let bar = (slot * 0.55).max(2.0);
        cr.set_source_rgb(0.655, 0.545, 0.980);
        for (i, level) in levels.iter().enumerate() {
            let height = (level.clamp(0.0, 1.0) * h).max(bar);
            let x = i as f64 * slot + (slot - bar) / 2.0;
            let y = (h - height) / 2.0;
            let r = bar / 2.0;
            cr.new_sub_path();
            cr.arc(x + r, y + r, r, std::f64::consts::PI, 0.0);
            cr.arc(x + r, y + height - r, r, 0.0, std::f64::consts::PI);
            cr.close_path();
        }
        let _ = cr.fill();
    }
}
