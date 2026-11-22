//! Freeze-frame overlay: one fullscreen window per monitor showing the
//! captured image, with a magnifier that follows the pointer or arrow keys.
//!
//! Positions are tracked in capture pixels, not logical pixels, so picking is
//! exact on HiDPI and fractionally scaled monitors.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use kairo_color::{Format, Rgb};
use kairo_config::Config;

use crate::screen::{self, Pixels};

pub const WINDOW_NAME: &str = "kairo-color-picker";

/// Pixels across the loupe, from zoomed out to zoomed in.
const ZOOM_LEVELS: [i32; 5] = [21, 15, 11, 9, 7];
const DEFAULT_ZOOM: usize = 2;
const LOUPE_SIZE: i32 = 168;
/// Gap between the picked pixel and the loupe.
const LOUPE_OFFSET: f64 = 28.0;

type OnPick = Box<dyn FnOnce(&adw::Application, Option<Rgb>)>;

struct View {
    window: gtk::Window,
    /// This monitor's top-left corner, in capture pixels.
    origin: (f64, f64),
    /// Logical size of the monitor.
    size: (f64, f64),
    fixed: gtk::Fixed,
    glow: gtk::DrawingArea,
    loupe: gtk::Box,
    grid: gtk::DrawingArea,
    swatch: gtk::DrawingArea,
    hex: gtk::Label,
    detail: gtk::Label,
    coords: gtk::Label,
}

struct Picker {
    app: adw::Application,
    pixels: Pixels,
    /// Capture pixels per logical pixel.
    scale: (f64, f64),
    views: RefCell<Vec<View>>,
    /// The pixel under the crosshair, in capture pixels.
    pos: Cell<(i32, i32)>,
    zoom: Cell<usize>,
    detail_format: Format,
    on_pick: RefCell<Option<OnPick>>,
    /// Freeze-frame intro, 0 → 1.
    intro: Cell<f64>,
}

pub fn present(
    app: &adw::Application,
    texture: gdk::Texture,
    on_pick: impl FnOnce(&adw::Application, Option<Rgb>) + 'static,
) {
    let pixels = Pixels::from_texture(&texture);
    let monitors = screen::monitors();

    // The capture spans every monitor's logical layout.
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

    let detail_format = match Config::load().unwrap_or_default().color_picker.copy_format {
        Format::Hex => Format::Rgb,
        other => other,
    };
    let picker = Rc::new(Picker {
        app: app.clone(),
        pos: Cell::new((pixels.width / 2, pixels.height / 2)),
        pixels,
        scale,
        views: RefCell::new(Vec::new()),
        zoom: Cell::new(DEFAULT_ZOOM),
        detail_format,
        on_pick: RefCell::new(Some(Box::new(on_pick))),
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
            picker.pixels.crop(
                origin.0.round() as i32,
                origin.1.round() as i32,
                (f64::from(g.width()) * scale.0).round() as i32,
                (f64::from(g.height()) * scale.1).round() as i32,
            )
        };
        let view = build_view(&picker, index, &paintable, origin, g);
        view.window.fullscreen_on_monitor(monitor);
        picker.views.borrow_mut().push(view);
    }
    if monitors.is_empty() {
        let view = build_view(
            &picker,
            0,
            &texture,
            (0.0, 0.0),
            gdk::Rectangle::new(0, 0, texture.width(), texture.height()),
        );
        view.window.fullscreen();
        picker.views.borrow_mut().push(view);
    }

    if let Some(first) = picker.views.borrow().first() {
        let weak = Rc::downgrade(&picker);
        screen::play_intro(&first.window, move |progress| {
            if let Some(picker) = weak.upgrade() {
                picker.intro.set(progress);
                for view in picker.views.borrow().iter() {
                    view.glow.queue_draw();
                }
            }
        });
    }
    for view in picker.views.borrow().iter() {
        view.window.present();
    }
    picker.refresh();
}

