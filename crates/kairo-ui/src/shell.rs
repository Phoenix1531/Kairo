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

    let shell = Rc::new(Shell {
        window: window.clone(),
        config: RefCell::new(config),
        load_error,
        session: Session::detect(),
        toasts: toasts.clone(),
        nav: nav.clone(),
        enable_actions,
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
            if id == UtilityId::PowerRename {
                crate::power_rename::sync_file_manager(enabled);
            }
        });
    }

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
