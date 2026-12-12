//! The Notch's panel: opens under the top bar when the Notch (the GNOME
//! Shell extension's clock replacement) is clicked, with six small tools.

mod music;
mod notes;
mod player;
mod pomodoro;
mod speed;
mod system;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;

// File Kit is its own module; the Notch shows it as the last tab.
use crate::filekit;

/// The extension places the window by this title.
const TITLE: &str = "Kairo Notch";
const WINDOW_NAME: &str = "kairo-notch";

/// Name, title, the line beside the title, and icon.
const TABS: [(&str, &str, &str, &str); 6] = [
    ("notes", "Notes", "Notes and checklists", "kairo-notes"),
    ("pomodoro", "Focus", "Pomodoro timer", "kairo-timer"),
    ("music", "Music", "Now playing · My music", "kairo-music"),
    ("system", "System", "Performance · Network · Power", "kairo-activity"),
    ("speed", "Speed Test", "Your internet connection", "kairo-speed"),
    ("convert", "File Kit", "Convert, compress and combine files", "kairo-convert"),
];

thread_local! {
    /// When the panel last closed by losing focus, and its last tab.
    static CLOSED_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    static LAST_TAB: Cell<usize> = const { Cell::new(0) };
    /// A file chooser of ours is open: losing focus to it isn't leaving.
    static CHOOSING: Cell<bool> = const { Cell::new(false) };
    /// Pinned: stays open when you click elsewhere, until unpinned, closed
    /// with the button or Esc, or the Notch is clicked again.
    static PINNED: Cell<bool> = const { Cell::new(false) };
}

/// Keeps the panel open while a dialog of its own (a file chooser) has focus.
pub(crate) fn set_choosing(on: bool) {
    CHOOSING.set(on);
}

/// Opens the panel, or closes it if it's open: a click on the Notch toggles.
pub fn present(app: &adw::Application) {
    if let Some(window) = app.windows().into_iter().find(|w| w.widget_name() == WINDOW_NAME) {
        window.close();
        return;
    }
    // The click on the Notch that closed it (by taking focus) mustn't
    // open it again straight away.
    if CLOSED_AT.get().is_some_and(|at| at.elapsed() < Duration::from_millis(400)) {
        return;
    }

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(120)
        .vexpand(true)
        .build();
    stack.add_named(&notes::page(), Some("notes"));
    stack.add_named(&pomodoro::page(), Some("pomodoro"));
    stack.add_named(&music::page(app), Some("music"));
    stack.add_named(&system::page(), Some("system"));
    stack.add_named(&speed::page(), Some("speed"));
    stack.add_named(&filekit::page(), Some("convert"));

    // Development aid: open on a tab by name (Broadway previews can't click).
    #[cfg(debug_assertions)]
    if let Some(i) = std::env::var("KAIRO_NOTCH_TAB").ok().and_then(|t| TABS.iter().position(|(n, ..)| *n == t)) {
        LAST_TAB.set(i);
    }

    // Header: which tool, a line about it, the battery, close.
    let title = gtk::Label::builder().css_classes(["notch-title"]).build();
    let subtitle = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["notch-subtitle"])
        .build();
    let battery = gtk::Label::builder().css_classes(["notch-battery"]).build();
    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Close (Esc)")
        .valign(gtk::Align::Center)
        .css_classes(["notch-icon-button"])
        .build();
    let header = gtk::Box::builder().spacing(12).css_classes(["notch-header"]).build();
    let logo = gtk::Button::builder()
        .child(&gtk::Image::builder().icon_name(kairo_core::APP_ID).pixel_size(26).build())
        .tooltip_text("Open Kairo")
        .valign(gtk::Align::Center)
        .css_classes(["notch-icon-button"])
        .build();
    header.append(&logo);
    header.append(&title);
    header.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    header.append(&subtitle);
    header.append(&gtk::Box::builder().hexpand(true).build());
    header.append(&battery);
    let pin = gtk::ToggleButton::builder()
        .icon_name("view-pin-symbolic")
        .active(PINNED.get())
        .valign(gtk::Align::Center)
        .css_classes(["notch-icon-button"])
        .build();
    let tip = |pinned: bool| if pinned { "Unpin: close when I click elsewhere" } else { "Pin: stay open when I click elsewhere" };
    pin.set_tooltip_text(Some(tip(PINNED.get())));
    pin.connect_toggled(move |pin| {
        PINNED.set(pin.is_active());
        pin.set_tooltip_text(Some(tip(pin.is_active())));
    });
    header.append(&pin);
    header.append(&close);
    every(&header, Duration::from_secs(30), move || match kairo_notch::system::battery() {
        Some(b) => {
            battery.set_label(&format!("{:.0}%{}", b.percent, if b.charging { " ⚡" } else { "" }));
            battery.set_visible(true);
        }
        None => battery.set_visible(false),
    });

    // The dock: one icon per tool, a dot under the open one.
    let dock = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).css_classes(["notch-dock"]).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (i, (name, label, line, icon)) in TABS.into_iter().enumerate() {
        let image = gtk::Image::builder().icon_name(format!("{icon}-muted")).pixel_size(20).build();
        // The dot sits over the button's bottom edge, so it adds no height.
        let content = gtk::Overlay::builder().child(&image).build();
        content.add_overlay(&gtk::Box::builder().halign(gtk::Align::Center).valign(gtk::Align::End).css_classes(["notch-dot"]).build());
        let tab = gtk::ToggleButton::builder().child(&content).tooltip_text(label).css_classes(["notch-dock-item"]).build();
        match &first {
            Some(first) => tab.set_group(Some(first)),
            None => first = Some(tab.clone()),
        }
        let (stack, title, subtitle) = (stack.clone(), title.clone(), subtitle.clone());
        let show = move |tab: &gtk::ToggleButton| {
            let active = tab.is_active();
            image.set_icon_name(Some(&if active { icon.to_owned() } else { format!("{icon}-muted") }));
            if active {
                stack.set_visible_child_name(name);
                title.set_label(label);
                subtitle.set_label(line);
                LAST_TAB.set(i);
            }
        };
        if i == LAST_TAB.get() {
            tab.set_active(true);
        }
        show(&tab);
        tab.connect_toggled(show);
        dock.append(&tab);
    }

    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    content.append(&header);
    content.append(&stack);
    content.append(&dock);

    // Development aid: a tall window shows the whole File Kit page at once.
    #[cfg(debug_assertions)]
    let height = std::env::var("KAIRO_NOTCH_H").ok().and_then(|h| h.parse().ok()).unwrap_or(420);
    #[cfg(not(debug_assertions))]
    let height = 420;
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(TITLE)
        .default_width(780)
        .default_height(height)
        .resizable(false)
        .content(&content)
        .build();
    window.set_widget_name(WINDOW_NAME);
    window.add_css_class("notch-panel");
    crate::widgets::pointer_over_clickables(&window);
    let weak = window.downgrade();
    logo.connect_clicked(glib::clone!(
        #[weak]
        app,
        #[strong]
        weak,
        move |_| {
            crate::shell::present(&app);
            if let Some(w) = weak.upgrade() {
                w.close();
            }
        }
    ));
    close.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close();
        }
    });

    let keys = gtk::EventControllerKey::new();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(w) = weak.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    window.connect_is_active_notify(|window| {
        if !window.is_active() {
            close_when_left(window);
        }
    });
    window.present();
}

