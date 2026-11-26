//! The drawing overlay: one transparent window per monitor over the live
//! screen, each with its own canvas, plus a small palette in its own window
//! that can be dragged anywhere.
//!
//! Two modes. Drawing: the canvases take the pointer. Using apps: strokes
//! stay on screen but clicks fall through to the apps below; the palette
//! stays clickable, which is why it is a separate window.
//!
//! Placement, stacking and click-through are done one way per desktop:
//!
//! - GNOME: the windows are registered with the Shell extension as one
//!   group (`overlay.js`), which keeps each canvas over its monitor and above
//!   other windows, keeps the palette above the canvases whatever GNOME
//!   raises, and makes the canvases click-through. Wayland apps can't do any
//!   of that, and GTK's input region didn't reliably reach the compositor.
//! - Elsewhere (or without the extension): fullscreen canvases, with GTK's
//!   input region for click-through.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use kairo_config::Config;
use kairo_platform::gnome_extension::{self, ExtensionState};
use kairo_platform::Compositor;

use super::canvas::{Canvas, Color, Point, Tool};
use crate::{daemon, screen};

pub const WINDOW_NAME: &str = "kairo-draw";
/// Canvas window titles are this plus the monitor number; the extension
/// finds windows by title.
const TITLE: &str = "Kairo Draw on Screen";
const PALETTE_TITLE: &str = "Kairo Draw on Screen palette";

/// The palette's colors, in key order (1–7).
const COLORS: [&str; 7] = [
    "#F0506E", "#F5C451", "#42C7B7", "#5B9DF5", "#A78BFA", "#FFFFFF", "#15191F",
];
const COLOR_NAMES: [&str; 7] = ["Red", "Yellow", "Teal", "Blue", "Iris", "White", "Black"];
/// Pen widths for thin, medium and thick, in logical pixels.
const SIZES: [f64; 3] = [3.0, 6.0, 12.0];
const ERASER_RADIUS: f64 = 10.0;
const TOAST_MS: u64 = 1800;

/// Where the palette starts: `top`, `bottom`, `top-left`, `top-right`,
/// `bottom-left` or `bottom-right` (the extension places it).
const ANCHORS: [&str; 6] = [
    "top",
    "bottom",
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
];

/// On GNOME, Draw on Screen needs Kairo's Shell extension; tells the user
/// what to do when it couldn't take the drawing. `detail` is the error.
fn explain_missing_extension(detail: String) {
    glib::spawn_future_local(async move {
        let state = daemon::run_async(async {
            let conn = zbus::Connection::session().await.ok()?;
            Some(gnome_extension::state(&conn).await)
        })
        .await
        .flatten()
        .unwrap_or(ExtensionState::Unknown);
        let body = match &state {
            ExtensionState::NeedsRelogin => {
                "Kairo's GNOME extension was installed or updated, and GNOME loads it at login. \
                 Log out and back in, then try again."
                    .to_owned()
            }
            ExtensionState::Disabled => "Kairo's GNOME extension is turned off.".to_owned(),
            ExtensionState::NotInstalled => {
                "Kairo's GNOME extension isn't installed. Reinstall Kairo, then log out and back in.".to_owned()
            }
            ExtensionState::Error(e) => format!("Kairo's GNOME extension failed to load: {e}"),
            ExtensionState::Active | ExtensionState::Unknown => {
                format!("GNOME didn't take the drawing windows. If you updated Kairo, log out and back in.\n\n{detail}")
            }
        };
        let dialog = adw::AlertDialog::builder()
            .heading("Draw on Screen needs Kairo's GNOME extension")
            .body(body)
            .close_response("close")
            .build();
        dialog.add_response("close", "Close");
        if state == ExtensionState::Disabled {
            dialog.add_response("enable", "Turn On");
            dialog.set_response_appearance("enable", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("enable"));
        }
        dialog.connect_response(Some("enable"), |_, _| {
            glib::spawn_future_local(async {
                let _ = daemon::run_async(async {
                    let conn = zbus::Connection::session().await?;
                    gnome_extension::enable(&conn).await
                })
                .await;
            });
        });
        dialog.present(None::<&gtk::Widget>);
    });
}

/// One monitor's canvas.
struct View {
    window: gtk::Window,
    /// The monitor, in logical (layout) coordinates.
    geometry: gdk::Rectangle,
    area: gtk::DrawingArea,
    canvas: RefCell<Canvas>,
    toast: gtk::Label,
}

/// The palette window and the controls that reflect state.
struct Palette {
    window: gtk::Window,
    mode: gtk::ToggleButton,
    mode_icon: gtk::Image,
    mode_label: gtk::Label,
    tools: Vec<(Tool, gtk::ToggleButton)>,
    swatch: gtk::DrawingArea,
    color_menu: gtk::MenuButton,
    colors: Vec<gtk::ToggleButton>,
    sizes: Vec<gtk::ToggleButton>,
    undo: gtk::Button,
    redo: gtk::Button,
    clear: gtk::Button,
}

