//! About: what Kairo is, where the name comes from, what the logo means,
//! and what this desktop can run (the GUI `kairo doctor`).

use std::rc::Rc;

use adw::prelude::*;
use kairo_core::Capability;

use crate::shell::Shell;
use crate::widgets;

pub fn page(shell: &Rc<Shell>) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(900);

    body.append(&hero());
    body.append(&stories());
    body.append(&motto());
    body.append(&this_desktop(shell));
    scroller
}

/// The banner, the logo and the one-line promise.
fn hero() -> gtk::Overlay {
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .can_shrink(true)
        .height_request(132)
        .build();
    picture.set_resource(Some("/dev/kairo/Kairo/banner.svg"));

    let titles = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(3)
        .valign(gtk::Align::Center)
        .build();
    titles.append(&widgets::label("Kairo", &["about-title"]));
    let tagline = widgets::label(
        "The Linux power toolkit — 16 small tools that wait quietly until you need them.",
        &["about-tagline"],
    );
    tagline.set_wrap(true);
    tagline.set_max_width_chars(44);
    titles.append(&tagline);
    titles.append(
        &widgets::label(
            &format!("Version {}", env!("CARGO_PKG_VERSION")),
            &["about-version"],
        ),
    );

    // The mark sits on a soft tile: the banner's own art is dark on the
    // left, and a pale bird would vanish into it.
    let tile = gtk::Box::builder().css_classes(["about-mark"]).valign(gtk::Align::Center).build();
    tile.append(&widgets::icon(kairo_core::APP_ID, 72));

    let content = gtk::Box::builder()
        .spacing(18)
        .margin_start(24)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .build();
    content.append(&tile);
    content.append(&titles);

    let hero = gtk::Overlay::builder()
        .child(&picture)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["hero"])
        .build();
    hero.add_overlay(&content);
    hero
}

/// Two cards side by side: the name, and the logo. They're the same height,
/// so the page reads as one band rather than two ragged blocks.
fn stories() -> gtk::Box {
    let row = gtk::Box::builder().spacing(16).homogeneous(true).build();
    row.append(&name_card());
    row.append(&logo_card());
    row
}

/// "Chronos vs. Kairos", and why the app exists.
fn name_card() -> gtk::Box {
    let card = card();
    card.append(&card_heading("The Name"));
    card.append(&paragraph(
        "Greek had two words for time. <i>Chronos</i> is the clock ticking. <i>Kairos</i> is the right moment — the instant when acting makes all the difference.",
    ));
    card.append(&paragraph(
        "Kairo is named after the second one. Linux already gives you a great desktop; what it scatters are the small everyday jobs. Kairo gathers them into one companion that hands you the right tool the moment you reach for it.",
    ));
    card
}

/// The origami bird, told in three lines.
fn logo_card() -> gtk::Box {
    let card = card();
    card.append(&card_heading("The Logo"));
    for (title, text) in [
        ("One sheet, many tools", "Origami starts from a single sheet. Kairo is one app, folded into 16 tools."),
        ("A bird in an open orbit", "The tools circle together as one system. The ring stays open, so nothing boxes you in."),
        ("A spark ahead", "The spark is kairos itself: the right tool, waiting for the right moment."),
    ] {
        let row = gtk::Box::builder().spacing(10).css_classes(["story-item"]).build();
        let dot = gtk::Box::builder().css_classes(["story-dot"]).valign(gtk::Align::Start).build();
        let text_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).hexpand(true).build();
        text_box.append(&widgets::label(title, &["story-item-title"]));
        text_box.append(&widgets::label(text, &["story-item-text"]));
        row.append(&dot);
        row.append(&text_box);
        card.append(&row);
    }
    card
}

/// A titled card with a soft border.
fn card() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(9)
        .valign(gtk::Align::Fill)
        .hexpand(true)
        .css_classes(["about-card"])
        .build()
}

fn card_heading(text: &str) -> gtk::Label {
    let label = widgets::label(text, &["about-card-title"]);
    label.set_xalign(0.0);
    label
}

/// A paragraph of prose, with `<i>` for emphasis.
fn paragraph(markup: &str) -> gtk::Label {
    let label = widgets::label(markup, &["story-text"]);
    label.set_use_markup(true);
    label.set_wrap(true);
    label
}

/// The promise, in one line.
fn motto() -> gtk::Label {
    let motto = widgets::label("One app. Many tools. Always the right moment.", &["story-motto"]);
    motto.set_xalign(0.5);
    motto
}

/// What this desktop can actually run.
fn this_desktop(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("This Desktop")
        .description("What Kairo can use here. Run `kairo doctor` for a text report.")
        .build();
    group.add(
        &adw::ActionRow::builder()
            .title("Session")
            .subtitle(format!(
                "{} on {} ({})",
                shell.session.compositor, shell.session.kind, shell.session.desktop
            ))
            .build(),
    );
    let rows: Vec<_> = Capability::ALL
        .into_iter()
        .map(|cap| {
            let row = adw::ActionRow::builder()
                .title(cap.display_name())
                .subtitle("Checking…")
                .use_markup(false)
                .build();
            let status = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.add_suffix(&status);
            group.add(&row);
            (cap, row, status)
        })
        .collect();
    let session = shell.session.clone();
    shell.with_portals(move |portals| {
        for (cap, row, status) in rows {
            let support = session.support(cap, &portals);
            row.set_subtitle(&widgets::support_detail(support));
            status.append(&widgets::support_status(support));
        }
    });
    group
}
