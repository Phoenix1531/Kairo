//! About: identity plus what this desktop supports (the GUI `kairo doctor`).

use std::rc::Rc;

use adw::prelude::*;
use kairo_core::Capability;

use crate::shell::Shell;
use crate::widgets;

/// A paragraph of the About story; `<i>` marks the Greek words.
fn story(markup: &str) -> gtk::Label {
    let label = widgets::label(markup, &["story-text"]);
    label.set_use_markup(true);
    label.set_wrap(true);
    label
}

pub fn page(shell: &Rc<Shell>) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(820);

    let logo = widgets::icon(kairo_core::APP_ID, 112);
    logo.add_css_class("about-logo");
    body.append(&logo);
    let title = widgets::label("Kairo", &["hero-title"]);
    title.set_xalign(0.5);
    body.append(&title);
    let tagline = widgets::label(
        &format!(
            "The Linux power toolkit · Version {}",
            env!("CARGO_PKG_VERSION")
        ),
        &["page-subtitle"],
    );
    tagline.set_xalign(0.5);
    body.append(&tagline);

    body.append(&widgets::label("Why “Kairo”", &["page-heading"]));
    body.append(&story(
        "The ancient Greeks had two words for time. <i>Chronos</i> is the clock \
         ticking. <i>Kairos</i> is the right moment: the instant when acting makes \
         all the difference. Kairo is named after the second one.",
    ));
    body.append(&story(
        "Linux gives you a great desktop, but the small jobs you do every day, like \
         grabbing a color, finding something you copied an hour ago or reading text \
         off the screen, are scattered across apps or missing entirely. Kairo gathers \
         them into one light companion that waits quietly, then hands you the right \
         tool the moment you reach for it.",
    ));

    body.append(&widgets::label("The Logo Tells the Same Story", &["page-heading"]));
    let logo_story = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    for (step, (title, text)) in [
        ("One sheet of paper", "Origami starts from a single sheet. Kairo is one app, folded into many useful tools."),
        ("Folded into a bird", "A bird is light and quick, and that is how Kairo should feel: small, fast and never in your way."),
        ("Inside an orbit", "The tools circle together as one system. The ring stays open, so nothing boxes you in."),
        ("Flying toward a spark", "The spark is kairos itself: the right moment, with the right tool there to meet it."),
    ]
    .into_iter()
    .enumerate()
    {
        let row = adw::ActionRow::builder().title(title).subtitle(text).build();
        row.add_prefix(&widgets::label(&(step + 1).to_string(), &["story-step"]));
        logo_story.append(&row);
    }
    body.append(&logo_story);
    let motto = widgets::label("One app. Many tools. Always the right moment.", &["story-motto"]);
    motto.set_xalign(0.5);
    body.append(&motto);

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
    body.append(&group);
    scroller
}