/// How placement, stacking and click-through are done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Backend {
    /// Waiting to hear whether the extension took the windows.
    Pending,
    /// The GNOME Shell extension manages the group.
    Extension,
    /// Fullscreen canvases and GTK's input region.
    Fallback,
}

pub struct Session {
    app: adw::Application,
    views: RefCell<Vec<View>>,
    palette: RefCell<Option<Palette>>,
    /// Bounding box of all monitors, in logical coordinates; a capture
    /// covers exactly this.
    layout: (i32, i32, i32, i32),
    tool: Cell<Tool>,
    color: Cell<usize>,
    size: Cell<usize>,
    anchor: String,
    /// Clicks pass through to the apps below.
    using_apps: Cell<bool>,
    backend: Cell<Backend>,
    /// Closes the overlay when monitors are added or removed.
    monitors_handler: RefCell<Option<(gtk::gio::ListModel, glib::SignalHandlerId)>>,
    /// The monitor last drawn on; copy and save act on it.
    active: Cell<usize>,
    intro: Cell<f64>,
    /// Bumped by each toast; a toast's timer only hides it if no newer one
    /// came since. (Timers aren't cancelled: removing one that already
    /// fired is a GLib error, which glib-rs turns into a panic.)
    toast_serial: Cell<u64>,
    /// A copy or save is capturing the screen.
    capturing: Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Weak<Session>> = const { RefCell::new(Weak::new()) };
}

/// The open overlay, if any.
pub fn current() -> Option<Rc<Session>> {
    CURRENT
        .with_borrow(Weak::upgrade)
        .filter(|s| !s.views.borrow().is_empty())
}

pub fn present(app: &adw::Application) {
    let monitors = screen::monitors();
    let layout = monitors.iter().map(|m| m.geometry()).fold(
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
    let config = Config::load().unwrap_or_default().draw;
    let session = Rc::new(Session {
        app: app.clone(),
        views: RefCell::new(Vec::new()),
        palette: RefCell::new(None),
        layout,
        tool: Cell::new(Tool::Pen),
        color: Cell::new(
            COLORS
                .iter()
                .position(|c| c.eq_ignore_ascii_case(&config.color))
                .unwrap_or(0),
        ),
        size: Cell::new(usize::from(config.size).min(SIZES.len() - 1)),
        anchor: ANCHORS
            .into_iter()
            .find(|a| *a == config.palette)
            .unwrap_or("top")
            .to_owned(),
        using_apps: Cell::new(false),
        backend: Cell::new(Backend::Pending),
        monitors_handler: RefCell::new(None),
        active: Cell::new(0),
        intro: Cell::new(0.0),
        toast_serial: Cell::new(0),
        capturing: Cell::new(false),
    });

    for (index, monitor) in monitors.iter().enumerate() {
        let geometry = monitor.geometry();
        // No monitor-sized default size: Mutter auto-maximizes windows that
        // big when they map. The extension (or fullscreen) sizes them.
        let view = build_view(&session, index, geometry);
        session.views.borrow_mut().push(view);
    }
    if monitors.is_empty() {
        let view = build_view(&session, 0, gdk::Rectangle::new(0, 0, 1920, 1080));
        view.window.fullscreen();
        session.views.borrow_mut().push(view);
    }
    let parent = session.views.borrow()[0].window.clone();
    *session.palette.borrow_mut() = Some(build_palette(&session, &parent));
    session.sync_palette();
    CURRENT.with_borrow_mut(|current| *current = Rc::downgrade(&session));

    let weak = Rc::downgrade(&session);
    screen::play_intro(&parent, move |progress| {
        if let Some(session) = weak.upgrade() {
            session.intro.set(progress);
            session.redraw();
        }
    });
    for view in session.views.borrow().iter() {
        view.window.present();
    }
    if let Some(palette) = session.palette.borrow().as_ref() {
        palette.window.present();
    }

    // A monitor added or removed would leave canvases on the wrong screens;
    // close instead (the drawing is tied to the old layout anyway).
    if let Some(display) = gdk::Display::default() {
        let list = display.monitors();
        let weak = Rc::downgrade(&session);
        let id = list.connect_items_changed(move |_, _, _, _| {
            if let Some(session) = weak.upgrade() {
                session.close();
            }
        });
        *session.monitors_handler.borrow_mut() = Some((list, id));
    }

    // Hand the windows to the Shell extension as one group; without it,
    // fall back to fullscreen.
    let weak = Rc::downgrade(&session);
    // Each canvas with the monitor it belongs on: a Wayland window can't
    // pick its monitor, so GNOME would open them all where the pointer is.
    let canvases: Vec<gnome_extension::Canvas> = session
        .views
        .borrow()
        .iter()
        .map(|v| gnome_extension::Canvas {
            title: v.window.title().unwrap_or_default().to_string(),
            monitor: (v.geometry.x(), v.geometry.y(), v.geometry.width(), v.geometry.height()),
        })
        .collect();
    let anchor = session.anchor.clone();
    glib::spawn_future_local(async move {
        let registered = daemon::run_async(async move {
            let conn = zbus::Connection::session().await?;
            gnome_extension::register_overlay(&conn, &canvases, PALETTE_TITLE, &anchor).await
        })
        .await;
        let Some(session) = weak.upgrade() else {
            return;
        };
        if session.views.borrow().is_empty() {
            return; // closed meanwhile
        }
        if matches!(registered, Some(Ok(true))) {
            session.backend.set(Backend::Extension);
        } else if kairo_platform::Session::detect().compositor == Compositor::Gnome {
            // GNOME paints fullscreen windows over black and only keeps
            // windows above others for the extension, so there's no
            // fallback worth showing: say what's missing instead.
            let detail = match registered {
                Some(Err(e)) => e.to_string(),
                Some(Ok(_)) => "its windows weren't found in time".to_owned(),
                None => "there's no session bus".to_owned(),
            };
            eprintln!("kairo: the GNOME extension didn't take the drawing: {detail}");
            session.close();
            explain_missing_extension(detail);
            return;
        } else {
            eprintln!(
                "kairo: the GNOME extension didn't take the drawing ({registered:?}); \
                 using fullscreen windows"
            );
            session.backend.set(Backend::Fallback);
            let monitors = screen::monitors();
            for (view, monitor) in session.views.borrow().iter().zip(&monitors) {
                view.window.fullscreen_on_monitor(monitor);
            }
        }
        // A switch made while waiting takes effect now.
        session.apply_mode();
    });

    // Development aid: draw a few strokes through the same path a drag
    // takes, for tests where pointer input can't be injected.
    #[cfg(debug_assertions)]
    if let Some(demo) = std::env::var_os("KAIRO_DRAW_DEMO") {
        let s = session.clone();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            s.demo();
            // `save`: then save the screen and close, for checking captures
            // on a real session.
            if demo == "save" {
                s.capture(Act::Save);
                let s = s.clone();
                glib::timeout_add_local_once(Duration::from_millis(3000), move || s.close());
            }
        });
    }
}