/// Closes the panel once focus has really gone elsewhere. A popup of its
/// own (a dropdown's list) takes focus too, so while one is open, or a
/// file chooser of ours is, it waits and looks again.
fn close_when_left(window: &adw::ApplicationWindow) {
    let weak = window.downgrade();
    glib::timeout_add_local(Duration::from_millis(150), move || {
        let Some(window) = weak.upgrade() else { return glib::ControlFlow::Break };
        if window.is_active() || PINNED.get() {
            return glib::ControlFlow::Break;
        }
        if CHOOSING.get() || has_open_popover(window.upcast_ref()) {
            return glib::ControlFlow::Continue;
        }
        CLOSED_AT.set(Some(Instant::now()));
        window.close();
        glib::ControlFlow::Break
    });
}

fn has_open_popover(widget: &gtk::Widget) -> bool {
    if widget.is::<gtk::Popover>() && widget.is_visible() {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if has_open_popover(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}

/// A page in two columns: a fixed-width left one and the rest.
fn columns(left_width: i32) -> (gtk::Box, gtk::Box, gtk::Box) {
    let left = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).build();
    // The clamp caps it: long names inside would otherwise widen it.
    let clamp = adw::Clamp::builder()
        .maximum_size(left_width)
        .tightening_threshold(left_width - 1)
        .width_request(left_width)
        .hexpand(false)
        .child(&left)
        .build();
    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).hexpand(true).build();
    let page = gtk::Box::builder().spacing(18).css_classes(["notch-page"]).build();
    page.append(&clamp);
    page.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    page.append(&right);
    (page, left, right)
}

/// A round icon button; `primary` is the big white one.
fn round(icon: &str, tooltip: &str, primary: bool) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .valign(gtk::Align::Center)
        .css_classes(["notch-round", if primary { "primary" } else { "secondary" }])
        .build()
}

/// The last minute or so of readings, each 0 to 1.
type History = Rc<RefCell<VecDeque<f64>>>;

fn push(history: &History, value: f64, capacity: usize) {
    let mut points = history.borrow_mut();
    points.push_back(value);
    while points.len() > capacity {
        points.pop_front();
    }
}

/// A line graph of `history`, newest on the right.
fn sparkline(history: &History, capacity: usize, height: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_height(height).hexpand(true).valign(gtk::Align::End).build();
    let history = history.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let points = history.borrow();
        if points.len() < 2 {
            return;
        }
        let (w, h) = (f64::from(w), f64::from(h));
        let step = w / (capacity.max(2) - 1) as f64;
        let x0 = w - step * (points.len() - 1) as f64;
        let y = |v: f64| h - 1.5 - v.clamp(0.0, 1.0) * (h - 3.0);
        for (i, v) in points.iter().enumerate() {
            cr.line_to(x0 + step * i as f64, y(*v));
        }
        cr.set_source_rgba(0.851, 0.871, 0.910, 0.85);
        cr.set_line_width(1.4);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let _ = cr.stroke();
    });
    area
}

/// Repeats `f` every `interval` for as long as `widget` exists.
fn every(widget: &impl IsA<gtk::Widget>, interval: Duration, f: impl Fn() + 'static) {
    let weak = widget.as_ref().downgrade();
    f();
    glib::timeout_add_local(interval, move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        f();
        glib::ControlFlow::Continue
    });
}

