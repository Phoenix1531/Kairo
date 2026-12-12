//! The hub window: sidebar navigation, page stack and shared state.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::Config;
use kairo_core::UtilityId;
use kairo_platform::{Portals, Session};

use crate::pages::{about, detail, home, settings, utilities};
use crate::{catalog, daemon, shortcut_editor, widgets};

const HUB_NAME: &str = "kairo-hub";

type PortalWaiter = Box<dyn FnOnce(Portals)>;

/// State shared by every page of one hub window.
pub struct Shell {
    pub window: adw::ApplicationWindow,
    pub config: RefCell<Config>,
    /// Why the config file couldn't be read, if it couldn't: the hub then
    /// shows defaults but never writes them over the user's file.
    load_error: Option<String>,
    pub session: Session,
    toasts: adw::ToastOverlay,
    nav: adw::NavigationView,
    enable_actions: HashMap<UtilityId, gio::SimpleAction>,
    /// The "All utilities" switch's action, one per window.
    enable_all: gio::SimpleAction,
    portals: RefCell<Option<Portals>>,
    portal_waiters: RefCell<Vec<PortalWaiter>>,
    probing: Cell<bool>,
    /// Every label in the hub that shows a utility's shortcut, so a change
    /// shows up everywhere at once.
    shortcut_labels: RefCell<Vec<(UtilityId, glib::WeakRef<gtk::Label>)>>,
}

thread_local! {
    /// The open hub, if any, so other parts of the app can steer it.
    static CURRENT: RefCell<Weak<Shell>> = const { RefCell::new(Weak::new()) };
}

/// Changes the config from outside the hub: through the open hub, so its
/// copy stays current and its next save doesn't undo this, else in the file.
/// Either way kairod picks it up.
pub fn change_config(change: impl FnOnce(&mut Config)) {
    match CURRENT.with_borrow(Weak::upgrade) {
        Some(shell) => {
            change(&mut shell.config.borrow_mut());
            shell.save();
        }
        None => match Config::update(change) {
            Ok(()) => {
                glib::spawn_future_local(daemon::reload_config());
            }
            Err(e) => eprintln!("kairo: not saved: {e}"),
        },
    }
}

/// Ends the session so GNOME loads/updates Kairo's extension. GNOME's
/// session manager shows its own confirmation first, so this never drops the
/// user out unannounced; the argument (0) means no extra dialog of our own.
async fn logout() -> Result<(), String> {
    daemon::run_async(async {
        let conn = zbus::Connection::session().await.map_err(|e| e.to_string())?;
        conn.call_method(
            Some("org.gnome.SessionManager"),
            "/org/gnome/SessionManager",
            Some("org.gnome.SessionManager"),
            "Logout",
            &(0u32,),
        )
        .await
        .map_err(|e| e.to_string())
        .map(drop)
    })
    .await
    .unwrap_or_else(|| Err("the D-Bus runtime is unavailable".to_owned()))
}

/// Turns a utility on, showing it on the hub's switch if the hub is open.
pub fn enable(id: UtilityId) {
    match CURRENT.with_borrow(Weak::upgrade) {
        Some(shell) => shell.enable_action(id).change_state(&true.to_variant()),
        None => change_config(|c| c.set_enabled(id, true)),
    }
}

/// Opens the hub on `id`'s page.
pub fn present_utility(app: &adw::Application, id: UtilityId) {
    present(app);
    if let Some(shell) = CURRENT.with_borrow(Weak::upgrade) {
        shell.open_detail(id);
    }
}