fn build_view(session: &Rc<Session>, index: usize, geometry: gdk::Rectangle) -> View {
    let area = gtk::DrawingArea::new();
    area.set_cursor_from_name(Some("crosshair"));

    let toast = gtk::Label::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .visible(false)
        .css_classes(["draw-toast"])
        .build();
    let overlay = gtk::Overlay::builder().child(&area).build();
    overlay.add_overlay(&toast);

    let window = gtk::Window::builder()
        .application(&session.app)
        .decorated(false)
        .title(format!("{TITLE} {}", index + 1))
        .css_classes(["draw-live"])
        .child(&overlay)
        .build();
    window.set_widget_name(WINDOW_NAME);

    let s = session.clone();
    area.set_draw_func(move |_, cr, w, h| s.draw(index, cr, w, h));

    // Mouse, touchpad, touch and stylus all arrive as drags.
    let drag = gtk::GestureDrag::builder()
        .button(gdk::BUTTON_PRIMARY)
        .build();
    let s = session.clone();
    drag.connect_drag_begin(move |gesture, x, y| {
        s.stroke_begin(index, Session::point(gesture, x, y))
    });
    let s = session.clone();
    drag.connect_drag_update(move |gesture, dx, dy| {
        if let Some((x, y)) = gesture.start_point() {
            s.stroke_move(index, Session::point(gesture, x + dx, y + dy));
        }
    });
    let s = session.clone();
    drag.connect_drag_end(move |_, _, _| s.stroke_end(index));
    area.add_controller(drag);

    add_keys(session, &window, index);

    // Without the extension, click-through is the input region, which GTK
    // may reset when it lays the window out; put ours back each time.
    let s = session.clone();
    window.connect_realize(move |window| {
        if let Some(surface) = window.surface() {
            let s = s.clone();
            surface.connect_layout(move |_, _, _| s.apply_input_regions());
        }
    });

    let s = session.clone();
    window.connect_close_request(move |_| {
        s.close();
        glib::Propagation::Proceed
    });

    View {
        window,
        geometry,
        area,
        canvas: RefCell::new(Canvas::default()),
        toast,
    }
}

fn add_keys(session: &Rc<Session>, window: &gtk::Window, index: usize) {
    let keys = gtk::EventControllerKey::new();
    let s = session.clone();
    keys.connect_key_pressed(move |_, key, _, modifiers| s.key(index, key, modifiers));
    window.add_controller(keys);
}

/// A round dot of `color`, `radius` px, for swatches.
fn dot(color: Color, radius: impl Fn() -> f64 + 'static) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(20)
        .content_height(20)
        .build();
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.arc(w / 2.0, h / 2.0, radius(), 0.0, std::f64::consts::TAU);
        cr.set_source_rgb(color.r, color.g, color.b);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.85, 0.87, 0.91, 0.5);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    area
}

fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .css_classes(["flat", "draw-tool"])
        // Keys belong to the overlay, not to a focused button.
        .can_focus(false)
        .build()
}

