//! File Kit's home: a left rail with a large drop area, and a right pane with
//! category tabs and a two-column grid of tool cards. Every operation is one
//! click away; no settings live here.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use super::{ops, FileKit};
use crate::color_picker::rounded_rect;

pub fn page(kit: &Rc<FileKit>) -> gtk::Widget {
    let page = gtk::Box::builder().css_classes(["filekit-home"]).build();
    page.append(&rail(kit));

    // The right side: three category tabs over a stack of tool grids.
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(120)
        .vexpand(true)
        .build();
    let tabs = gtk::Box::builder()
        .spacing(7)
        .homogeneous(true)
        .margin_top(10)
        .margin_bottom(8)
        .margin_start(13)
        .margin_end(13)
        .css_classes(["filekit-tabs"])
        .build();
    for category in ops::Category::ALL {
        tabs.append(&category_tab(category));
        stack.add_named(&category_page(kit, category), Some(category.name()));
    }
    let mut buttons = Vec::new();
    let mut child = tabs.first_child();
    while let Some(widget) = child {
        if let Ok(button) = widget.clone().downcast::<gtk::Button>() {
            buttons.push(button);
        }
        child = widget.next_sibling();
    }
    let all_tabs: Rc<Vec<gtk::Button>> = Rc::new(buttons);
    for (i, tab) in all_tabs.iter().enumerate() {
        let (stack_for_tab, all_tabs) = (stack.clone(), all_tabs.clone());
        tab.connect_clicked(move |_| {
            // One active tab at a time, and its page in the stack.
            for (j, other) in all_tabs.iter().enumerate() {
                if i == j {
                    other.add_css_class("active");
                } else {
                    other.remove_css_class("active");
                }
            }
            stack_for_tab.set_visible_child_name(ops::Category::ALL[i].name());
        });
    }
    all_tabs[0].add_css_class("active");

    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    right.append(&tabs);
    right.append(&stack);
    page.append(&right);

    // Ctrl+O on the home screen opens the same picker as the drop box.
    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(kit);
    keys.connect_key_pressed(move |_, key, _, state| {
        if key == gdk::Key::o && state.contains(gdk::ModifierType::CONTROL_MASK) {
            if let Some(kit) = weak.upgrade() {
                kit.choose();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    page.add_controller(keys);

    page.upcast()
}

/* ------------------------------------------------------------ category tab */

/// A pill with the category icon and name; the active one is outlined.
fn category_tab(category: ops::Category) -> gtk::Button {
    let content = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
    content.append(&gtk::Image::builder().icon_name(category.icon()).pixel_size(15).build());
    content.append(&gtk::Label::builder().label(category.label()).build());
    gtk::Button::builder().child(&content).css_classes(["filekit-tab"]).build()
}

/// A page: white heading, a tool-count pill, the tagline, and a 2-col grid.
fn category_page(kit: &Rc<FileKit>, category: ops::Category) -> gtk::Box {
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(0)
        .margin_bottom(10)
        .margin_start(13)
        .margin_end(13)
        .build();

    let head = gtk::Box::builder().spacing(10).build();
    head.append(&gtk::Label::builder().label(category.hero()).xalign(0.0).hexpand(true).css_classes(["filekit-hero"]).build());
    head.append(
        &gtk::Label::builder()
            .label(format!("{} tools", category.ops().len()))
            .css_classes(["filekit-count"])
            .build(),
    );
    page.append(&head);
    page.append(
        &gtk::Label::builder()
            .label(category.tagline())
            .xalign(0.0)
            .css_classes(["filekit-hero-sub"])
            .build(),
    );

    let grid = gtk::Grid::builder().column_spacing(7).row_spacing(7).margin_top(9).column_homogeneous(true).build();
    for (i, id) in category.ops().iter().enumerate() {
        let Some(spec) = ops::get(id) else { continue };
        grid.attach(&tool_card(kit, spec), (i % 2) as i32, (i / 2) as i32, 1, 1);
    }
    page.append(&gtk::ScrolledWindow::builder().child(&grid).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    page
}

/// One tool: an icon tile, its name and description, and a chevron.
fn tool_card(kit: &Rc<FileKit>, spec: &'static ops::Spec) -> gtk::Button {
    let card = gtk::Button::builder().css_classes(["filekit-tool"]).hexpand(true).build();

    let content = gtk::Box::builder().spacing(8).build();
    // Homogeneous, so the glyph gets the tile's whole CSS min-size and centers in it.
    let tile = gtk::Box::builder().homogeneous(true).css_classes(["filekit-tool-tile"]).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    tile.append(&gtk::Image::builder().icon_name(spec.icon).pixel_size(16).build());
    content.append(&tile);

    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
    text.append(&gtk::Label::builder().label(spec.label).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["filekit-tool-name"]).build());
    text.append(&gtk::Label::builder().label(description(spec.id)).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["filekit-tool-desc"]).build());
    content.append(&text);
    content.append(&gtk::Image::builder().icon_name("kairo-fk-next").pixel_size(14).css_classes(["filekit-tool-next"]).build());

    card.set_child(Some(&content));
    let kit = kit.clone();
    card.connect_clicked(move |_| kit.show(spec.id));
    card
}

/// The card descriptions, in the reference's voice.
fn description(id: &str) -> &'static str {
    match id {
        "merge-pdf" => "Combine multiple PDFs",
        "split-pdf" => "Split by pages or ranges",
        "compress-pdf" => "Reduce file size",
        "pdf-to-word" => "Convert to editable .docx",
        "pdf-to-images" => "Pages to JPG or PNG",
        "jpg-to-pdf" => "Convert images to PDF",
        "png-to-pdf" => "Convert PNG to PDF",
        "compress-image" => "Reduce file size",
        "resize-image" => "Change dimensions",
        "convert-image" => "JPG · PNG · WebP",
        "enhance-image" => "Sharpen and clean up",
        "upscale-image" => "2× or 4× larger",
        "remove-background" => "Transparent cut-out",
        "word-to-pdf" => "Convert .docx files",
        "excel-to-pdf" => "Convert spreadsheets",
        "ppt-to-pdf" => "Convert presentations",
        _ => "",
    }
}

/* --------------------------------------------------------------- left rail */

/// The rail: a tall drop area, top and bottom edges level with the right pane.
/// No brand here; the Notch header already names File Kit.
fn rail(kit: &Rc<FileKit>) -> gtk::Box {
    let rail = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(218)
        .css_classes(["filekit-rail"])
        .build();
    rail.append(&drop_area(kit));
    rail
}

/// The dashed drop area. It's one button, so a click anywhere — including the
/// "Open File Manager" affordance — opens the picker. It also accepts drops.
fn drop_area(kit: &Rc<FileKit>) -> gtk::Button {
    let button = gtk::Button::builder()
        .vexpand(true)
        .hexpand(true)
        .margin_bottom(10)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["filekit-drop"])
        .build();

    let overlay = gtk::Overlay::builder().build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(9)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .build();
    content.append(&drop_art());
    content.append(&gtk::Label::builder().label("Drop files here").css_classes(["filekit-drop-title"]).build());
    content.append(&gtk::Label::builder().label("or select from your computer").css_classes(["filekit-drop-sub"]).build());

    // A button drawn inside a button isn't allowed, so this is a styled box.
    let picker = gtk::Box::builder().spacing(9).css_classes(["filekit-picker"]).build();
    picker.append(&gtk::Image::builder().icon_name("folder-open-symbolic").pixel_size(16).build());
    picker.append(&gtk::Label::builder().label("Open File Manager").xalign(0.0).hexpand(true).css_classes(["filekit-picker-label"]).build());
    picker.append(&gtk::Label::builder().label("Ctrl + O").css_classes(["filekit-picker-key"]).build());
    content.append(&picker);
    overlay.set_child(Some(&content));

    let wave = gtk::DrawingArea::builder().hexpand(true).valign(gtk::Align::End).content_height(52).build();
    wave.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.move_to(0.0, h);
        cr.line_to(0.0, h * 0.62);
        cr.curve_to(w * 0.22, h * 0.18, w * 0.40, h * 0.96, w * 0.68, h * 0.52);
        cr.curve_to(w * 0.84, h * 0.28, w * 0.93, h * 0.70, w, h * 0.42);
        cr.line_to(w, h);
        cr.close_path();
        let gradient = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
        gradient.add_color_stop_rgba(0.0, 0.31, 0.20, 0.59, 0.55);
        gradient.add_color_stop_rgba(1.0, 0.16, 0.12, 0.35, 0.85);
        if cr.set_source(&gradient).is_ok() {
            let _ = cr.fill();
        }
    });
    overlay.add_overlay(&wave);
    button.set_child(Some(&overlay));

    let weak = Rc::downgrade(kit);
    button.connect_clicked(move |_| {
        if let Some(kit) = weak.upgrade() {
            kit.choose();
        }
    });
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(kit);
    drop.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else { return false };
        let paths: Vec<_> = files.files().iter().filter_map(|f| f.path()).collect();
        if let Some(kit) = weak.upgrade() {
            kit.open_with(paths);
        }
        true
    });
    button.add_controller(drop);
    button
}