pub fn present(app: &adw::Application) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find(|w| w.widget_name() == HUB_NAME)
    {
        window.present();
        return;
    }

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Kairo")
        .default_width(1180)
        .default_height(780)
        .width_request(360)
        .height_request(480)
        .build();
    window.set_widget_name(HUB_NAME);
    crate::widgets::pointer_over_clickables(&window);

    let toasts = adw::ToastOverlay::new();
    let nav = adw::NavigationView::new();
    let (config, load_error) = match Config::load() {
        Ok(config) => (config, None),
        Err(e) => {
            toasts.add_toast(adw::Toast::new(&format!("{e}; showing defaults")));
            (Config::default(), Some(e.to_string()))
        }
    };

    let enable_actions = UtilityId::ALL
        .into_iter()
        .map(|id| {
            let enabled = config.utility(id).enabled;
            let action = gio::SimpleAction::new_stateful(
                &format!("enable-{id}"),
                None,
                &enabled.to_variant(),
            );
            window.add_action(&action);
            (id, action)
        })
        .collect();

    // The master switch covers every utility the hub shows.
    let enable_all =
        gio::SimpleAction::new_stateful("enable-all", None, &config.all_enabled().to_variant());
    window.add_action(&enable_all);

    let shell = Rc::new(Shell {
        window: window.clone(),
        config: RefCell::new(config),
        load_error,
        session: Session::detect(),
        toasts: toasts.clone(),
        nav: nav.clone(),
        enable_actions,
        enable_all,
        portals: RefCell::new(None),
        portal_waiters: RefCell::new(Vec::new()),
        probing: Cell::new(false),
        shortcut_labels: RefCell::new(Vec::new()),
    });

    for (id, action) in &shell.enable_actions {
        let id = *id;
        let weak = Rc::downgrade(&shell);
        action.connect_change_state(move |action, value| {
            let (Some(shell), Some(value)) = (weak.upgrade(), value) else {
                return;
            };
            action.set_state(value);
            let enabled = value.get::<bool>().unwrap_or(true);
            shell.config.borrow_mut().set_enabled(id, enabled);
            shell.save();
            // A per-utility change can move the master switch.
            shell.sync_enable_all();
            if id == UtilityId::PowerRename {
                crate::power_rename::sync_file_manager(enabled);
            }
        });
    }

    let weak = Rc::downgrade(&shell);
    shell.enable_all.connect_change_state(move |action, value| {
        let (Some(shell), Some(value)) = (weak.upgrade(), value) else {
            return;
        };
        action.set_state(value);
        shell.set_all_enabled(value.get::<bool>().unwrap_or(true));
    });

    build(&shell, &toasts, &nav);

    // Widgets only hold weak references to the shell; this keeps it alive
    // exactly as long as the window is open.
    CURRENT.with_borrow_mut(|current| *current = Rc::downgrade(&shell));
    let holder = RefCell::new(Some(shell));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
    window.present();
}

/// The foot of the sidebar: "Update available" when APT (refreshed daily by
/// Ubuntu) has a newer Kairo, which opens Software Updater for the password
/// and the install; then "Kairo was updated · Restart" once the installed
/// files replace the running ones. Checked on open and every minute.
fn update_notice(shell: &Rc<Shell>) -> gtk::Button {
    let button = gtk::Button::builder()
        .css_classes(["update-notice"])
        .visible(false)
        .build();
    let restart = Rc::new(Cell::new(false));
    let weak = shell.weak();
    button.connect_clicked(glib::clone!(
        #[strong]
        restart,
        move |_| {
            let Some(shell) = weak.upgrade() else { return };
            if restart.get() {
                glib::spawn_future_local(async move {
                    let e = restart_kairo().await;
                    shell.toast(&format!("Couldn't restart Kairo: {e}. Log out and back in instead."));
                });
            } else if std::process::Command::new("update-manager").spawn().is_err() {
                shell.toast("Open Software Updater to install the update.");
            }
        }
    ));
    let check = glib::clone!(
        #[weak]
        button,
        move || {
            glib::spawn_future_local(glib::clone!(
                #[strong]
                restart,
                async move {
                    if replaced() {
                        restart.set(true);
                        button.set_label("Kairo was updated · Restart");
                        button.set_tooltip_text(Some("Restart Kairo to use the new version"));
                        button.set_visible(true);
                        return;
                    }
                    let policy = gio::spawn_blocking(|| {
                        std::process::Command::new("apt-cache")
                            .args(["policy", "kairo"])
                            .output()
                            .ok()
                            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                    })
                    .await
                    .ok()
                    .flatten();
                    let pending = policy.as_deref().and_then(pending_update);
                    if let Some(version) = &pending {
                        button.set_label(&format!("Update available · {version}"));
                        button.set_tooltip_text(Some("Open Software Updater to install the new version of Kairo"));
                    }
                    button.set_visible(pending.is_some());
                }
            ));
        }
    );
    check();
    glib::timeout_add_seconds_local(60, glib::clone!(
        #[weak]
        button,
        #[upgrade_or]
        glib::ControlFlow::Break,
        move || {
            let _ = &button; // only to stop the timer with the sidebar
            check();
            glib::ControlFlow::Continue
        }
    ));
    button
}