fn build_palette(session: &Rc<Session>, parent: &gtk::Window) -> Palette {
    let palette = gtk::Box::builder()
        .spacing(2)
        .css_classes(["draw-palette"])
        .build();
    let separator = || {
        gtk::Separator::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(3)
            .margin_end(3)
            .build()
    };

    // Grip: drag it to move the palette. The compositor moves the window,
    // as for a title bar, so it follows the pointer exactly.
    let grip = gtk::Image::builder()
        .icon_name("list-drag-handle-symbolic")
        .tooltip_text("Drag to move")
        .css_classes(["draw-grip"])
        .build();
    grip.set_cursor_from_name(Some("grab"));
    let grip_drag = gtk::GestureDrag::builder()
        .button(gdk::BUTTON_PRIMARY)
        .build();
    grip_drag.connect_drag_begin(|gesture, x, y| {
        let (Some(widget), Some(device)) = (gesture.widget(), gesture.device()) else {
            return;
        };
        let Some(native) = widget.native() else {
            return;
        };
        let Some(toplevel) = native.surface().and_downcast::<gdk::Toplevel>() else {
            return;
        };
        let (wx, wy) = widget
            .compute_point(
                native.upcast_ref::<gtk::Widget>(),
                &gtk::graphene::Point::new(x as f32, y as f32),
            )
            .map_or((x, y), |p| (f64::from(p.x()), f64::from(p.y())));
        let (tx, ty) = native.surface_transform();
        gesture.set_state(gtk::EventSequenceState::Claimed);
        toplevel.begin_move(
            &device,
            gesture.current_button() as i32,
            wx + tx,
            wy + ty,
            gesture.current_event_time(),
        );
    });
    grip.add_controller(grip_drag);
    palette.append(&grip);

    // Mode, first and labelled: the one control people look for. Symbolic
    // icons follow the button's text color; Kairo's own are drawn in Iris
    // and vanish on the Iris pill.
    let mode_icon = gtk::Image::from_icon_name("input-mouse-symbolic");
    let mode_label = gtk::Label::new(Some("Use apps"));
    let mode_content = gtk::Box::builder().spacing(6).build();
    mode_content.append(&mode_icon);
    mode_content.append(&mode_label);
    let mode = gtk::ToggleButton::builder()
        .child(&mode_content)
        .tooltip_text(
            "Switch between drawing and using your apps; the drawing stays (M, or ⊞ Win+Shift+D from anywhere)",
        )
        .css_classes(["draw-mode"])
        .can_focus(false)
        .build();
    let s = session.clone();
    mode.connect_clicked(move |b| s.set_using_apps(b.is_active()));
    palette.append(&mode);
    palette.append(&separator());

    let mut tools = Vec::new();
    for (tool, icon, tip) in [
        (Tool::Pen, "kairo-pen", "Pen (P)"),
        (Tool::Highlighter, "kairo-highlighter", "Highlighter (H)"),
        (
            Tool::Eraser,
            "kairo-eraser",
            "Eraser (E): removes whole strokes",
        ),
    ] {
        let button = gtk::ToggleButton::builder()
            .icon_name(icon)
            .tooltip_text(tip)
            .css_classes(["flat", "draw-tool"])
            .can_focus(false)
            .build();
        if let Some((_, first)) = tools.first() {
            button.set_group(Some(first));
        }
        let s = session.clone();
        button.connect_clicked(move |b| {
            if b.is_active() {
                s.set_tool(tool);
            }
        });
        palette.append(&button);
        tools.push((tool, button));
    }

    // One color button: shows the current color at the current size; a
    // tap opens every color and size.
    let weak = Rc::downgrade(session);
    let swatch = gtk::DrawingArea::builder()
        .content_width(20)
        .content_height(20)
        .build();
    swatch.set_draw_func(move |_, cr, w, h| {
        let Some(s) = weak.upgrade() else { return };
        let color = s.color();
        let radius = (s.width() / 2.0 + 2.5).min(9.0);
        let (w, h) = (f64::from(w), f64::from(h));
        cr.arc(w / 2.0, h / 2.0, radius, 0.0, std::f64::consts::TAU);
        cr.set_source_rgb(color.r, color.g, color.b);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.85, 0.87, 0.91, 0.6);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
    });
    let color_grid = gtk::Grid::builder()
        .row_spacing(4)
        .column_spacing(4)
        .build();
    let mut colors: Vec<gtk::ToggleButton> = Vec::new();
    for (i, hex) in COLORS.iter().enumerate() {
        let color = Color::parse(hex).expect("palette colors are valid");
        let button = gtk::ToggleButton::builder()
            .child(&dot(color, || 8.0))
            .tooltip_text(format!("{} ({})", COLOR_NAMES[i], i + 1))
            .css_classes(["flat", "draw-swatch"])
            .can_focus(false)
            .build();
        if let Some(first) = colors.first() {
            button.set_group(Some(first));
        }
        let s = session.clone();
        button.connect_clicked(move |b| {
            if b.is_active() {
                s.set_color(i);
            }
        });
        color_grid.attach(&button, (i % 4) as i32, (i / 4) as i32, 1, 1);
        colors.push(button);
    }
    let size_row = gtk::Box::builder()
        .spacing(4)
        .halign(gtk::Align::Center)
        .build();
    let mut sizes: Vec<gtk::ToggleButton> = Vec::new();
    for (i, width) in SIZES.iter().enumerate() {
        let radius = (width / 2.0 + 1.0).min(8.0);
        let light = Color {
            r: 0.85,
            g: 0.87,
            b: 0.91,
        };
        let button = gtk::ToggleButton::builder()
            .child(&dot(light, move || radius))
            .tooltip_text(["Thin", "Medium", "Thick"][i].to_owned() + " ([ and ])")
            .css_classes(["flat", "draw-swatch"])
            .can_focus(false)
            .build();
        if let Some(first) = sizes.first() {
            button.set_group(Some(first));
        }
        let s = session.clone();
        button.connect_clicked(move |b| {
            if b.is_active() {
                s.set_size(i);
            }
        });
        size_row.append(&button);
        sizes.push(button);
    }
    let color_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .margin_top(4)
        .margin_bottom(4)
        .margin_start(4)
        .margin_end(4)
        .build();
    color_box.append(&color_grid);
    color_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    color_box.append(&size_row);
    let color_menu = gtk::MenuButton::builder()
        .child(&swatch)
        .tooltip_text("Color and size (1–7, [ ])")
        .popover(&gtk::Popover::builder().child(&color_box).build())
        .css_classes(["flat", "draw-tool"])
        .can_focus(false)
        .build();
    palette.append(&color_menu);
    palette.append(&separator());

    let undo = icon_button("edit-undo-symbolic", "Undo (Ctrl+Z)");
    let redo = icon_button("edit-redo-symbolic", "Redo (Ctrl+Shift+Z)");
    palette.append(&undo);
    palette.append(&redo);

    // Less frequent actions behind one button.
    let menu_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let menu_item = |icon: &str, label: &str, key: &str| {
        let content = gtk::Box::builder().spacing(10).build();
        content.append(&gtk::Image::from_icon_name(icon));
        content.append(
            &gtk::Label::builder()
                .label(label)
                .hexpand(true)
                .xalign(0.0)
                .build(),
        );
        content.append(
            &gtk::Label::builder()
                .label(key)
                .css_classes(["dim-label"])
                .build(),
        );
        let button = gtk::Button::builder()
            .child(&content)
            .css_classes(["flat"])
            .can_focus(false)
            .build();
        menu_box.append(&button);
        button
    };
    let copy = menu_item("edit-copy-symbolic", "Copy screen with drawing", "Ctrl+C");
    let save = menu_item(
        "document-save-symbolic",
        "Save screen with drawing",
        "Ctrl+S",
    );
    let clear = menu_item("edit-clear-all-symbolic", "Clear drawing", "Delete");
    let more_popover = gtk::Popover::builder().child(&menu_box).build();
    let more = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text("Copy, save, clear")
        .popover(&more_popover)
        .css_classes(["flat", "draw-tool"])
        .can_focus(false)
        .build();
    palette.append(&more);
    palette.append(&separator());

    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Stop drawing (Esc)")
        .css_classes(["draw-close"])
        .can_focus(false)
        .build();
    palette.append(&close);

    for (button, act) in [
        (&undo, Act::Undo),
        (&redo, Act::Redo),
        (&clear, Act::Clear),
        (&copy, Act::Copy),
        (&save, Act::Save),
        (&close, Act::Close),
    ] {
        let s = session.clone();
        let popover = more_popover.clone();
        button.connect_clicked(move |_| {
            popover.popdown();
            let index = s.active.get();
            s.act(index, act);
        });
    }

    // Room around the palette for its shadow.
    palette.set_margin_top(8);
    palette.set_margin_bottom(12);
    palette.set_margin_start(10);
    palette.set_margin_end(10);
    let window = gtk::Window::builder()
        .application(&session.app)
        .decorated(false)
        .resizable(false)
        .title(PALETTE_TITLE)
        // A transient of the canvas: GNOME keeps it above the canvas and in
        // the same "above" layer.
        .transient_for(parent)
        .css_classes(["draw-live"])
        .child(&palette)
        .build();
    window.set_widget_name(WINDOW_NAME);
    add_keys(session, &window, 0);
    let s = session.clone();
    window.connect_close_request(move |_| {
        s.close();
        glib::Propagation::Proceed
    });

    Palette {
        window,
        mode,
        mode_icon,
        mode_label,
        tools,
        swatch,
        color_menu,
        colors,
        sizes,
        undo,
        redo,
        clear,
    }
}