fn build_view(
    picker: &Rc<Picker>,
    index: usize,
    paintable: &gdk::Texture,
    origin: (f64, f64),
    geometry: gdk::Rectangle,
) -> View {
    let picture = gtk::Picture::builder()
        .paintable(paintable)
        .content_fit(gtk::ContentFit::Fill)
        .can_shrink(true)
        .build();

    let grid = gtk::DrawingArea::builder()
        .content_width(LOUPE_SIZE)
        .content_height(LOUPE_SIZE)
        .build();
    let swatch = gtk::DrawingArea::builder()
        .content_width(28)
        .content_height(28)
        .valign(gtk::Align::Center)
        .build();
    let label = |class: &str| {
        gtk::Label::builder()
            .xalign(0.0)
            .css_classes([class])
            .build()
    };
    let (hex, detail, coords) = (
        label("loupe-hex"),
        label("loupe-detail"),
        label("loupe-detail"),
    );
    let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text.append(&hex);
    text.append(&detail);
    text.append(&coords);
    let info = gtk::Box::builder().spacing(10).margin_start(2).build();
    info.append(&swatch);
    info.append(&text);

    let loupe = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["loupe"])
        .build();
    loupe.append(&grid);
    loupe.append(&info);

    let fixed = gtk::Fixed::builder().can_target(false).build();
    fixed.put(&loupe, 0.0, 0.0);

    let glow = gtk::DrawingArea::builder().can_target(false).build();
    let overlay = gtk::Overlay::builder().child(&picture).build();
    overlay.add_overlay(&glow);
    overlay.add_overlay(&fixed);
    overlay.set_cursor_from_name(Some("crosshair"));

    let window = gtk::Window::builder()
        .application(&picker.app)
        .decorated(false)
        .title("Color Picker")
        .css_classes(["picker-overlay"])
        .child(&overlay)
        .build();
    window.set_widget_name(WINDOW_NAME);

    let p = picker.clone();
    glow.set_draw_func(move |_, cr, w, h| screen::draw_edge_glow(cr, w, h, p.intro.get()));
    let p = picker.clone();
    grid.set_draw_func(move |_, cr, w, _| p.draw_grid(cr, w));
    let p = picker.clone();
    swatch.set_draw_func(move |_, cr, w, h| {
        if let Some(color) = p.color() {
            draw_swatch(cr, color, w, h);
        }
    });

    let motion = gtk::EventControllerMotion::new();
    let p = picker.clone();
    motion.connect_enter(move |_, x, y| p.pointer(index, x, y));
    let p = picker.clone();
    motion.connect_motion(move |_, x, y| p.pointer(index, x, y));
    overlay.add_controller(motion);

    let click = gtk::GestureClick::builder().button(0).build();
    let p = picker.clone();
    click.connect_released(move |gesture, _, x, y| match gesture.current_button() {
        gdk::BUTTON_PRIMARY => {
            p.pointer(index, x, y);
            p.finish(p.color());
        }
        gdk::BUTTON_SECONDARY => p.finish(None),
        _ => {}
    });
    overlay.add_controller(click);

    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let p = picker.clone();
    scroll.connect_scroll(move |_, _, dy| {
        p.zoom_by(if dy < 0.0 { 1 } else { -1 });
        glib::Propagation::Stop
    });
    overlay.add_controller(scroll);

    let keys = gtk::EventControllerKey::new();
    let p = picker.clone();
    keys.connect_key_pressed(move |_, key, _, modifiers| p.key(key, modifiers));
    window.add_controller(keys);

    // Place the loupe once the window has a size, even before the pointer moves.
    let p = picker.clone();
    window.connect_map(move |_| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.refresh());
    });

    let p = picker.clone();
    window.connect_close_request(move |_| {
        p.finish(None);
        glib::Propagation::Proceed
    });

    View {
        window,
        origin,
        size: (f64::from(geometry.width()), f64::from(geometry.height())),
        fixed,
        glow,
        loupe,
        grid,
        swatch,
        hex,
        detail,
        coords,
    }
}

impl Picker {
    fn color(&self) -> Option<Rgb> {
        let (x, y) = self.pos.get();
        self.pixels.get(x, y)
    }

    fn pointer(&self, index: usize, x: f64, y: f64) {
        let Some(origin) = self.views.borrow().get(index).map(|v| v.origin) else {
            return;
        };
        let px = (origin.0 + x * self.scale.0).floor() as i32;
        let py = (origin.1 + y * self.scale.1).floor() as i32;
        self.move_to(px, py);
    }

    fn move_to(&self, x: i32, y: i32) {
        let x = x.clamp(0, self.pixels.width - 1);
        let y = y.clamp(0, self.pixels.height - 1);
        if self.pos.replace((x, y)) != (x, y) {
            self.refresh();
        }
    }

    fn zoom_by(&self, delta: isize) {
        let next = self.zoom.get().saturating_add_signed(delta);
        self.zoom.set(next.min(ZOOM_LEVELS.len() - 1));
        self.refresh();
    }

