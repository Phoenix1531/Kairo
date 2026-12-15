//! Home: hero, quick actions and the utility cards.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use kairo_core::UtilityId;

use crate::catalog;
use crate::shell::Shell;
use crate::widgets;

pub fn page(shell: &Rc<Shell>) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(1120);
    body.append(&hero("The Linux power toolkit. A lightweight companion that helps you do more.", None));

    body.append(&widgets::label("Quick Actions", &["page-heading"]));
    body.append(&quick_actions(shell));

    body.append(&utilities_heading());
    body.append(&utility_cards(shell));
    scroller
}

/// "Your Utilities" with the "All utilities" switch at the row's far right.
fn utilities_heading() -> gtk::Box {
    let switch = gtk::Switch::builder()
        .action_name("win.enable-all")
        .valign(gtk::Align::Center)
        .tooltip_text(
            "Enable or disable all utilities at once. You can still turn individual utilities on or off below.",
        )
        .build();
    switch.update_property(&[gtk::accessible::Property::Label("Enable all utilities")]);
    let row = gtk::Box::builder().spacing(12).css_classes(["page-heading"]).build();
    let title = widgets::label("Your Utilities", &[]);
    title.set_hexpand(true);
    title.set_xalign(0.0);
    row.append(&title);
    row.append(&switch);
    row
}

/// The banner with the logo and title; About shares it, adding the version.
pub(crate) fn hero(tagline: &str, footnote: Option<&str>) -> gtk::Overlay {
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .can_shrink(true)
        .height_request(150)
        .build();
    picture.set_resource(Some("/dev/kairo/Kairo/banner.svg"));

    let titles = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .spacing(2)
        .build();
    titles.append(&widgets::label("Kairo", &["hero-title"]));
    // Wraps short of the banner's art, which fills the right half.
    let tagline = widgets::label(tagline, &["hero-tagline"]);
    tagline.set_wrap(true);
    tagline.set_max_width_chars(36);
    titles.append(&tagline);
    if let Some(footnote) = footnote {
        titles.append(&widgets::label(footnote, &["about-version"]));
    }

    let content = gtk::Box::builder()
        .spacing(18)
        .margin_start(28)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .build();
    content.append(&widgets::icon(kairo_core::APP_ID, 72));
    content.append(&titles);

    let hero = gtk::Overlay::builder()
        .child(&picture)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["hero"])
        .build();
    hero.add_overlay(&content);
    hero
}

fn card_grid(max_per_line: u32) -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .homogeneous(true)
        .selection_mode(gtk::SelectionMode::None)
        .activate_on_single_click(true)
        .min_children_per_line(1)
        .max_children_per_line(max_per_line)
        .column_spacing(14)
        .row_spacing(14)
        .css_classes(["card-grid"])
        .build()
}

/// Buttons in a reflowing grid: four across at the default window size,
/// wrapping instead of forcing a wide minimum window.
fn quick_actions(shell: &Rc<Shell>) -> gtk::FlowBox {
    let grid = card_grid(4);
    // Only the high-value utilities get a big launch button; the full
    // list stays available in the cards below.
    const QUICK: [UtilityId; 4] = [UtilityId::Notch, UtilityId::AppManager, UtilityId::ScreenTime, UtilityId::PowerRename];
    for id in QUICK {
        let title = widgets::label(id.display_name(), &["card-title"]);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        // The flow box packs by natural width; keep it modest.
        title.set_max_width_chars(16);
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        text.append(&title);
        let chip = shell.shortcut_label(id);
        chip.set_halign(gtk::Align::Start);
        text.append(&chip);

        let content = gtk::Box::builder().spacing(14).build();
        content.append(&widgets::icon_tile(catalog::icon(id), false));
        content.append(&text);
        let button = gtk::Button::builder()
            .child(&content)
            .css_classes(["kairo-card", "quick-action"])
            .tooltip_text(format!("Run {}", id.display_name()))
            .build();
        let weak = shell.weak();
        button.connect_clicked(move |_| {
            if let Some(shell) = weak.upgrade() {
                shell.trigger(id);
            }
        });
        grid.append(&button);
        // The button takes focus itself; the wrapping child shouldn't.
        if let Some(child) = button.parent() {
            child.set_focusable(false);
        }
    }
    grid
}

fn utility_cards(shell: &Rc<Shell>) -> gtk::FlowBox {
    let grid = card_grid(2);
    let shown: Vec<UtilityId> = UtilityId::ALL.into_iter().filter(|id| !id.is_shelved()).collect();
    for &id in &shown {
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        text.append(&widgets::label(id.display_name(), &["card-title"]));
        let body = widgets::wrapping_label(id.description(), &["card-body"]);
        body.set_max_width_chars(24);
        text.append(&body);

        let switch = gtk::Switch::builder()
            .action_name(format!("win.enable-{id}"))
            .valign(gtk::Align::Center)
            .build();
        switch.update_property(&[gtk::accessible::Property::Label(&format!(
            "Enable {}",
            id.display_name()
        ))]);

        let card = gtk::Box::builder()
            .spacing(16)
            .width_request(300)
            .css_classes(["kairo-card"])
            .build();
        card.append(&widgets::icon_tile(catalog::icon(id), true));
        card.append(&text);
        card.append(&switch);

        let set_dimmed = glib::clone!(
            #[weak]
            card,
            move |enabled: bool| {
                if enabled {
                    card.remove_css_class("disabled-utility");
                } else {
                    card.add_css_class("disabled-utility");
                }
            }
        );
        set_dimmed(shell.is_enabled(id));
        shell.enable_action(id).connect_state_notify(move |action| {
            set_dimmed(action.state().and_then(|s| s.get()).unwrap_or(true));
        });
        grid.append(&card);
    }
    let weak = shell.weak();
    grid.connect_child_activated(move |_, child| {
        if let Some(shell) = weak.upgrade() {
            if let Some(&id) = shown.get(child.index() as usize) {
                shell.open_detail(id);
            }
        }
    });
    grid
}