#[derive(Clone, Copy)]
enum Act {
    Undo,
    Redo,
    Clear,
    Copy,
    Save,
    Close,
}

impl Session {
    fn width(&self) -> f64 {
        SIZES[self.size.get()]
    }

    fn color(&self) -> Color {
        Color::parse(COLORS[self.color.get()]).expect("palette colors are valid")
    }

    fn set_tool(&self, tool: Tool) {
        self.tool.set(tool);
        self.set_using_apps(false);
        self.sync_palette();
    }

    fn set_color(&self, index: usize) {
        self.color.set(index.min(COLORS.len() - 1));
        // Picking a color means drawing, not erasing.
        if self.tool.get() == Tool::Eraser {
            self.tool.set(Tool::Pen);
        }
        self.set_using_apps(false);
        self.sync_palette();
        if let Some(palette) = self.palette.borrow().as_ref() {
            palette.color_menu.popdown();
        }
    }

    fn set_size(&self, index: usize) {
        self.size.set(index.min(SIZES.len() - 1));
        self.sync_palette();
    }

    /// Switches between drawing and using the apps below.
    pub fn toggle_using_apps(&self) {
        self.set_using_apps(!self.using_apps.get());
    }

    fn set_using_apps(&self, on: bool) {
        if self.using_apps.replace(on) == on {
            return;
        }
        self.apply_mode();
        self.sync_palette();
        if on {
            self.toast("Using apps. The drawing stays");
        } else if let Some(palette) = self.palette.borrow().as_ref() {
            // Back to drawing: the keyboard goes to the palette, which never
            // covers anything (activating a canvas would raise it).
            palette.window.present();
        }
    }

