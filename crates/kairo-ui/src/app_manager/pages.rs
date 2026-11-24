//! The App Manager's detail pages: an app, a leftover, a developer tool,
//! a packaging system's runtimes.

use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use kairo_apps::{App, Command, Kind, Leftover, Location, Origin, Reason, Removal, Runtimes, Source, Tool};

use super::{Item, Manager, ago, app_icon, format_size, recently, runtimes_title};
use crate::widgets;

/// `item`'s page title and content, or `None` if it's gone from the scan.
pub(super) fn content(m: &Rc<Manager>, item: &Item) -> Option<(String, gtk::ScrolledWindow)> {
    let scan = m.scan.borrow();
    let scan = scan.as_ref()?;
    let (title, body) = match item {
        Item::App(key) => {
            let app = scan.apps.iter().find(|a| a.key == *key)?;
            (app.name.clone(), app_page(m, app))
        }
        Item::Leftover(key) => {
            let leftover = scan.leftovers.iter().find(|l| l.key == *key)?;
            (leftover.title.clone(), leftover_page(m, leftover))
        }
        Item::Tool(name) => {
            let tool = scan.tools.iter().find(|t| t.name == *name)?;
            (tool.name.clone(), tool_page(m, tool))
        }
        Item::Runtimes(source) => {
            let runtimes = scan.runtimes.iter().find(|r| r.source == *source)?;
            (runtimes_title(*source), runtimes_page(m, runtimes))
        }
    };
    Some((title, body))
}

/// A leftover's one-line reason; `place` is where its first file is.
pub(super) fn reason_summary(leftover: &Leftover, place: &str) -> String {
    match &leftover.reason {
        Reason::RemovedPackage { .. } if leftover.key == "apt:~c" => "System settings of removed apt packages".to_owned(),
        Reason::RemovedPackage { package } => format!("Settings of the removed apt package {package}"),
        Reason::RemovedSnap { .. } => "Data of a removed snap".to_owned(),
        Reason::RemovedFlatpak { .. } => "Data of a removed Flatpak".to_owned(),
        Reason::BrokenLauncher { .. } => "Menu entry for a program that's gone".to_owned(),
        Reason::OldSnapRevisions => "Kept by snapd to roll back an update".to_owned(),
        Reason::UnusedPackages { .. } => "Installed for other packages, needed by nothing now".to_owned(),
        Reason::Unrecognised => format!("{place} · changed {}", ago(leftover.modified())),
    }
}

fn app_page(m: &Rc<Manager>, app: &App) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(760);
    let mut facts = vec![app.source.label().to_owned()];
    if let Some(version) = app.version.as_deref().filter(|v| !v.is_empty()) {
        facts.push(format!("version {version}"));
    }
    facts.push(
        match app.origin {
            Origin::System => "part of the system",
            Origin::Preinstalled => "came with the system",
            Origin::User => "installed by you",
        }
        .to_owned(),
    );
    body.append(&header(app_icon(app.icon.as_deref(), 48), &app.name, &facts.join(" · ")));
    body.append(&size_summary(app));

    // Program: what the package manager installed.
    let program = adw::PreferencesGroup::builder().title("Program").build();
    if app.source == Source::Apt {
        let row = adw::ActionRow::builder()
            .title(format!("{} apt package{}", app.packages.len(), if app.packages.len() == 1 { "" } else { "s" }))
            .subtitle(app.packages.join(", "))
            .subtitle_lines(3)
            .use_markup(false)
            .build();
        row.add_suffix(&size_label(app.program_bytes));
        program.add(&row);
    }
    for location in app.locations.iter().filter(|l| matches!(l.kind, Kind::Program | Kind::Launcher)) {
        program.add(&location_row(m, location, false, None, None));
    }
    removal(m, app, &program);
    body.append(&program);

    // Settings and data: what it keeps in the home folder.
    let data: Vec<&Location> = app.data().collect();
    let group = adw::PreferencesGroup::builder()
        .title("Settings and data")
        .description(if data.is_empty() {
            "No folders in your home folder are this app's by name."
        } else {
            "Found by name in your home folder. Caches can always go; settings and data hold the app's \
             accounts and preferences."
        })
        .build();
    // Caches are always safe to clear; settings and data (a browser's
    // profile, say) go one deliberate folder at a time.
    let caches: Vec<PathBuf> =
        data.iter().filter(|l| l.trashable && l.kind == Kind::Cache).map(|l| l.path.clone()).collect();
    if !caches.is_empty() {
        let button = gtk::Button::builder().label("Clear Cache").valign(gtk::Align::Center).build();
        let (weak, what) = (Rc::downgrade(m), format!("{}’s cache", app.name));
        let note = format!("{} downloads or rebuilds what it needs again.", app.name);
        let key = app.key.clone();
        button.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.trash(&what, caches.clone(), Some(&note), Some(&key));
            }
        });
        group.set_header_suffix(Some(&button));
    }
    for location in data {
        group.add(&location_row(m, location, true, Some(&app.name), Some(&app.key)));
    }
    body.append(&group);
    scroller
}