    fn key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        let step = if modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
            10
        } else {
            1
        };
        let (x, y) = self.pos.get();
        match key {
            gdk::Key::Escape => self.finish(None),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space => self.finish(self.color()),
            gdk::Key::Left => self.move_to(x - step, y),
            gdk::Key::Right => self.move_to(x + step, y),
            gdk::Key::Up => self.move_to(x, y - step),
            gdk::Key::Down => self.move_to(x, y + step),
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => self.zoom_by(1),
            gdk::Key::minus | gdk::Key::KP_Subtract => self.zoom_by(-1),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    /// Moves the loupe to the current pixel on whichever monitor shows it.
    fn refresh(&self) {
        let (x, y) = self.pos.get();
        let Some(color) = self.color() else { return };
        let label = color.hex();
        let detail = self.detail_format.format(color);
        let coords = format!("x {x}  y {y}");

        for view in self.views.borrow().iter() {
            let local_x = (f64::from(x) + 0.5 - view.origin.0) / self.scale.0;
            let local_y = (f64::from(y) + 0.5 - view.origin.1) / self.scale.1;
            let inside =
                (0.0..view.size.0).contains(&local_x) && (0.0..view.size.1).contains(&local_y);
            view.loupe.set_visible(inside);
            if !inside {
                continue;
            }
            view.hex.set_label(&label);
            view.detail.set_label(&detail);
            view.coords.set_label(&coords);

            let (_, width, _, _) = view.loupe.measure(gtk::Orientation::Horizontal, -1);
            let (_, height, _, _) = view.loupe.measure(gtk::Orientation::Vertical, width);
            let (width, height) = (f64::from(width), f64::from(height));
            // Sit below-right of the pixel; flip to the other side near edges.
            let mut left = local_x + LOUPE_OFFSET;
            if left + width > view.size.0 {
                left = local_x - LOUPE_OFFSET - width;
            }
            let mut top = local_y + LOUPE_OFFSET;
            if top + height > view.size.1 {
                top = local_y - LOUPE_OFFSET - height;
            }
            view.fixed.move_(&view.loupe, left.max(0.0), top.max(0.0));
            view.grid.queue_draw();
            view.swatch.queue_draw();
        }
    }

    /// Ends the session once. The callback runs while the overlay still has
    /// focus, so the clipboard write is attributed to a focused surface.
    fn finish(&self, picked: Option<Rgb>) {
        let Some(on_pick) = self.on_pick.take() else {
            return;
        };
        on_pick(&self.app, picked);
        // Destroy after the current event: tearing down the window that is
        // handling a click leaves GTK's pointer state stuck.
        let views = self.views.take();
        glib::idle_add_local_once(move || {
            for view in views {
                view.window.destroy();
            }
        });
    }

    fn draw_grid(&self, cr: &cairo::Context, size: i32) {
        let n = ZOOM_LEVELS[self.zoom.get()];
        let cell = f64::from(size) / f64::from(n);
        let (cx, cy) = self.pos.get();
        let half = n / 2;

        rounded_rect(cr, 0.0, 0.0, f64::from(size), f64::from(size), 10.0);
        cr.clip();
        for row in 0..n {
            for col in 0..n {
                match self.pixels.get(cx + col - half, cy + row - half) {
                    Some(c) => cr.set_source_rgb(unit(c.r), unit(c.g), unit(c.b)),
                    // Beyond the screen edge.
                    None => cr.set_source_rgb(0.08, 0.09, 0.12),
                }
                // Overlap by a hair so no seams show between cells.
                cr.rectangle(
                    f64::from(col) * cell,
                    f64::from(row) * cell,
                    cell + 0.5,
                    cell + 0.5,
                );
                let _ = cr.fill();
            }
        }

        cr.set_source_rgba(0.0, 0.0, 0.0, 0.16);
        cr.set_line_width(1.0);
        for k in 1..n {
            let at = (f64::from(k) * cell).round() + 0.5;
            cr.move_to(at, 0.0);
            cr.line_to(at, f64::from(size));
            cr.move_to(0.0, at);
            cr.line_to(f64::from(size), at);
        }
        let _ = cr.stroke();

        // Center pixel: white ring with a dark edge so it reads on any color.
        let start = f64::from(half) * cell;
        cr.rectangle(start - 1.0, start - 1.0, cell + 2.0, cell + 2.0);
        cr.set_source_rgb(0.0, 0.0, 0.0);
        cr.set_line_width(3.0);
        let _ = cr.stroke();
        cr.rectangle(start - 1.0, start - 1.0, cell + 2.0, cell + 2.0);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.set_line_width(1.5);
        let _ = cr.stroke();
    }
}

pub fn unit(channel: u8) -> f64 {
    f64::from(channel) / 255.0
}

pub fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// A rounded color chip with a subtle outline, readable on dark and light.
pub fn draw_swatch(cr: &cairo::Context, color: Rgb, w: i32, h: i32) {
    let (w, h) = (f64::from(w), f64::from(h));
    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, (w.min(h) / 4.0).min(10.0));
    cr.set_source_rgb(unit(color.r), unit(color.g), unit(color.b));
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.85, 0.87, 0.91, 0.35);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}
