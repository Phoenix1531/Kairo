//! Settings: background service, performance and config location.

use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::Config;

use crate::shell::Shell;
use crate::{daemon, widgets};

pub fn page(shell: &Rc<Shell>) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(820);
    let header = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    header.append(&widgets::label("Settings", &["page-heading"]));
    header.append(&widgets::label(
        "Preferences that apply to all of Kairo.",
        &["page-subtitle"],
    ));
    body.append(&header);
    body.append(&service_group());
    body.append(&performance_group(shell));
    body.append(&config_group(shell));
    scroller
}

fn service_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Background Service")
        .description(
            "kairod keeps shortcuts and clipboard history working while this window is closed.",
        )
        .build();
    let row = adw::ActionRow::builder()
        .title("Status")
        .subtitle("Checking…")
        .build();
    row.add_prefix(&widgets::icon("kairo-service", 22));
    let start = gtk::Button::builder()
        .label("Start")
        .valign(gtk::Align::Center)
        .visible(false)
        .css_classes(["suggested-action", "pill"])
        .build();
    row.add_suffix(&start);
    group.add(&row);

    let refresh = glib::clone!(
        #[weak]
        row,
        #[weak]
        start,
        move || {
            glib::spawn_future_local(async move {
                let version = daemon::version().await;
                row.set_subtitle(&match &version {
                    Some(v) => format!("Running · version {v}"),
                    None => "Not running".to_owned(),
                });
                start.set_visible(version.is_none());
            });
        }
    );
    refresh();
    start.connect_clicked(move |button| {
        if let Err(e) = daemon::start() {
            button.set_tooltip_text(Some(&format!("Could not start kairod: {e}")));
            return;
        }
        let refresh = refresh.clone();
        glib::timeout_add_local_once(Duration::from_millis(600), refresh);
    });
    group
}

fn performance_group(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Performance")
        .build();
    let keep_warm = adw::SpinRow::with_range(0.0, 120.0, 1.0);
    keep_warm.set_title("Keep ready after closing");
    keep_warm.set_subtitle("Minutes Kairo stays loaded so it opens instantly next time");
    keep_warm.set_value((shell.config.borrow().general.ui_keep_warm_secs / 60) as f64);
    keep_warm.add_prefix(&widgets::icon("kairo-timer", 22));
    let weak = shell.weak();
    keep_warm.connect_value_notify(move |row| {
        let Some(shell) = weak.upgrade() else { return };
        let secs = row.value() as u64 * 60;
        shell.config.borrow_mut().general.ui_keep_warm_secs = secs;
        shell.save();
        if let Some(app) = shell.window.application() {
            app.set_inactivity_timeout(u32::try_from(secs * 1000).unwrap_or(u32::MAX));
        }
    });
    keep_warm.set_sensitive(!shell.config.borrow().general.ui_always_ready);

    let always = adw::SwitchRow::builder()
        .title("Always ready")
        .subtitle("Text Extractor, Voice Typing, Clipboard and the rest open instantly. Uses a few MB of memory while idle, no CPU")
        .active(shell.config.borrow().general.ui_always_ready)
        .build();
    always.add_prefix(&widgets::icon("kairo-speed", 22));
    let weak = shell.weak();
    always.connect_active_notify(glib::clone!(
        #[weak]
        keep_warm,
        move |row| {
            let Some(shell) = weak.upgrade() else { return };
            shell.config.borrow_mut().general.ui_always_ready = row.is_active();
            shell.save();
            keep_warm.set_sensitive(!row.is_active());
            if let Some(app) = shell.window.application().and_downcast::<adw::Application>() {
                crate::set_always_ready(&app, row.is_active());
            }
        }
    ));
    group.add(&always);
    group.add(&keep_warm);
    group
}

fn config_group(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Configuration")
        .build();
    let path = Config::default_path().ok();
    let row = adw::ActionRow::builder()
        .title("Config file")
        .subtitle(
            path.as_ref()
                .map_or("Unknown".into(), |p| p.display().to_string()),
        )
        .subtitle_selectable(true)
        .build();
    row.add_prefix(&widgets::icon("kairo-files", 22));

    if let Some(dir) = path.as_ref().and_then(|p| p.parent()).map(|d| d.to_owned()) {
        let open = gtk::Button::builder()
            .child(&widgets::icon("kairo-folder-open", 18))
            .tooltip_text("Open folder")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let weak = shell.weak();
        open.connect_clicked(move |_| {
            let _ = std::fs::create_dir_all(&dir);
            let uri = gio::File::for_path(&dir).uri();
            let result = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
            if let (Err(e), Some(shell)) = (result, weak.upgrade()) {
                shell.toast(&e.to_string());
            }
        });
        row.add_suffix(&open);
    }
    group.add(&row);
    group
}