/// Whether this program's file was replaced since it started (an update
/// installed it anew): Linux marks the running copy deleted.
fn replaced() -> bool {
    std::fs::read_link("/proc/self/exe").is_ok_and(|exe| exe.to_string_lossy().ends_with(" (deleted)"))
}

/// Stops kairod (the next call to it starts the new one), then replaces this
/// process with the new kairo-ui, opening the hub. Returns only on failure.
async fn restart_kairo() -> String {
    let pid = daemon::run_async(async {
        let conn = zbus::Connection::session().await.ok()?;
        let dbus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
        let name = zbus::names::BusName::try_from("dev.kairo.Daemon").ok()?;
        dbus.get_connection_unix_process_id(name).await.ok()
    })
    .await
    .flatten();
    if let Some(pid) = pid {
        let _ = std::process::Command::new("kill").arg(pid.to_string()).status();
    }
    let exe = match std::fs::read_link("/proc/self/exe") {
        Ok(exe) => exe.to_string_lossy().trim_end_matches(" (deleted)").to_owned(),
        Err(e) => return e.to_string(),
    };
    use std::os::unix::process::CommandExt;
    std::process::Command::new(exe).exec().to_string()
}

/// The newer version `apt-cache policy kairo` offers, if Kairo is installed
/// as a package and APT's candidate differs from what's installed.
fn pending_update(policy: &str) -> Option<String> {
    let field = |name: &str| {
        policy
            .lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .map(str::trim)
            .filter(|v| *v != "(none)")
    };
    let (installed, candidate) = (field("Installed:")?, field("Candidate:")?);
    (installed != candidate).then(|| candidate.to_owned())
}