/// How the app is removed, at the end of its Program group.
fn removal(m: &Rc<Manager>, app: &App, group: &adw::PreferencesGroup) {
    match &app.removal {
        Removal::Command { command, also_removes } => {
            let manager = match app.source {
                Source::Apt => "apt",
                Source::Snap => "snap",
                _ => "Flatpak",
            };
            let mut text = format!(
                "Kairo runs {manager}'s own removal after showing exactly what goes, behind one \
                 password prompt. Or copy the command into a terminal."
            );
            if app.source == Source::Snap {
                text.push_str(" It also removes the snap's data in ~/snap.");
            }
            group.add(&note(&text, None));
            if !also_removes.is_empty() {
                group.add(&note(
                    &format!(
                        "This also removes {} package{} that need it: {}.",
                        also_removes.len(),
                        if also_removes.len() == 1 { "" } else { "s" },
                        also_removes.join(", ")
                    ),
                    Some("status-limited"),
                ));
            }
            group.add(&command_row(m, command, &app.name, Some(&app.key)));
        }
        Removal::Trash => {
            group.add(&note("It lives in your home folder, so moving it to the Trash removes it.", None));
            let paths: Vec<PathBuf> = app.locations.iter().filter(|l| l.trashable).map(|l| l.path.clone()).collect();
            let button = trash_button(&format!("Remove {}", app.name));
            button.set_halign(gtk::Align::Start);
            button.set_margin_top(6);
            let (weak, what) = (Rc::downgrade(m), format!("{}, its menu entry and its data", app.name));
            let key = app.key.clone();
            button.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.trash(&what, paths.clone(), None, Some(&key));
                }
            });
            group.add(&button);
        }
        Removal::Protected { reason } => {
            group.add(&note(
                &format!("{reason}. Removing it could break the desktop, so Kairo doesn't offer it."),
                None,
            ));
        }
        Removal::Unknown => {
            group.add(&note(
                "Kairo can't tell how this was installed. Remove it the way you installed it.",
                None,
            ));
        }
    }
}

fn leftover_page(m: &Rc<Manager>, leftover: &Leftover) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(760);
    let ignored = m.ignored.borrow().contains(&leftover.key);
    let place = m.display_path(leftover.locations.first().map_or(std::path::Path::new(""), |l| l.path.as_path()));
    body.append(&header(widgets::icon("kairo-files", 48), &leftover.title, &reason_summary(leftover, &place)));

    let explanation = match &leftover.reason {
        Reason::RemovedPackage { package } if leftover.key == "apt:~c" => format!(
            "apt removed these packages without purging them, so their system settings stayed: {package}."
        ),
        Reason::RemovedPackage { package } => format!(
            "apt removed {package} without purging it: its system settings and these folders in your \
             home folder stayed."
        ),
        Reason::RemovedSnap { name } => format!("The snap “{name}” is no longer installed; its data stayed."),
        Reason::RemovedFlatpak { id } => format!("The Flatpak “{id}” is no longer installed; its data stayed."),
        Reason::BrokenLauncher { program } => {
            format!("This menu entry starts “{program}”, which no longer exists.")
        }
        Reason::OldSnapRevisions => "After each update snapd keeps the previous revision of a snap, to roll \
            back to. Removing them frees the space; the versions in use stay."
            .to_owned(),
        Reason::UnusedPackages { packages } => format!(
            "apt installed these for packages that are gone, and nothing needs them now: {}. \
             apt works out the list itself (autoremove).",
            packages.join(", ")
        ),
        Reason::Unrecognised => "No installed app matches this folder's name. It may belong to an app you \
            removed, or to something Kairo can't see, such as a command-line tool installed by a script. \
            Look inside before removing it."
            .to_owned(),
    };
    body.append(&widgets::wrapping_label(&explanation, &["page-subtitle"]));
    if !leftover.reason.is_certain() && recently(leftover.modified()) {
        body.append(&widgets::wrapping_label(
            &format!("Something changed it {}, so it may still be in use.", ago(leftover.modified())),
            &["status-limited"],
        ));
    }

    let group = adw::PreferencesGroup::builder().title("Files").build();
    let trashable: Vec<PathBuf> = leftover.locations.iter().filter(|l| l.trashable).map(|l| l.path.clone()).collect();
    let single = leftover.locations.len() == 1;
    if !trashable.is_empty() {
        let button = trash_button(if single { "Move to Trash" } else { "Move All to Trash" });
        // A guess doesn't get the red button.
        if !leftover.reason.is_certain() {
            button.remove_css_class("destructive-action");
        }
        let (weak, what) = (Rc::downgrade(m), format!("“{}”", leftover.title));
        button.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.trash(&what, trashable.clone(), None, None);
            }
        });
        group.set_header_suffix(Some(&button));
    }
    for location in &leftover.locations {
        group.add(&location_row(m, location, !single, None, None));
    }
    // Unused packages have no files to list.
    if !leftover.locations.is_empty() {
        body.append(&group);
    }

    if let Some(command) = &leftover.command {
        let group = adw::PreferencesGroup::builder()
            .title("Remove")
            .description("Outside your home folder, so it needs your password.")
            .build();
        group.add(&command_row(m, command, &leftover.title, None));
        body.append(&group);
    }

    if !leftover.reason.is_certain() || ignored {
        let button = gtk::Button::builder()
            .label(if ignored { "Show as a Leftover Again" } else { "Not a Leftover" })
            .halign(gtk::Align::Start)
            .tooltip_text("Kairo remembers this for future scans")
            .build();
        let (weak, key) = (Rc::downgrade(m), leftover.key.clone());
        button.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.set_ignored(&key, !ignored);
            }
        });
        body.append(&button);
    }
    scroller
}

