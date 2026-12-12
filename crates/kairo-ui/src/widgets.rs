//! Small building blocks shared by the pages.

use adw::prelude::*;
use kairo_platform::Support;

pub fn icon(name: &str, size: i32) -> gtk::Image {
    let image = gtk::Image::from_icon_name(name);
    image.set_pixel_size(size);
    image
}

/// An icon on the soft Iris tile used by cards and rows.
pub fn icon_tile(name: &str, large: bool) -> gtk::Box {
    let tile = gtk::Box::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(if large {
            vec!["icon-tile", "large"]
        } else {
            vec!["icon-tile"]
        })
        .build();
    let image = icon(name, if large { 30 } else { 24 });
    // Fill the tile without expanding: hexpand would propagate to the tile
    // and make it swallow the card's free space.
    image.set_size_request(if large { 56 } else { 44 }, if large { 56 } else { 44 });
    tile.append(&image);
    tile
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(classes.to_vec())
        .build()
}

pub fn wrapping_label(text: &str, classes: &[&str]) -> gtk::Label {
    let label = label(text, classes);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    // Caps the natural width; otherwise homogeneous grids size every card to
    // the longest unwrapped sentence and drop to one column.
    label.set_max_width_chars(40);
    label
}

pub fn shortcut_chip(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .halign(gtk::Align::Start)
        .css_classes(["shortcut-chip"])
        .build()
}

/// Vertical page body inside a scroller, centred with a maximum width.
pub fn page_body(max_width: i32) -> (gtk::ScrolledWindow, gtk::Box) {
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(20)
        .margin_bottom(28)
        .margin_start(28)
        .margin_end(28)
        .build();
    let clamp = adw::Clamp::builder()
        .maximum_size(max_width)
        // Must stay below maximum_size; equal values degenerate the easing.
        .tightening_threshold(max_width * 3 / 4)
        .child(&body)
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .child(&clamp)
        .build();
    (scroller, body)
}

/// The sidebar's navigation list.
pub fn nav_list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["navigation-sidebar", "kairo-nav"])
        .build()
}

pub fn nav_row(icon_name: &str, text: &str) -> gtk::ListBoxRow {
    let content = gtk::Box::builder().spacing(12).build();
    content.append(&icon(icon_name, 20));
    content.append(&label(text, &[]));
    gtk::ListBoxRow::builder().child(&content).build()
}

/// A row-suffix label summarising how a capability is provided.
pub fn support_status(support: Support) -> gtk::Label {
    let (text, class) = match support {
        Support::Native(_) => ("Available", "status-good"),
        Support::Extension(_) => ("Needs extension", "status-limited"),
        Support::Fallback(_) => ("Limited", "status-limited"),
        Support::Unsupported(_) => ("Unavailable", "status-bad"),
    };
    gtk::Label::builder()
        .label(text)
        .valign(gtk::Align::Center)
        .css_classes([class])
        .build()
}

pub fn support_detail(support: Support) -> String {
    match support {
        Support::Native(how) => format!("Provided by {how}"),
        Support::Extension(what) => format!("Requires the {what}"),
        Support::Fallback(how) => format!("Works with a workaround: {how}"),
        Support::Unsupported(why) => format!("Not possible here: {why}"),
    }
}

/// Makes `window` a popup: it closes when another window takes focus, so the
/// shortcut always brings it back on top instead of it sinking behind.
pub fn close_on_focus_loss(window: &impl IsA<gtk::Window>) {
    window.connect_is_active_notify(|window| {
        if !window.is_active() {
            window.close();
        }
    });
}

/// Shows the hand cursor over anything clickable in `window`, including
/// widgets added later (GTK's CSS has no `cursor`).
pub fn pointer_over_clickables(window: &impl IsA<gtk::Window>) {
    let motion = gtk::EventControllerMotion::new();
    let weak = window.upcast_ref::<gtk::Window>().downgrade();
    motion.connect_motion(move |_, x, y| {
        let Some(window) = weak.upgrade() else { return };
        let mut widget = window.pick(x, y, gtk::PickFlags::DEFAULT);
        let mut clickable = false;
        while let Some(w) = widget {
            let hit = w.is::<gtk::Button>()
                || w.is::<gtk::Switch>()
                || w.is::<gtk::CheckButton>()
                || w.is::<gtk::DropDown>()
                || w.downcast_ref::<gtk::ListBoxRow>().is_some_and(|r| r.is_activatable())
                || w.is::<gtk::FlowBoxChild>();
            if hit {
                clickable = w.is_sensitive();
                break;
            }
            widget = w.parent();
        }
        window.set_cursor_from_name(clickable.then_some("pointer"));
    });
    window.upcast_ref::<gtk::Window>().add_controller(motion);
}