fn build(shell: &Rc<Shell>, toasts: &adw::ToastOverlay, nav: &adw::NavigationView) {
    let utilities_page = utilities::page(shell);

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(120)
        .build();
    stack.add_named(&home::page(shell), Some("home"));
    stack.add_named(&utilities_page.root, Some("utilities"));
    stack.add_named(&settings::page(shell), Some("settings"));
    stack.add_named(&about::page(shell), Some("about"));

    let main_view = adw::ToolbarView::new();
    main_view.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    main_view.set_content(Some(&stack));
    nav.add(
        &adw::NavigationPage::builder()
            .title("Kairo")
            .tag("main")
            .child(&main_view)
            .build(),
    );

    // Sidebar
    let sections = [
        ("home", "kairo-home-muted", "Home"),
        ("utilities", "kairo-utilities-muted", "Utilities"),
        ("settings", "kairo-settings-muted", "Settings"),
        ("about", "kairo-about-muted", "About"),
    ];
    let nav_list = widgets::nav_list();
    for (_, icon, title) in sections {
        nav_list.append(&widgets::nav_row(icon, title));
    }

    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(230.0)
        .max_sidebar_width(270.0)
        .sidebar_width_fraction(0.22)
        .build();

    nav_list.connect_row_selected(glib::clone!(
        #[weak]
        stack,
        #[weak]
        nav,
        #[weak]
        split,
        move |_, row| {
            let Some(row) = row else { return };
            let (name, _, _) = sections[row.index() as usize];
            stack.set_visible_child_name(name);
            nav.pop_to_tag("main");
            split.set_show_content(true);
        }
    ));

    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search…")
        .css_classes(["sidebar-search"])
        .build();
    let filter = utilities_page.filter.clone();
    search.connect_search_changed(glib::clone!(
        #[weak]
        nav_list,
        move |entry| {
            let query = entry.text();
            if !query.is_empty() {
                nav_list.select_row(nav_list.row_at_index(1).as_ref());
            }
            filter.set_query(&query);
        }
    ));

    let sidebar_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    sidebar_box.append(&search);
    sidebar_box.append(&nav_list);
    sidebar_box.append(&gtk::Box::builder().vexpand(true).build());
    sidebar_box.append(&update_notice(shell));

    let sidebar_view = adw::ToolbarView::builder()
        .css_classes(["sidebar-pane"])
        .build();
    sidebar_view.add_top_bar(
        &adw::HeaderBar::builder()
            .title_widget(&brand())
            .show_end_title_buttons(false)
            .build(),
    );
    sidebar_view.set_content(Some(&sidebar_box));

    split.set_sidebar(Some(
        &adw::NavigationPage::builder()
            .title("Kairo")
            .child(&sidebar_view)
            .build(),
    ));
    split.set_content(Some(
        &adw::NavigationPage::builder()
            .title("Kairo")
            .child(nav)
            .build(),
    ));
    nav_list.select_row(nav_list.row_at_index(0).as_ref());

    // Development aid for previews, where clicks are unreliable: open on a
    // page ("utilities", "settings"), a utility ("detail:clipboard"), or its
    // shortcut editor ("edit:clipboard").
    #[cfg(debug_assertions)]
    if let Ok(target) = std::env::var("KAIRO_HUB_PAGE") {
        match target.split_once(':') {
            Some((kind, id)) => {
                if let Ok(id) = id.parse::<UtilityId>() {
                    shell.open_detail(id);
                    if kind == "edit" {
                        let weak = shell.weak();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(500),
                            move || {
                                if let Some(shell) = weak.upgrade() {
                                    shell.edit_shortcut(id);
                                }
                            },
                        );
                    }
                }
            }
            None => {
                if let Some(index) = sections.iter().position(|(name, _, _)| *name == target) {
                    nav_list.select_row(nav_list.row_at_index(index as i32).as_ref());
                }
            }
        }
    }

    let narrow = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 720sp").expect("valid breakpoint"),
    );
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    shell.window.add_breakpoint(narrow);

    toasts.set_child(Some(&split));
    shell.window.set_content(Some(toasts));
}

fn brand() -> gtk::Box {
    let titles = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .build();
    titles.append(&widgets::label("Kairo", &["brand-title"]));
    titles.append(&widgets::label(
        "The Linux Power Toolkit",
        &["brand-subtitle"],
    ));
    let brand = gtk::Box::builder().spacing(10).hexpand(true).build();
    brand.append(&widgets::icon(kairo_core::APP_ID, 34));
    brand.append(&titles);
    brand
}

impl Shell {
    pub fn weak(self: &Rc<Self>) -> Weak<Self> {
        Rc::downgrade(self)
    }