fn tool_page(m: &Rc<Manager>, tool: &Tool) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(760);
    body.append(&header(
        widgets::icon("kairo-terminal", 48),
        &tool.name,
        &format!("Developer tool · {}", format_size(tool.bytes())),
    ));
    body.append(&widgets::wrapping_label(
        "Installed into your home folder by its own installer, so no package manager knows about it. \
         Kairo never lists it as a leftover. Its caches can go; the rest is the tool itself.",
        &["page-subtitle"],
    ));
    let group = adw::PreferencesGroup::builder().title("Folders").build();
    for location in &tool.locations {
        // Only caches: the rest would break the tool.
        group.add(&location_row(m, location, location.kind == Kind::Cache, Some(&tool.name), None));
    }
    body.append(&group);
    if let Some(cleanup) = &tool.cleanup {
        let group = adw::PreferencesGroup::builder()
            .title("Clean up")
            .description("Its own command clears what it can download again:")
            .build();
        group.add(&copy_row(m, cleanup));
        body.append(&group);
    }
    scroller
}

fn runtimes_page(m: &Rc<Manager>, runtimes: &Runtimes) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(760);
    body.append(&header(
        widgets::icon("kairo-system", 48),
        &runtimes_title(runtimes.source),
        &format!("{} runtimes · {}", runtimes.count, format_size(runtimes.bytes)),
    ));
    let what = match runtimes.source {
        Source::Snap => "Bases and platform snaps (GNOME, themes, graphics drivers) that snap apps run on. Several apps share each one.",
        _ => "Platforms and extensions that Flatpak apps run on. Several apps share each one.",
    };
    body.append(&widgets::wrapping_label(what, &["page-subtitle"]));
    let group = adw::PreferencesGroup::builder().title("Unused").build();
    match (&runtimes.command, runtimes.source) {
        (Some(command), Source::Snap) => {
            group.set_description(Some(&format!(
                "No installed snap uses {}.",
                runtimes.unused.join(", ")
            )));
            group.add(&command_row(m, command, "unused snap runtimes", None));
        }
        (Some(command), _) => {
            group.set_description(Some(
                "Flatpak knows which runtimes no app needs, and removes only those.",
            ));
            group.add(&command_row(m, command, "unused Flatpak runtimes", None));
        }
        (None, _) => group.set_description(Some("Every runtime is in use.")),
    }
    body.append(&group);
    scroller
}

// ----- Pieces -----

fn header(icon: gtk::Image, title: &str, subtitle: &str) -> gtk::Box {
    icon.set_valign(gtk::Align::Center);
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    let title = widgets::label(title, &["detail-title"]);
    title.set_wrap(true);
    text.append(&title);
    text.append(&widgets::wrapping_label(subtitle, &["page-subtitle"]));
    let header = gtk::Box::builder().spacing(16).build();
    header.append(&icon);
    header.append(&text);
    header
}