/// The folder-with-an-up-arrow illustration at the heart of the drop area.
fn drop_art() -> gtk::Widget {
    let area = gtk::DrawingArea::builder().content_width(96).content_height(78).halign(gtk::Align::Center).build();
    area.set_draw_func(move |_, cr, _, _| {
        // Two darker folders behind, for depth.
        rounded_rect(cr, 30.0, 8.0, 48.0, 44.0, 9.0);
        cr.set_source_rgba(0.31, 0.23, 0.51, 0.45);
        let _ = cr.fill();
        rounded_rect(cr, 20.0, 16.0, 52.0, 44.0, 9.0);
        cr.set_source_rgba(0.36, 0.26, 0.58, 0.7);
        let _ = cr.fill();

        // The front folder: tab, then body, filled with a violet gradient.
        let gradient = gtk::cairo::LinearGradient::new(0.0, 18.0, 0.0, 70.0);
        gradient.add_color_stop_rgb(0.0, 0.66, 0.50, 0.95);
        gradient.add_color_stop_rgb(1.0, 0.42, 0.30, 0.72);
        rounded_rect(cr, 21.0, 20.0, 26.0, 14.0, 5.0);
        let _ = cr.set_source(&gradient);
        let _ = cr.fill();
        rounded_rect(cr, 15.0, 28.0, 58.0, 42.0, 8.0);
        let _ = cr.set_source(&gradient);
        let _ = cr.fill();

        // The arrow.
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.set_line_width(2.6);
        cr.move_to(44.0, 60.0);
        cr.line_to(44.0, 39.0);
        cr.move_to(36.0, 47.0);
        cr.line_to(44.0, 39.0);
        cr.line_to(52.0, 47.0);
        let _ = cr.stroke();
    });
    area.upcast()
}
