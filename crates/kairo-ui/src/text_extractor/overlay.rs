//! Selection overlay: one fullscreen window per monitor showing the frozen
//! screen, dimmed except for the region being dragged out.
//!
//! The region is converted to capture pixels before cropping, so it is exact
//! on HiDPI and fractionally scaled monitors (as in the Color Picker).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use kairo_config::Config;

use crate::screen::{self, Pixels};

pub const WINDOW_NAME: &str = "kairo-text-extractor";

/// Smaller drags are treated as stray clicks.
const MIN_DRAG: f64 = 4.0;

struct View {
    window: gtk::Window,
    /// This monitor's top-left corner, in capture pixels.
    origin: (f64, f64),
    area: gtk::DrawingArea,
    status: gtk::Label,
}

/// A selection in one view's logical coordinates.
#[derive(Clone, Copy)]
struct Drag {
    view: usize,
    start: (f64, f64),
    end: (f64, f64),
}

impl Drag {
    fn rect(&self) -> (f64, f64, f64, f64) {
        let (x0, x1) = (self.start.0.min(self.end.0), self.start.0.max(self.end.0));
        let (y0, y1) = (self.start.1.min(self.end.1), self.start.1.max(self.end.1));
        (x0, y0, x1 - x0, y1 - y0)
    }
}

struct Selector {
    app: adw::Application,
    pixels: Pixels,
    /// Capture pixels per logical pixel.
    scale: (f64, f64),
    views: RefCell<Vec<View>>,
    drag: Cell<Option<Drag>>,
    /// Reading has started; input is ignored until the overlay closes.
    busy: Cell<bool>,
    /// Freeze-frame intro, 0 → 1.
    intro: Cell<f64>,
}

pub fn present(app: &adw::Application, texture: gdk::Texture) {
    let pixels = Pixels::from_texture(&texture);
    let monitors = screen::monitors();
    let (x0, y0, x1, y1) = monitors.iter().map(|m| m.geometry()).fold(
        (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        |(x0, y0, x1, y1), g| {
            (
                x0.min(g.x()),
                y0.min(g.y()),
                x1.max(g.x() + g.width()),
                y1.max(g.y() + g.height()),
            )
        },
    );
    let scale = if monitors.is_empty() {
        (1.0, 1.0)
    } else {
        (
            f64::from(pixels.width) / f64::from(x1 - x0),
            f64::from(pixels.height) / f64::from(y1 - y0),
        )
    };
    let selector = Rc::new(Selector {
        app: app.clone(),
        pixels,
        scale,
        views: RefCell::new(Vec::new()),
        drag: Cell::new(None),
        busy: Cell::new(false),
        intro: Cell::new(0.0),
    });

    let single = monitors.len() <= 1;
    for (index, monitor) in monitors.iter().enumerate() {
        let g = monitor.geometry();
        let origin = (
            f64::from(g.x() - x0) * scale.0,
            f64::from(g.y() - y0) * scale.1,
        );
        let paintable = if single {
            texture.clone()
        } else {
            selector.pixels.crop(
                origin.0.round() as i32,
                origin.1.round() as i32,
                (f64::from(g.width()) * scale.0).round() as i32,
                (f64::from(g.height()) * scale.1).round() as i32,
            )
        };
        let view = build_view(&selector, index, &paintable, origin);
        view.window.fullscreen_on_monitor(monitor);
        selector.views.borrow_mut().push(view);
    }
    if monitors.is_empty() {
        let view = build_view(&selector, 0, &texture, (0.0, 0.0));
        view.window.fullscreen();
        selector.views.borrow_mut().push(view);
    }
    if let Some(first) = selector.views.borrow().first() {
        let weak = Rc::downgrade(&selector);
        screen::play_intro(&first.window, move |progress| {
            if let Some(selector) = weak.upgrade() {
                selector.intro.set(progress);
                for view in selector.views.borrow().iter() {
                    view.area.queue_draw();
                }
            }
        });
    }
    for view in selector.views.borrow().iter() {
        view.window.present();
    }
}

fn build_view(
    selector: &Rc<Selector>,
    index: usize,
    paintable: &gdk::Texture,
    origin: (f64, f64),
) -> View {
    let picture = gtk::Picture::builder()
        .paintable(paintable)
        .content_fit(gtk::ContentFit::Fill)
        .can_shrink(true)
        .build();
    let area = gtk::DrawingArea::new();
    let status = gtk::Label::builder()
        .label("Drag over the text to copy · Esc cancels")
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .margin_top(28)
        .can_target(false)
        .css_classes(["ocr-status"])
        .build();

    let overlay = gtk::Overlay::builder().child(&picture).build();
    overlay.add_overlay(&area);
    overlay.add_overlay(&status);
    overlay.set_cursor_from_name(Some("crosshair"));

    let window = gtk::Window::builder()
        .application(&selector.app)
        .decorated(false)
        .title("Text Extractor")
        .css_classes(["picker-overlay"])
        .child(&overlay)
        .build();
    window.set_widget_name(WINDOW_NAME);

    let s = selector.clone();
    area.set_draw_func(move |_, cr, w, h| s.draw(index, cr, w, h));

    let drag = gtk::GestureDrag::builder()
        .button(gdk::BUTTON_PRIMARY)
        .build();
    let s = selector.clone();
    drag.connect_drag_begin(move |_, x, y| {
        if !s.busy.get() {
            s.set_drag(Some(Drag {
                view: index,
                start: (x, y),
                end: (x, y),
            }));
        }
    });
    let s = selector.clone();
    drag.connect_drag_update(move |_, dx, dy| {
        if let Some(mut d) = s.drag.get().filter(|_| !s.busy.get()) {
            d.end = (d.start.0 + dx, d.start.1 + dy);
            s.set_drag(Some(d));
        }
    });
    let s = selector.clone();
    drag.connect_drag_end(move |_, _, _| s.selected());
    overlay.add_controller(drag);

    let cancel = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    let s = selector.clone();
    cancel.connect_released(move |_, _, _, _| s.close_soon(Duration::ZERO));
    overlay.add_controller(cancel);

    let keys = gtk::EventControllerKey::new();
    let s = selector.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            s.close_soon(Duration::ZERO);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);

    View {
        window,
        origin,
        area,
        status,
    }
}