/// "1.2 GB in all: Program 600 MB · Settings 12 MB · Cache 300 MB".
fn size_summary(app: &App) -> gtk::Box {
    let mut parts = vec![("Program", app.program_bytes)];
    for kind in [Kind::Config, Kind::Data, Kind::State, Kind::Cache] {
        let bytes: u64 = app.locations.iter().filter(|l| l.kind == kind).map(|l| l.bytes).sum();
        if bytes > 0 {
            parts.push((kind.label(), bytes));
        }
    }
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .css_classes(["kairo-card"])
        .build();
    card.append(&widgets::label(&format_size(app.total_bytes()), &["stat-value"]));
    let breakdown = parts
        .iter()
        .map(|(label, bytes)| format!("{label} {}", format_size(*bytes)))
        .collect::<Vec<_>>()
        .join(" · ");
    card.append(&widgets::wrapping_label(&breakdown, &["card-body"]));
    card
}

/// A file or folder with its size, a Show in Files button and, when
/// `allow_trash`, a Trash button. `owner` names the app it belongs to.
fn location_row(
    m: &Rc<Manager>,
    location: &Location,
    allow_trash: bool,
    owner: Option<&str>,
    owner_key: Option<&str>,
) -> adw::ActionRow {
    let mut facts = vec![location.kind.label().to_owned()];
    if location.modified > 0 {
        facts.push(format!("changed {}", ago(location.modified)));
    }
    if location.partial {
        facts.push("some of it isn't readable".to_owned());
    }
    let row = adw::ActionRow::builder()
        .title(m.display_path(&location.path))
        .subtitle(facts.join(" · "))
        .use_markup(false)
        .build();
    row.add_css_class("location-row");
    let size = if location.partial {
        format!("{}+", format_size(location.bytes))
    } else {
        format_size(location.bytes)
    };
    row.add_suffix(&widgets::label(&size, &["app-size"]));
    let open = gtk::Button::builder()
        .icon_name("kairo-folder-open")
        .tooltip_text("Show in Files")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let (weak, path) = (Rc::downgrade(m), location.path.clone());
    open.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.show_in_files(&path);
        }
    });
    row.add_suffix(&open);
    if allow_trash && location.trashable {
        let trash = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Move to Trash")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let (weak, path) = (Rc::downgrade(m), location.path.clone());
        let what = m.display_path(&location.path);
        let note = owner.map(|owner| match location.kind {
            Kind::Cache => format!("{owner} rebuilds its cache as needed."),
            _ => format!("{owner} loses what's in it, such as settings, accounts or saved work."),
        });
        let key = owner_key.map(str::to_owned);
        trash.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.trash(&what, vec![path.clone()], note.as_deref(), key.as_deref());
            }
        });
        row.add_suffix(&trash);
    }
    row
}

/// A Remove button running `command` (see [`Manager::run`]), over the
/// command itself to copy instead.
fn command_row(m: &Rc<Manager>, command: &Command, what: &str, owner: Option<&str>) -> gtk::Box {
    let remove = trash_button("Remove…");
    remove.set_halign(gtk::Align::Start);
    let (weak, what, owned) = (Rc::downgrade(m), what.to_owned(), command.clone());
    let owner = owner.map(str::to_owned);
    remove.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.run(&what, &owned, owner.as_deref());
        }
    });
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(8)
        .build();
    column.append(&remove);
    column.append(&copy_row(m, &command.display()));
    column
}

/// A copyable command.
fn copy_row(m: &Rc<Manager>, command: &str) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(command)
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::Char)
        .selectable(true)
        .css_classes(["command"])
        .build();
    let copy = gtk::Button::builder()
        .icon_name("kairo-copy")
        .tooltip_text("Copy")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let (weak, command) = (Rc::downgrade(m), command.to_owned());
    copy.connect_clicked(move |_| {
        if let Some(m) = weak.upgrade() {
            m.copy_command(&command);
        }
    });
    let row = gtk::Box::builder().spacing(8).margin_top(6).build();
    row.append(&label);
    row.append(&copy);
    row
}

fn note(text: &str, class: Option<&str>) -> gtk::Label {
    let label = widgets::wrapping_label(text, &["card-body"]);
    label.set_max_width_chars(80);
    label.set_margin_top(8);
    if let Some(class) = class {
        label.add_css_class(class);
    }
    label
}

fn trash_button(label: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .valign(gtk::Align::Center)
        .css_classes(["destructive-action"])
        .build()
}

fn size_label(bytes: u64) -> gtk::Label {
    widgets::label(&format_size(bytes), &["app-size"])
}