    /// Makes the canvases take input or let it through, per the backend.
    fn apply_mode(&self) {
        match self.backend.get() {
            // Applied once the extension answers.
            Backend::Pending => {}
            Backend::Fallback => self.apply_input_regions(),
            Backend::Extension => {
                let on = self.using_apps.get();
                glib::spawn_future_local(async move {
                    let result = daemon::run_async(async move {
                        let conn = zbus::Connection::session().await?;
                        gnome_extension::set_overlay_pass_through(&conn, on).await
                    })
                    .await;
                    if !matches!(result, Some(Ok(true))) {
                        eprintln!("kairo: couldn't switch click-through: {result:?}");
                    }
                });
            }
        }
    }

    /// The fallback's click-through: the canvases take input while drawing
    /// and none while using apps (the palette is its own window).
    fn apply_input_regions(&self) {
        if self.backend.get() != Backend::Fallback {
            return;
        }
        for view in self.views.borrow().iter() {
            let Some(surface) = view.window.surface() else {
                continue;
            };
            let region = if self.using_apps.get() {
                cairo::Region::create()
            } else {
                cairo::Region::create_rectangle(&cairo::RectangleInt::new(
                    0,
                    0,
                    surface.width(),
                    surface.height(),
                ))
            };
            surface.set_input_region(&region);
        }
    }

    /// Makes the palette show the current mode, tool, color and size.
    fn sync_palette(&self) {
        let using_apps = self.using_apps.get();
        let palette = self.palette.borrow();
        let Some(p) = palette.as_ref() else { return };
        if p.mode.is_active() != using_apps {
            p.mode.set_active(using_apps);
        }
        // The button offers the other mode.
        p.mode_icon.set_icon_name(Some(if using_apps {
            "document-edit-symbolic"
        } else {
            "input-mouse-symbolic"
        }));
        p.mode_label
            .set_label(if using_apps { "Draw" } else { "Use apps" });
        for (tool, button) in &p.tools {
            let on = !using_apps && *tool == self.tool.get();
            if button.is_active() != on {
                button.set_active(on);
            }
        }
        if let Some(button) = p.colors.get(self.color.get())
            && !button.is_active()
        {
            button.set_active(true);
        }
        if let Some(button) = p.sizes.get(self.size.get())
            && !button.is_active()
        {
            button.set_active(true);
        }
        p.swatch.queue_draw();
        let views = self.views.borrow();
        let canvas = views.get(self.active.get()).map(|v| v.canvas.borrow());
        p.undo
            .set_sensitive(canvas.as_ref().is_some_and(|c| c.can_undo()));
        p.redo
            .set_sensitive(canvas.as_ref().is_some_and(|c| c.can_redo()));
        p.clear
            .set_sensitive(canvas.as_ref().is_some_and(|c| !c.is_empty()));
    }

    fn redraw(&self) {
        for view in self.views.borrow().iter() {
            view.area.queue_draw();
        }
    }

    fn point(gesture: &gtk::GestureDrag, x: f64, y: f64) -> Point {
        // Only a stylus reports pressure; it varies the pen's width.
        let pressure = gesture
            .current_event()
            .and_then(|event| event.axis(gdk::AxisUse::Pressure))
            .filter(|p| *p > 0.0);
        Point { x, y, pressure }
    }

    fn stroke_begin(&self, index: usize, at: Point) {
        self.active.set(index);
        let views = self.views.borrow();
        let Some(view) = views.get(index) else { return };
        match self.tool.get() {
            Tool::Eraser => {
                view.canvas.borrow_mut().erase_at(at.x, at.y, ERASER_RADIUS);
            }
            tool => view
                .canvas
                .borrow_mut()
                .begin(tool, self.color(), self.width(), at),
        }
        view.area.queue_draw();
    }