impl Selector {
    fn set_drag(&self, drag: Option<Drag>) {
        self.drag.set(drag);
        for view in self.views.borrow().iter() {
            view.area.queue_draw();
        }
    }

    fn set_status(&self, text: &str) {
        for view in self.views.borrow().iter() {
            view.status.set_label(text);
        }
    }

    /// The drag ended: crop the region and read it.
    fn selected(self: &Rc<Self>) {
        let Some(drag) = self.drag.get().filter(|_| !self.busy.get()) else {
            return;
        };
        let (x, y, w, h) = drag.rect();
        if w < MIN_DRAG || h < MIN_DRAG {
            self.set_drag(None);
            return;
        }
        let Some(origin) = self.views.borrow().get(drag.view).map(|v| v.origin) else {
            return;
        };
        let px = (origin.0 + x * self.scale.0).floor() as i32;
        let py = (origin.1 + y * self.scale.1).floor() as i32;
        let pw = (w * self.scale.0).ceil() as i32;
        let ph = (h * self.scale.1).ceil() as i32;
        let crop = self.pixels.crop(px, py, pw, ph);

        self.busy.set(true);
        self.set_status("Reading text…");
        let path = glib::user_runtime_dir().join(format!(
            "kairo-ocr-{}-{}.png",
            std::process::id(),
            glib::monotonic_time()
        ));
        if let Err(e) = crop.save_to_png(&path) {
            self.fail(&format!("couldn't save the selection: {e}"));
            return;
        }
        let selector = self.clone();
        glib::spawn_future_local(async move {
            let result = super::read(&path).await;
            let _ = std::fs::remove_file(&path);
            if selector.views.borrow().is_empty() {
                // Cancelled with Esc while reading.
                return;
            }
            match result {
                Ok(text) => selector.done(&text),
                Err(e) => selector.fail(&e),
            }
        });
    }

    fn done(&self, text: &str) {
        let config = Config::load().unwrap_or_default().text_extractor;
        if text.trim().is_empty() {
            self.set_status("No text found");
            self.close_soon(Duration::from_millis(1200));
            return;
        }
        // Copy while the overlay still has focus; Wayland ignores clipboard
        // writes from unfocused surfaces.
        if config.copy_to_clipboard
            && let Some(display) = gdk::Display::default()
        {
            display.clipboard().set_text(text);
            if config.play_sound {
                display.beep();
            }
        }
        let lines = text.lines().count();
        if config.show_result_window {
            super::result::present(&self.app, text);
            self.close_soon(Duration::ZERO);
        } else if config.copy_to_clipboard {
            self.set_status(&if lines == 1 {
                "Copied 1 line".to_owned()
            } else {
                format!("Copied {lines} lines")
            });
            self.close_soon(Duration::from_millis(700));
        } else {
            // Neither copying nor showing would lose the text; show it.
            super::result::present(&self.app, text);
            self.close_soon(Duration::ZERO);
        }
    }

    fn fail(&self, message: &str) {
        eprintln!("kairo: text extraction failed: {message}");
        self.set_status(&format!("Couldn't read text: {message}"));
        self.close_soon(Duration::from_millis(3000));
    }

    /// Closes every view after `delay`. Destroying the window that is
    /// handling an event leaves GTK's pointer state stuck, so never close
    /// synchronously.
    fn close_soon(&self, delay: Duration) {
        // Take the views rather than clone them: the windows' handlers hold
        // the selector, so keeping them here would keep the windows alive
        // (and registered with the app) after destroy().
        let views = self.views.take();
        self.busy.set(true);
        glib::timeout_add_local_once(delay, move || {
            for view in views {
                view.window.destroy();
            }
        });
    }

    fn draw(&self, index: usize, cr: &cairo::Context, w: i32, h: i32) {
        let intro = self.intro.get();
        cr.set_source_rgba(0.04, 0.05, 0.07, 0.5 * screen::intro_fade(intro));
        cr.rectangle(0.0, 0.0, f64::from(w), f64::from(h));
        let selection = self
            .drag
            .get()
            .filter(|d| d.view == index)
            .map(|d| d.rect());
        if let Some((x, y, sw, sh)) = selection {
            // Even-odd fill leaves the selection undimmed.
            cr.rectangle(x, y, sw, sh);
            cr.set_fill_rule(cairo::FillRule::EvenOdd);
        }
        let _ = cr.fill();
        if let Some((x, y, sw, sh)) = selection {
            // Iris, from the Eclipse palette.
            cr.set_source_rgb(0.655, 0.545, 0.980);
            cr.set_line_width(2.0);
            cr.rectangle(x - 1.0, y - 1.0, sw + 2.0, sh + 2.0);
            let _ = cr.stroke();
        }
        screen::draw_edge_glow(cr, w, h, intro);
    }
}
