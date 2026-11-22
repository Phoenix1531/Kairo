//! About: identity plus what this desktop supports (the GUI `kairo doctor`).

use std::rc::Rc;

use adw::prelude::*;
use kairo_core::Capability;

use crate::shell::Shell;
use crate::widgets;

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
            "Version {} · Powerful utilities. Zero compromise.",
            env!("CARGO_PKG_VERSION")
        ),
        &["page-subtitle"],
    );
    tagline.set_xalign(0.5);
    body.append(&tagline);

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