    fn stroke_move(&self, index: usize, at: Point) {
        let views = self.views.borrow();
        let Some(view) = views.get(index) else { return };
        match self.tool.get() {
            Tool::Eraser => {
                if view.canvas.borrow_mut().erase_at(at.x, at.y, ERASER_RADIUS) {
                    view.area.queue_draw();
                }
            }
            _ => {
                view.canvas.borrow_mut().extend(at);
                view.area.queue_draw();
            }
        }
    }

    fn stroke_end(&self, index: usize) {
        {
            let views = self.views.borrow();
            let Some(view) = views.get(index) else { return };
            let mut canvas = view.canvas.borrow_mut();
            match self.tool.get() {
                Tool::Eraser => canvas.end_erase(),
                _ => canvas.end(),
            }
        }
        self.sync_palette();
        self.redraw();
    }

    fn key(
        self: &Rc<Self>,
        index: usize,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> glib::Propagation {
        let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        use gdk::Key;
        match key.to_lower() {
            Key::Escape => self.act(index, Act::Close),
            Key::z if ctrl && shift => self.act(index, Act::Redo),
            Key::z if ctrl => self.act(index, Act::Undo),
            Key::y if ctrl => self.act(index, Act::Redo),
            Key::c if ctrl => self.act(index, Act::Copy),
            Key::s if ctrl => self.act(index, Act::Save),
            Key::Delete | Key::BackSpace if !ctrl => self.act(index, Act::Clear),
            Key::m if !ctrl => self.toggle_using_apps(),
            Key::p if !ctrl => self.set_tool(Tool::Pen),
            Key::h if !ctrl => self.set_tool(Tool::Highlighter),
            Key::e if !ctrl => self.set_tool(Tool::Eraser),
            Key::bracketleft => self.set_size(self.size.get().saturating_sub(1)),
            Key::bracketright => self.set_size(self.size.get() + 1),
            other => {
                let digit = other.to_unicode().and_then(|c| c.to_digit(10));
                match digit {
                    Some(d @ 1..=7) if !ctrl => self.set_color(d as usize - 1),
                    _ => return glib::Propagation::Proceed,
                }
            }
        }
        glib::Propagation::Stop
    }

    fn act(self: &Rc<Self>, index: usize, act: Act) {
        match act {
            Act::Undo | Act::Redo | Act::Clear => {
                if let Some(view) = self.views.borrow().get(index) {
                    let mut canvas = view.canvas.borrow_mut();
                    match act {
                        Act::Undo => {
                            canvas.undo();
                        }
                        Act::Redo => {
                            canvas.redo();
                        }
                        _ => canvas.clear(),
                    }
                }
                self.sync_palette();
                self.redraw();
            }
            Act::Copy | Act::Save => self.capture(act),
            Act::Close => self.close(),
        }
    }

    /// Copies or saves the live screen with the drawing on it: hides the
    /// palette, captures, and crops to the monitor drawn on last.
    fn capture(self: &Rc<Self>, act: Act) {
        if self.capturing.replace(true) {
            return;
        }
        self.set_chrome_visible(false);
        let session = self.clone();
        glib::spawn_future_local(async move {
            // Let a frame without the toasts reach the screen. (The
            // extension hides the palette itself while it captures.)
            glib::timeout_future(Duration::from_millis(150)).await;
            let grabbed = screen::grab().await;
            session.set_chrome_visible(true);
            session.capturing.set(false);
            let texture = match grabbed {
                Ok(texture) => session.crop_to_active(&texture),
                Err(e) => {
                    session.toast(&format!("Couldn't capture the screen: {e}"));
                    return;
                }
            };
            match act {
                Act::Copy => match gdk::Display::default() {
                    Some(display) => {
                        display.clipboard().set_texture(&texture);
                        session.toast("Copied. Paste it anywhere");
                    }
                    None => session.toast("Couldn't copy the image"),
                },
                _ => match save(&texture) {
                    Ok(path) => session.toast(&format!("Saved to {}", short_path(&path))),
                    Err(e) => session.toast(&format!("Couldn't save: {e}")),
                },
            }
        });
    }

    /// The part of a full capture that shows the monitor drawn on last.
    fn crop_to_active(&self, texture: &gdk::Texture) -> gdk::Texture {
        let views = self.views.borrow();
        let Some(view) = views.get(self.active.get()) else {
            return texture.clone();
        };
        let (x0, y0, x1, y1) = self.layout;
        if views.len() <= 1 || x1 <= x0 || y1 <= y0 {
            return texture.clone();
        }
        let sx = f64::from(texture.width()) / f64::from(x1 - x0);
        let sy = f64::from(texture.height()) / f64::from(y1 - y0);
        let g = view.geometry;
        screen::Pixels::from_texture(texture).crop(
            (f64::from(g.x() - x0) * sx).round() as i32,
            (f64::from(g.y() - y0) * sy).round() as i32,
            (f64::from(g.width()) * sx).round() as i32,
            (f64::from(g.height()) * sy).round() as i32,
        )
    }

    /// Hides the palette and toasts for a capture. Transparent rather than
    /// hidden: a hidden window would be placed anew when shown. (GNOME's
    /// screenshot doesn't see this opacity; there the extension hides the
    /// palette for the capture.)
    fn set_chrome_visible(&self, visible: bool) {
        if let Some(palette) = self.palette.borrow().as_ref() {
            palette.window.set_opacity(if visible { 1.0 } else { 0.0 });
        }
        if !visible {
            for view in self.views.borrow().iter() {
                view.toast.set_visible(false);
            }
        }
    }

    fn toast(&self, text: &str) {
        for view in self.views.borrow().iter() {
            view.toast.set_label(text);
            view.toast.set_visible(true);
        }
        let serial = self.toast_serial.get() + 1;
        self.toast_serial.set(serial);
        let weak = CURRENT.with_borrow(Clone::clone);
        glib::timeout_add_local_once(Duration::from_millis(TOAST_MS), move || {
            let Some(session) = weak.upgrade() else {
                return;
            };
            if session.toast_serial.get() == serial {
                for view in session.views.borrow().iter() {
                    view.toast.set_visible(false);
                }
            }
        });
    }

    /// Remembers the pen for next time and closes every window.
    fn close(&self) {
        // Take the views and palette: their handlers hold this session, so
        // keeping them would keep the windows registered after destroy().
        let views = self.views.take();
        let palette = self.palette.take();
        if views.is_empty() {
            return;
        }
        if let Some((list, id)) = self.monitors_handler.take() {
            list.disconnect(id);
        }
        let (color, size) = (COLORS[self.color.get()].to_owned(), self.size.get() as u8);
        let current = Config::load().map(|c| c.draw);
        if current.is_ok_and(|d| d.color != color || d.size != size) {
            if let Err(e) = Config::update(|c| {
                c.draw.color = color;
                c.draw.size = size;
            }) {
                eprintln!("kairo: not saving the pen: {e}");
            }
        }
        // After the current event: destroying the window handling it leaves
        // GTK's pointer state stuck.
        glib::idle_add_local_once(move || {
            if let Some(palette) = palette {
                palette.window.destroy();
            }
            for view in views {
                view.window.destroy();
            }
        });
    }

    fn draw(&self, index: usize, cr: &cairo::Context, w: i32, h: i32) {
        if let Some(view) = self.views.borrow().get(index) {
            view.canvas.borrow().draw(cr);
        }
        screen::draw_edge_glow(cr, w, h, self.intro.get());
    }

    #[cfg(debug_assertions)]
    fn demo(&self) {
        let stroke = |s: &Self, points: &[(f64, f64, Option<f64>)]| {
            let mut points = points
                .iter()
                .map(|&(x, y, pressure)| Point { x, y, pressure });
            if let Some(first) = points.next() {
                s.stroke_begin(0, first);
                points.for_each(|p| s.stroke_move(0, p));
                s.stroke_end(0);
            }
        };
        let wave: Vec<_> = (0..=40)
            .map(|i| {
                let t = f64::from(i);
                (250.0 + t * 15.0, 400.0 + (t / 4.0).sin() * 40.0, None)
            })
            .collect();
        stroke(self, &wave);
        // A stylus stroke: pressure rising then falling.
        let pressured: Vec<_> = (0..=30)
            .map(|i| {
                let t = f64::from(i) / 30.0;
                (
                    260.0 + t * 500.0,
                    480.0,
                    Some((t * std::f64::consts::PI).sin()),
                )
            })
            .collect();
        self.set_color(4);
        stroke(self, &pressured);
        self.set_color(1);
        self.set_size(2);
        let circle: Vec<_> = (0..=48)
            .map(|i| {
                let a = f64::from(i) / 48.0 * std::f64::consts::TAU;
                (640.0 + a.cos() * 90.0, 600.0 + a.sin() * 60.0, None)
            })
            .collect();
        stroke(self, &circle);
        self.set_tool(Tool::Highlighter);
        stroke(
            self,
            &[
                (260.0, 250.0, None),
                (500.0, 250.0, None),
                (820.0, 252.0, None),
            ],
        );
        eprintln!("kairo: draw demo done");
    }
}

fn save(texture: &gdk::Texture) -> Result<PathBuf, String> {
    let configured = Config::load().unwrap_or_default().draw.save_dir;
    let dir = if configured.is_empty() {
        glib::user_special_dir(glib::UserDirectory::Pictures)
            .unwrap_or_else(glib::home_dir)
            .join("Kairo")
    } else {
        PathBuf::from(configured)
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = glib::DateTime::now_local()
        .and_then(|t| t.format("%Y-%m-%d %H-%M-%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "annotation".to_owned());
    let mut path = dir.join(format!("Annotation {stamp}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("Annotation {stamp} ({n}).png"));
        n += 1;
    }
    texture.save_to_png(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// `~/Pictures/Kairo/x.png` rather than the full path.
fn short_path(path: &std::path::Path) -> String {
    let home = glib::home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