    pub fn toast(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::new(message));
    }

    pub fn is_enabled(&self, id: UtilityId) -> bool {
        self.config.borrow().utility(id).enabled
    }

    pub fn enable_action(&self, id: UtilityId) -> &gio::SimpleAction {
        &self.enable_actions[&id]
    }

    /// How many switchable utilities are on, of how many there are.
    pub fn enabled_count(&self) -> (usize, usize) {
        self.config.borrow().enabled_count()
    }

    /// Turns every utility on or off at once, from the "All utilities" switch.
    /// Writes and saves once, then moves the per-utility switches to match
    /// without re-saving. Turning everything on asks the user to log out when
    /// GNOME still needs to load the extension.
    pub fn set_all_enabled(self: &Rc<Self>, enabled: bool) {
        self.config.borrow_mut().set_all_enabled(enabled);
        self.save();
        for id in Config::switchable() {
            self.enable_action(id).set_state(&enabled.to_variant());
        }
        crate::power_rename::sync_file_manager(enabled);
        if !enabled {
            self.toast("All Kairo utilities are off.");
            return;
        }
        self.enable_all_restart_or_toast();
    }

    /// After turning everything on: if GNOME is running the extension, say so;
    /// otherwise offer to log out so GNOME loads it. A relogin is only needed
    /// when the extension is installed but not active (freshly installed, or
    /// updated since login).
    fn enable_all_restart_or_toast(self: &Rc<Self>) {
        let weak = self.weak();
        glib::spawn_future_local(async move {
            use kairo_platform::gnome_extension::{self, ExtensionState};
            let state = daemon::run_async(async {
                let conn = zbus::Connection::session().await.ok()?;
                Some(gnome_extension::state(&conn).await)
            })
            .await
            .flatten();
            let Some(shell) = weak.upgrade() else { return };
            let (_, total) = shell.enabled_count();
            match state {
                // Running: nothing to do.
                Some(ExtensionState::Active) | Some(ExtensionState::Unknown) | None => {
                    shell.toast(&format!("All {total} utilities are on."));
                }
                // Loaded but switched off: turn it on now, no restart needed.
                Some(ExtensionState::Disabled) => {
                    let enabled = daemon::run_async(async {
                        let conn = zbus::Connection::session().await.ok()?;
                        gnome_extension::enable(&conn).await.ok()
                    })
                    .await
                    .flatten();
                    if matches!(enabled, Some(true)) {
                        shell.toast(&format!("All {total} utilities are on."));
                    } else {
                        shell.toast(&format!(
                            "All {total} utilities are on. GNOME didn't turn on Kairo's extension; \
                             switch it on in Kairo → Clipboard Manager."
                        ));
                    }
                }
                // Installed but not loaded: GNOME needs a login to pick it up.
                Some(ExtensionState::NeedsRelogin) => {
                    shell.prompt_logout(&format!(
                        "All {total} utilities are on. Log out and back in so GNOME loads Kairo's \
                         extension, then everything works."
                    ));
                }
                Some(ExtensionState::NotInstalled) => {
                    shell.toast(&format!(
                        "All {total} utilities are on. Kairo's GNOME extension isn't installed, so \
                         clipboard history, Voice Typing, the Notch and the other GNOME features \
                         won't work yet."
                    ));
                }
                Some(ExtensionState::Error(e)) => {
                    shell.toast(&format!("All {total} utilities are on, but the GNOME extension failed to load: {e}"));
                }
            }
        });
    }

    /// Keeps the master switch in step with the individual ones (and the labels
    /// that show the count).
    pub fn sync_enable_all(&self) {
        self.enable_all
            .set_state(&self.config.borrow().all_enabled().to_variant());
    }

    /// Asks the user to log out, with a button that does it (GNOME shows its
    /// own confirmation) and one to keep working.
    fn prompt_logout(self: &Rc<Self>, message: &str) {
        let dialog = adw::AlertDialog::new(Some("Log out to finish setting up"), Some(message));
        dialog.add_responses(&[("later", "Later"), ("logout", "Log out now")]);
        dialog.set_response_appearance("logout", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("later"));
        dialog.set_close_response("later");
        let weak = self.weak();
        dialog.connect_response(None, move |_, response| {
            if response != "logout" {
                return;
            }
            let Some(shell) = weak.upgrade() else { return };
            glib::spawn_future_local(async move {
                if let Err(e) = logout().await {
                    shell.toast(&format!("Could not log out automatically: {e}. Log out from the system menu."));
                }
            });
        });
        dialog.present(Some(&self.window));
    }

    /// Persists the config, updates desktop shortcuts and asks the daemon to
    /// pick it up.
    pub fn save(&self) {
        if let Some(e) = &self.load_error {
            self.toast(&format!("Not saved: fix or remove the config file first ({e})"));
            return;
        }
        if let Err(e) = self.config.borrow().save() {
            self.toast(&e.to_string());
            return;
        }
        if let Err(e) = crate::shortcuts::sync(&self.config.borrow()) {
            self.toast(&e);
        }
        glib::spawn_future_local(daemon::reload_config());
    }

    /// A chip showing `id`'s shortcut that stays current when it changes.
    pub fn shortcut_label(&self, id: UtilityId) -> gtk::Label {
        let label = widgets::shortcut_chip("");
        self.show_shortcut(id, &label);
        let mut labels = self.shortcut_labels.borrow_mut();
        labels.retain(|(_, l)| l.upgrade().is_some());
        labels.push((id, label.downgrade()));
        label
    }

    fn show_shortcut(&self, id: UtilityId, label: &gtk::Label) {
        match self.config.borrow().utility(id).shortcut {
            Some(accel) => {
                label.set_label(&catalog::format_accel(&accel));
                label.remove_css_class("unset");
            }
            None => {
                label.set_label("No shortcut");
                label.add_css_class("unset");
            }
        }
    }

    /// Changes (or with `None`, removes) `id`'s shortcut and saves.
    pub fn set_shortcut(&self, id: UtilityId, accel: Option<String>) {
        self.config.borrow_mut().set_shortcut(id, accel);
        self.save();
        for (label_id, label) in self.shortcut_labels.borrow().iter() {
            if let (true, Some(label)) = (*label_id == id, label.upgrade()) {
                self.show_shortcut(id, &label);
            }
        }
    }

    pub fn edit_shortcut(self: &Rc<Self>, id: UtilityId) {
        shortcut_editor::present(self, id);
    }

    pub fn open_detail(self: &Rc<Self>, id: UtilityId) {
        // Push once the click that triggered this has finished: unmapping the
        // pressed card mid-gesture leaves GTK's pointer state stuck on it.
        let weak = self.weak();
        glib::idle_add_local_once(move || {
            if let Some(shell) = weak.upgrade() {
                shell.nav.push(&detail::page(&shell, id));
            }
        });
    }

    /// Runs a utility directly in this process, honouring its enabled switch.
    pub fn trigger(self: &Rc<Self>, id: UtilityId) {
        if !self.is_enabled(id) {
            self.toast(&format!("{} is turned off", id.display_name()));
            return;
        }
        if let Some(app) = self.window.application().and_downcast::<adw::Application>() {
            crate::launch(&app, id);
        }
    }

    /// Calls `f` with the portal probe result, probing once per window.
    pub fn with_portals(self: &Rc<Self>, f: impl FnOnce(Portals) + 'static) {
        if let Some(portals) = *self.portals.borrow() {
            f(portals);
            return;
        }
        self.portal_waiters.borrow_mut().push(Box::new(f));
        if self.probing.replace(true) {
            return;
        }
        let weak = self.weak();
        glib::spawn_future_local(async move {
            let portals = daemon::portals().await;
            let Some(shell) = weak.upgrade() else { return };
            *shell.portals.borrow_mut() = Some(portals);
            let waiters = shell.portal_waiters.take();
            for waiter in waiters {
                waiter(portals);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_pending_update_from_apt_cache_policy() {
        let policy = |installed: &str, candidate: &str| {
            format!("kairo:\n  Installed: {installed}\n  Candidate: {candidate}\n  Version table:\n")
        };
        assert_eq!(super::pending_update(&policy("0.1.1", "0.1.2")).as_deref(), Some("0.1.2"));
        assert_eq!(super::pending_update(&policy("0.1.2", "0.1.2")), None);
        // Run from a build, not the package: nothing to offer.
        assert_eq!(super::pending_update(&policy("(none)", "0.1.2")), None);
        assert_eq!(super::pending_update(""), None);
    }
}
