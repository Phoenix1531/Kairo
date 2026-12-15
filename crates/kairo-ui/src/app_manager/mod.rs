//! Unified App Manager (docs/PLAN.md §4): every app however it was
//! installed, its true size with the data it keeps in the home folder, and
//! what removed apps left behind. The model is `kairo_apps`; this is its
//! window.
//!
//! Package removal is a command for the user to run (it needs their password
//! and the package manager's own checks); files in the home folder can go to
//! the Trash from here, after a confirmation, recoverably.

mod pages;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use kairo_apps::{App, Command, Leftover, Origin, Scan, Source};

use crate::widgets;

const WINDOW_NAME: &str = "kairo-app-manager";
const ROOT_TAG: &str = "list";

/// What the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    Apps,
    Source(Source),
    Leftovers,
    Tools,
}

/// The detail page showing, to update after changes.
struct OpenPage {
    item: Item,
    page: adw::NavigationPage,
    view: adw::ToolbarView,
}

/// A list row or detail page, by the stable key of what it shows, so it
/// survives a rescan or a Trash.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    App(String),
    Leftover(String),
    Tool(String),
    Runtimes(Source),
}

/// What the junk files list is, for people new to the idea.
const JUNK_HINT: &str = "Files and settings left behind by apps you already removed. \
     Deleting them frees space; they go to the Trash.";

pub struct Manager {
    window: adw::ApplicationWindow,
    nav: adw::NavigationView,
    root: adw::NavigationPage,
    toasts: adw::ToastOverlay,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    stack: gtk::Stack,
    chips: gtk::Box,
    stats: gtk::Box,
    status: gtk::Label,
    spinner: gtk::Spinner,
    refresh: gtk::Button,
    refresh_content: adw::ButtonContent,
    /// Shown over every page while a removal runs.
    busy: gtk::Revealer,
    busy_label: gtk::Label,
    filter: Cell<Filter>,
    /// The list's items, in row order.
    shown: RefCell<Vec<Item>>,
    scan: RefCell<Option<Scan>>,
    /// Leftover keys marked "Not a leftover".
    ignored: RefCell<BTreeSet<String>>,
    show_ignored: Cell<bool>,
    scanning: Cell<bool>,
    /// A removal is running.
    removing: Cell<bool>,
    /// A removal command was copied: scan again when the user comes back.
    rescan_on_return: Cell<bool>,
    /// The detail page showing, to rebuild after changes.
    open_item: RefCell<Option<OpenPage>>,
    cache_dir: Option<PathBuf>,
    home: PathBuf,
}

pub fn present(app: &adw::Application) {
    if let Some(window) = app.windows().into_iter().find(|w| w.widget_name() == WINDOW_NAME) {
        window.present();
        return;
    }
    let manager = Manager::build(app);
    manager.window.present();
    manager.rescan();
    // Development aid for previews, where clicks are unreliable: open on a
    // filter (`leftovers`, `tools`) or a page (`app:<key>`, `leftover:<key>`).
    #[cfg(debug_assertions)]
    if let Ok(page) = std::env::var("KAIRO_APPS_PAGE") {
        match page.split_once(':') {
            Some(("app", key)) => manager.open(Item::App(key.to_owned())),
            Some(("leftover", key)) => manager.open(Item::Leftover(key.to_owned())),
            Some(("tool", name)) => manager.open(Item::Tool(name.to_owned())),
            _ if page == "leftovers" => manager.set_filter(Filter::Leftovers),
            _ if page == "tools" => manager.set_filter(Filter::Tools),
            _ => {}
        }
    }

    // The manager owns itself for as long as the window is open.
    let holder = RefCell::new(Some(manager.clone()));
    manager.window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
}

impl Manager {
    fn build(app: &adw::Application) -> Rc<Manager> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search apps")
            .hexpand(true)
            .build();
        let clamp = adw::Clamp::builder().maximum_size(420).child(&search).build();
        let spinner = gtk::Spinner::new();
        let refresh_content = adw::ButtonContent::builder()
            .icon_name("view-refresh-symbolic")
            .label("Scan Again")
            .build();
        let refresh = gtk::Button::builder()
            .child(&refresh_content)
            .tooltip_text("Scan again (F5)")
            .css_classes(["suggested-action"])
            .build();
        let header = adw::HeaderBar::builder().title_widget(&clamp).build();
        header.pack_end(&refresh);
        header.pack_end(&spinner);

        let (scroller, body) = widgets::page_body(900);
        body.set_spacing(14);
        let stats = gtk::Box::builder().spacing(12).homogeneous(true).build();
        body.append(&stats);
        let chips = gtk::Box::builder().spacing(8).css_classes(["filter-chips"]).build();
        let chip_scroller = gtk::ScrolledWindow::builder()
            .child(&chips)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .build();
        body.append(&chip_scroller);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list", "app-list"])
            .build();
        body.append(&list);
        let status = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["picker-hint"])
            .build();
        body.append(&status);

        let loading = adw::StatusPage::builder()
            .icon_name("kairo-app-manager")
            .title("Looking at your apps")
            .description("Measuring every app and its data. The first scan takes up to a minute.")
            .build();
        let first_spinner = gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).build();
        loading.set_child(Some(&first_spinner));
        let stack = gtk::Stack::new();
        stack.add_named(&loading, Some("loading"));
        stack.add_named(&scroller, Some("list"));

        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        let root = adw::NavigationPage::builder()
            .title("App Manager")
            .tag(ROOT_TAG)
            .child(&view)
            .build();
        let nav = adw::NavigationView::new();
        nav.add(&root);
        let busy_label = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let busy_bar = gtk::Box::builder().spacing(12).css_classes(["busy-bar"]).build();
        busy_bar.append(&gtk::Spinner::builder().spinning(true).build());
        busy_bar.append(&busy_label);
        let busy = gtk::Revealer::builder()
            .child(&busy_bar)
            .reveal_child(false)
            .transition_type(gtk::RevealerTransitionType::SlideUp)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(24)
            .build();
        // Floats over whichever page is showing.
        let overlay = gtk::Overlay::builder().child(&nav).build();
        overlay.add_overlay(&busy);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&overlay));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("App Manager")
            .default_width(860)
            .default_height(720)
            .content(&toasts)
            .build();
        window.set_widget_name(WINDOW_NAME);
        search.set_key_capture_widget(Some(&window));

        let cache_dir = kairo_apps::cache::dir();
        let cached = cache_dir.as_deref().and_then(kairo_apps::cache::load_scan);
        let ignored = cache_dir.as_deref().map(kairo_apps::cache::load_ignored).unwrap_or_default();
        let manager = Rc::new(Manager {
            window,
            nav,
            root,
            toasts,
            search,
            list,
            stack,
            chips,
            stats,
            status,
            spinner,
            refresh,
            refresh_content,
            busy,
            busy_label,
            filter: Cell::new(Filter::Apps),
            shown: RefCell::new(Vec::new()),
            scan: RefCell::new(cached),
            ignored: RefCell::new(ignored),
            show_ignored: Cell::new(false),
            scanning: Cell::new(false),
            removing: Cell::new(false),
            rescan_on_return: Cell::new(false),
            open_item: RefCell::new(None),
            cache_dir,
            home: glib::home_dir(),
        });
        manager.connect();
        manager.rebuild();
        manager
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.refresh.connect_clicked(move |_| {
            if let Some(m) = weak.upgrade() {
                m.rescan();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(m) = weak.upgrade() {
                m.rebuild_list();
            }
        });
        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            let Some(m) = weak.upgrade() else { return };
            let item = usize::try_from(row.index()).ok().and_then(|i| m.shown.borrow().get(i).cloned());
            if let Some(item) = item {
                m.open(item);
            }
        });
        let weak = Rc::downgrade(self);
        self.nav.connect_popped(move |_, popped| {
            let Some(m) = weak.upgrade() else { return };
            let gone = m.open_item.borrow().as_ref().is_some_and(|o| o.page == *popped);
            if gone {
                m.open_item.replace(None);
            }
        });
        // Back from a terminal after copying a removal command: look again.
        let weak = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |window| {
            let Some(m) = weak.upgrade() else { return };
            if window.is_active() && m.rescan_on_return.take() {
                m.rescan();
            }
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(m) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match key {
                gdk::Key::F5 => m.rescan(),
                gdk::Key::r if modifiers.contains(gdk::ModifierType::CONTROL_MASK) => m.rescan(),
                gdk::Key::Escape if m.nav.visible_page().is_some_and(|p| p != m.root) => {
                    m.nav.pop();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
        // "Scanned 3 minutes ago" stays true while the window is open.
        let weak = Rc::downgrade(self);
        glib::timeout_add_seconds_local(30, move || match weak.upgrade() {
            Some(m) => {
                m.update_status();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }

    // ----- Scanning -----

    fn rescan(self: &Rc<Self>) {
        if self.scanning.replace(true) {
            return;
        }
        self.update_status();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(|| kairo_apps::Env::system().map(|env| kairo_apps::scan(&env))).await;
            let Some(m) = weak.upgrade() else { return };
            m.scanning.set(false);
            match result {
                Ok(Some(scan)) => {
                    m.scan.replace(Some(scan));
                    m.save();
                    m.rebuild();
                }
                Ok(None) => m.toast("Couldn't find your home folder"),
                Err(_) => m.toast("The scan stopped unexpectedly"),
            }
            m.update_status();
        });
    }

    fn save(&self) {
        let Some(dir) = &self.cache_dir else { return };
        if let Some(scan) = self.scan.borrow().as_ref() {
            if let Err(e) = kairo_apps::cache::save_scan(dir, scan) {
                eprintln!("app manager: saving the scan: {e}");
            }
        }
    }

    fn update_status(&self) {
        let scanning = self.scanning.get();
        self.spinner.set_spinning(scanning);
        self.spinner.set_visible(scanning);
        self.refresh.set_sensitive(!scanning);
        self.refresh_content.set_label(if scanning { "Scanning…" } else { "Scan Again" });
        let text = match (scanning, self.scan.borrow().as_ref()) {
            (true, Some(_)) => "Scanning again…".to_owned(),
            (true, None) => String::new(),
            (false, Some(scan)) => format!("Scanned {}", ago(scan.finished_at)),
            (false, None) => "Not scanned yet".to_owned(),
        };
        self.status.set_label(&text);
        let has_scan = self.scan.borrow().is_some();
        self.stack.set_visible_child_name(if has_scan { "list" } else { "loading" });
    }

    // ----- The list -----

    /// Everything after a new scan or a change: stats, chips, list and the
    /// open detail page.
    fn rebuild(self: &Rc<Self>) {
        self.rebuild_stats();
        self.rebuild_chips();
        self.rebuild_list();
        self.update_status();
        // Cloned out first: refreshing may pop the page, and `popped` writes
        // `open_item`.
        let open = self.open_item.borrow().as_ref().map(|o| o.item.clone());
        if let Some(item) = open {
            self.refresh_open(&item);
        }
    }

    fn rebuild_stats(self: &Rc<Self>) {
        while let Some(child) = self.stats.first_child() {
            self.stats.remove(&child);
        }
        let scan = self.scan.borrow();
        let Some(scan) = scan.as_ref() else { return };
        let apps: u64 = scan.apps.iter().map(App::total_bytes).sum();
        let leftovers = self.visible_leftovers(scan);
        let leftover_bytes: u64 = leftovers.iter().map(|l| l.bytes()).sum();
        let tools: u64 = scan.tools.iter().map(|t| t.bytes()).sum();
        let cards = [
            (Filter::Apps, "kairo-app-manager", format_size(apps), format!("{} apps", scan.apps.len())),
            (
                Filter::Leftovers,
                "kairo-junk",
                format_size(leftover_bytes),
                format!("{} junk file{}", leftovers.len(), plural(leftovers.len())),
            ),
            (Filter::Tools, "kairo-terminal", format_size(tools), "Developer tools".to_owned()),
        ];
        for (filter, icon, value, caption) in cards {
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).build();
            text.append(&widgets::label(&value, &["stat-value"]));
            text.append(&widgets::label(&caption, &["card-body"]));
            let content = gtk::Box::builder().spacing(12).build();
            content.append(&widgets::icon_tile(icon, false));
            content.append(&text);
            let button = gtk::Button::builder()
                .child(&content)
                .css_classes(["kairo-card", "quick-action", "stat-card"])
                .build();
            if filter == Filter::Leftovers {
                button.set_tooltip_text(Some(JUNK_HINT));
                // Junk is what people come here to clear: it stands out while there's any.
                if !leftovers.is_empty() {
                    button.add_css_class("stat-junk");
                }
            }
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.set_filter(filter);
                }
            });
            self.stats.append(&button);
        }
    }

    fn rebuild_chips(self: &Rc<Self>) {
        while let Some(child) = self.chips.first_child() {
            self.chips.remove(&child);
        }
        let scan = self.scan.borrow();
        let Some(scan) = scan.as_ref() else { return };
        let count = |source: Source| scan.apps.iter().filter(|a| a.source == source).count();
        let mut filters = vec![(Filter::Apps, format!("All {}", scan.apps.len()))];
        for source in [Source::Apt, Source::Snap, Source::Flatpak, Source::AppImage, Source::Other] {
            let n = count(source);
            if n > 0 {
                filters.push((Filter::Source(source), format!("{} {n}", source.label())));
            }
        }
        filters.push((Filter::Leftovers, format!("Junk files {}", self.visible_leftovers(scan).len())));
        if !scan.tools.is_empty() {
            filters.push((Filter::Tools, "Developer tools".to_owned()));
        }
        // A source chip whose apps are gone falls back to All.
        if !filters.iter().any(|(f, _)| *f == self.filter.get()) {
            self.filter.set(Filter::Apps);
        }
        let mut first: Option<gtk::ToggleButton> = None;
        for (filter, label) in filters {
            let chip = gtk::ToggleButton::builder()
                .label(label)
                .active(filter == self.filter.get())
                .css_classes(["filter-chip"])
                .build();
            if filter == Filter::Leftovers {
                chip.set_tooltip_text(Some(JUNK_HINT));
            }
            match &first {
                Some(first) => chip.set_group(Some(first)),
                None => first = Some(chip.clone()),
            }
            let weak = Rc::downgrade(self);
            chip.connect_toggled(move |chip| {
                if let (true, Some(m)) = (chip.is_active(), weak.upgrade()) {
                    m.filter.set(filter);
                    m.rebuild_list();
                }
            });
            self.chips.append(&chip);
        }
    }

    fn set_filter(self: &Rc<Self>, filter: Filter) {
        self.filter.set(filter);
        self.rebuild_chips();
        self.rebuild_list();
    }

    fn visible_leftovers<'a>(&self, scan: &'a Scan) -> Vec<&'a Leftover> {
        let ignored = self.ignored.borrow();
        scan.leftovers.iter().filter(|l| !ignored.contains(&l.key)).collect()
    }

    /// The current list's items, in order.
    fn items(&self) -> Vec<Item> {
        let scan = self.scan.borrow();
        let Some(scan) = scan.as_ref() else { return Vec::new() };
        let query = self.search.text().to_lowercase();
        let matches = |texts: &[&str]| query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&query));
        let mut items: Vec<(u64, Item)> = Vec::new();
        match self.filter.get() {
            filter @ (Filter::Apps | Filter::Source(_)) => {
                for app in &scan.apps {
                    let wanted = match filter {
                        Filter::Source(source) => app.source == source,
                        _ => true,
                    };
                    let texts: Vec<&str> =
                        std::iter::once(app.name.as_str()).chain(app.aliases.iter().map(String::as_str)).collect();
                    if wanted && matches(&texts) {
                        items.push((app.total_bytes(), Item::App(app.key.clone())));
                    }
                }
                for runtimes in &scan.runtimes {
                    let wanted = match filter {
                        Filter::Source(source) => runtimes.source == source,
                        _ => true,
                    };
                    let title = runtimes_title(runtimes.source);
                    if wanted && matches(&[title.as_str()]) {
                        items.push((runtimes.bytes, Item::Runtimes(runtimes.source)));
                    }
                }
            }
            Filter::Leftovers => {
                let ignored = self.ignored.borrow();
                for leftover in &scan.leftovers {
                    if ignored.contains(&leftover.key) && !self.show_ignored.get() {
                        continue;
                    }
                    let texts: Vec<&str> = std::iter::once(leftover.title.as_str())
                        .chain(leftover.locations.iter().filter_map(|l| l.path.to_str()))
                        .collect();
                    if matches(&texts) {
                        items.push((leftover.bytes(), Item::Leftover(leftover.key.clone())));
                    }
                }
            }
            Filter::Tools => {
                for tool in &scan.tools {
                    if matches(&[tool.name.as_str()]) {
                        items.push((tool.bytes(), Item::Tool(tool.name.clone())));
                    }
                }
            }
        }
        items.sort_by_key(|(bytes, _)| std::cmp::Reverse(*bytes));
        items.into_iter().map(|(_, item)| item).collect()
    }

    fn rebuild_list(self: &Rc<Self>) {
        self.list.remove_all();
        let items = self.items();
        let scan = self.scan.borrow();
        let Some(scan) = scan.as_ref() else { return };
        let mut shown = Vec::new();
        for item in items.iter() {
            if let Some(row) = self.row(scan, item) {
                self.list.append(&row);
                shown.push(item.clone());
            }
        }
        self.shown.replace(shown);
        if items.is_empty() {
            let text = if self.search.text().is_empty() {
                match self.filter.get() {
                    Filter::Leftovers => "No junk files found. Removed apps cleaned up after themselves.",
                    _ => "Nothing here.",
                }
            } else {
                "No matches."
            };
            let row = gtk::ListBoxRow::builder()
                .activatable(false)
                .child(&widgets::label(text, &["card-body", "app-list-empty"]))
                .build();
            self.list.append(&row);
        }
        // Leftovers marked "Not a leftover" stay one click away.
        let hidden = scan.leftovers.iter().filter(|l| self.ignored.borrow().contains(&l.key)).count();
        if self.filter.get() == Filter::Leftovers && hidden > 0 {
            let label = if self.show_ignored.get() {
                format!("Hide the {hidden} marked “Not junk”")
            } else {
                format!("Show {hidden} marked “Not junk”")
            };
            let button = gtk::Button::builder()
                .label(label)
                .halign(gtk::Align::Start)
                .css_classes(["flat", "app-list-toggle"])
                .build();
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(m) = weak.upgrade() {
                    m.show_ignored.set(!m.show_ignored.get());
                    m.rebuild_list();
                }
            });
            let row = gtk::ListBoxRow::builder().activatable(false).child(&button).build();
            self.list.append(&row);
        }
    }

    fn row(&self, scan: &Scan, item: &Item) -> Option<gtk::ListBoxRow> {
        let (icon, title, subtitle, pill, bytes): (gtk::Image, String, String, Option<(&str, &str)>, u64) =
            match item {
                Item::App(key) => {
                    let app = scan.apps.iter().find(|a| a.key == *key)?;
                    let mut parts = vec![app.source.label().to_owned()];
                    if app.data_bytes() > 0 {
                        parts.push(format!(
                            "{} program · {} data",
                            format_size(app.program_bytes),
                            format_size(app.data_bytes())
                        ));
                    }
                    let pill = match app.origin {
                        Origin::System => Some(("System", "tag-system")),
                        Origin::Preinstalled => Some(("Came with the system", "tag-neutral")),
                        Origin::User => None,
                    };
                    (app_icon(app.icon.as_deref(), 32), app.name.clone(), parts.join(" · "), pill, app.total_bytes())
                }
                Item::Leftover(key) => {
                    let leftover = scan.leftovers.iter().find(|l| l.key == *key)?;
                    let pill = if self.ignored.borrow().contains(key) {
                        Some(("Not junk", "tag-neutral"))
                    } else if leftover.reason.is_certain() {
                        Some(("Junk", "tag-leftover"))
                    } else if recently(leftover.modified()) {
                        Some(("Used recently", "tag-neutral"))
                    } else {
                        Some(("Unrecognised", "tag-unsure"))
                    };
                    (
                        widgets::icon("kairo-files-muted", 32),
                        leftover.title.clone(),
                        pages::reason_summary(leftover, &self.display_path(
                            leftover.locations.first().map_or(Path::new(""), |l| l.path.as_path()),
                        )),
                        pill,
                        leftover.bytes(),
                    )
                }
                Item::Tool(name) => {
                    let tool = scan.tools.iter().find(|t| t.name == *name)?;
                    let where_ = tool
                        .locations
                        .iter()
                        .map(|l| self.display_path(&l.path))
                        .collect::<Vec<_>>()
                        .join(", ");
                    (widgets::icon("kairo-terminal-muted", 32), tool.name.clone(), where_, None, tool.bytes())
                }
                Item::Runtimes(source) => {
                    let runtimes = scan.runtimes.iter().find(|r| r.source == *source)?;
                    let mut subtitle = format!("{} runtimes shared by {} apps", runtimes.count, source.label());
                    if !runtimes.unused.is_empty() {
                        subtitle.push_str(&format!(" · {} unused", runtimes.unused.len()));
                    }
                    (widgets::icon("kairo-system-muted", 32), runtimes_title(*source), subtitle, None, runtimes.bytes)
                }
            };
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        let title_label = widgets::label(&title, &["clip-title"]);
        title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.append(&title_label);
        let subtitle_label = widgets::label(&subtitle, &["clip-subtitle"]);
        subtitle_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.append(&subtitle_label);
        let content = gtk::Box::builder().spacing(12).css_classes(["app-row"]).build();
        content.append(&icon);
        content.append(&text);
        if let Some((label, class)) = pill {
            let pill = widgets::label(label, &["tag-pill", class]);
            pill.set_valign(gtk::Align::Center);
            content.append(&pill);
        }
        let size = widgets::label(&format_size(bytes), &["app-size"]);
        size.set_valign(gtk::Align::Center);
        content.append(&size);
        content.append(&gtk::Image::from_icon_name("go-next-symbolic"));
        Some(gtk::ListBoxRow::builder().child(&content).activatable(true).build())
    }

    // ----- Detail pages -----

    fn open(self: &Rc<Self>, item: Item) {
        let Some((title, body)) = pages::content(self, &item) else { return };
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&body));
        let page = adw::NavigationPage::builder().title(title).child(&view).build();
        self.open_item.replace(Some(OpenPage { item, page: page.clone(), view }));
        self.nav.push(&page);
    }

    /// Updates the open page's content after a rescan or a change, or goes
    /// back to the list if its item is gone. In place: replacing pages in
    /// the navigation stack while one is animating crashes GTK.
    fn refresh_open(self: &Rc<Self>, item: &Item) {
        match pages::content(self, item) {
            Some((title, body)) => {
                if let Some(open) = self.open_item.borrow().as_ref() {
                    open.page.set_title(&title);
                    open.view.set_content(Some(&body));
                }
            }
            None => {
                self.open_item.replace(None);
                self.nav.pop_to_tag(ROOT_TAG);
            }
        }
    }

    /// Leaves the open page for the list, as after removing something.
    fn back_to_list(&self) {
        if self.open_item.replace(None).is_some() {
            self.nav.pop_to_tag(ROOT_TAG);
        }
    }

    // ----- Actions -----

    pub fn toast(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::new(message));
    }

    pub fn copy_command(&self, command: &str) {
        self.window.clipboard().set_text(command);
        self.toast("Copied. Run it in a terminal; Kairo scans again when you come back");
        self.rescan_on_return.set(true);
    }

    pub fn set_ignored(self: &Rc<Self>, key: &str, ignored: bool) {
        {
            let mut set = self.ignored.borrow_mut();
            if ignored {
                set.insert(key.to_owned());
            } else {
                set.remove(key);
            }
            if let Some(dir) = &self.cache_dir {
                if let Err(e) = kairo_apps::cache::save_ignored(dir, &set) {
                    self.toast(&format!("Couldn't save: {e}"));
                }
            }
        }
        if ignored && !self.show_ignored.get() {
            self.nav.pop_to_tag(ROOT_TAG);
            self.open_item.replace(None);
        }
        self.rebuild();
    }

    /// Whether the app with key `owner` is open, after telling the user to
    /// close it: removing files an app is using can lose its work.
    fn held_back(&self, owner: Option<&str>) -> bool {
        let scan = self.scan.borrow();
        let Some(app) = owner.and_then(|key| scan.as_ref()?.apps.iter().find(|a| a.key == key)) else {
            return false;
        };
        if !kairo_apps::proc::Running::now().includes(app) {
            return false;
        }
        let dialog = adw::AlertDialog::builder()
            .heading(format!("{} is open", app.name))
            .body("Close it first, then try again: removing files an app is using can lose its work or crash it.")
            .close_response("close")
            .build();
        dialog.add_response("close", "OK");
        dialog.present(Some(&self.window));
        true
    }

    /// Removes something with its package manager: after a dry run (apt)
    /// and a confirmation listing exactly what goes, runs `command` behind
    /// one password prompt (`pkexec`), then scans again. `owner` is the
    /// key of the app being removed, held back while it's open.
    pub fn run(self: &Rc<Self>, what: &str, command: &Command, owner: Option<&str>) {
        if self.removing.get() {
            self.toast("Another removal is still running");
            return;
        }
        if self.held_back(owner) {
            return;
        }
        let (weak, what, command) = (Rc::downgrade(self), what.to_owned(), command.clone());
        glib::spawn_future_local(async move {
            // What apt would remove, as it works it out.
            let apt_steps: Vec<Vec<String>> =
                command.steps.iter().filter(|s| s.first().is_some_and(|p| p == "apt-get")).map(|s| s[1..].to_vec()).collect();
            let simulated = gio::spawn_blocking(move || -> std::io::Result<Vec<String>> {
                let mut all = Vec::new();
                for args in &apt_steps {
                    all.extend(kairo_apps::dpkg::simulate(args)?);
                }
                Ok(all)
            })
            .await;
            let Some(m) = weak.upgrade() else { return };
            let packages = match simulated {
                Ok(Ok(packages)) => packages,
                Ok(Err(e)) => return m.failed(&what, &format!("apt's dry run failed: {e}")),
                Err(_) => return m.failed(&what, "apt's dry run stopped unexpectedly"),
            };
            m.confirm_run(&what, &command, &packages);
        });
    }

    fn confirm_run(self: &Rc<Self>, what: &str, command: &Command, packages: &[String]) {
        let mut body = String::new();
        if !packages.is_empty() {
            body.push_str(&format!(
                "apt removes {} package{}: {}.\n\n",
                packages.len(),
                if packages.len() == 1 { "" } else { "s" },
                packages.join(", ")
            ));
        }
        body.push_str(&format!("Kairo runs:\n{}", command.display()));
        if command.root {
            body.push_str("\n\nYou'll be asked for your password.");
        }
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Remove {what}?"))
            .body(body)
            .default_response("cancel")
            .close_response("cancel")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("remove", "Remove");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        let (weak, what, command) = (Rc::downgrade(self), what.to_owned(), command.clone());
        dialog.choose(&self.window, gio::Cancellable::NONE, move |response| {
            if let (true, Some(m)) = (response == "remove", weak.upgrade()) {
                m.execute(what, command);
            }
        });
    }

    fn execute(self: &Rc<Self>, what: String, command: Command) {
        let script = command.script();
        let mut argv: Vec<&std::ffi::OsStr> = Vec::new();
        if command.root {
            argv.push(std::ffi::OsStr::new("pkexec"));
        }
        argv.extend(["sh", "-c", script.as_str()].map(std::ffi::OsStr::new));
        let process = match gio::Subprocess::newv(
            &argv,
            gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_MERGE,
        ) {
            Ok(process) => process,
            Err(e) => return self.failed(&what, e.message()),
        };
        self.removing.set(true);
        self.busy_label.set_label(&if command.root {
            format!("Removing {what}… Enter your password when asked.")
        } else {
            format!("Removing {what}…")
        });
        self.busy.set_reveal_child(true);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let output = process.communicate_utf8_future(None).await;
            let Some(m) = weak.upgrade() else { return };
            m.removing.set(false);
            m.busy.set_reveal_child(false);
            let log = output.ok().and_then(|(out, _)| out).map(|o| o.to_string()).unwrap_or_default();
            match process.exit_status() {
                0 => {
                    m.toast(&format!("Removed {what}"));
                    m.back_to_list();
                    m.rescan();
                }
                // pkexec: the password prompt was dismissed or failed.
                126 | 127 if command.root => m.toast("Not removed: no password given"),
                _ => {
                    let tail: Vec<&str> = log.lines().rev().take(12).collect();
                    let tail: Vec<&str> = tail.into_iter().rev().collect();
                    m.failed(&what, &tail.join("\n"));
                    m.rescan();
                }
            }
        });
    }

    fn failed(&self, what: &str, detail: &str) {
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Couldn't remove {what}"))
            .body(detail)
            .close_response("close")
            .build();
        dialog.add_response("close", "Close");
        dialog.present(Some(&self.window));
    }

    /// Asks, then moves `paths` to the Trash. `what` names them in the
    /// question ("VLC's settings and data"); `owner` is the key of the app
    /// they belong to, held back while it's open.
    pub fn trash(self: &Rc<Self>, what: &str, paths: Vec<PathBuf>, note: Option<&str>, owner: Option<&str>) {
        if self.held_back(owner) {
            return;
        }
        // Only what's inside the home folder, and never the folder itself.
        let paths: Vec<PathBuf> =
            paths.into_iter().filter(|p| p.starts_with(&self.home) && *p != self.home).collect();
        if paths.is_empty() {
            return;
        }
        let bytes: u64 = {
            let scan = self.scan.borrow();
            let all = scan.iter().flat_map(|s| {
                s.apps
                    .iter()
                    .flat_map(|a| &a.locations)
                    .chain(s.leftovers.iter().flat_map(|l| &l.locations))
                    .chain(s.tools.iter().flat_map(|t| &t.locations))
            });
            all.filter(|l| paths.contains(&l.path)).map(|l| l.bytes).sum()
        };
        let listing = paths.iter().map(|p| self.display_path(p)).collect::<Vec<_>>().join("\n");
        let mut body = format!("{listing}\n\n{} in all.", format_size(bytes));
        if let Some(note) = note {
            body.push_str("\n\n");
            body.push_str(note);
        }
        body.push_str("\n\nYou can restore them from the Trash. The space is freed when the Trash is emptied.");
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Move {what} to the Trash?"))
            .body(body)
            .default_response("cancel")
            .close_response("cancel")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("trash", "Move to Trash");
        dialog.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
        let weak = Rc::downgrade(self);
        dialog.choose(&self.window, gio::Cancellable::NONE, move |response| {
            if response != "trash" {
                return;
            }
            if let Some(m) = weak.upgrade() {
                m.move_to_trash(paths);
            }
        });
    }

    fn move_to_trash(self: &Rc<Self>, paths: Vec<PathBuf>) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut moved = Vec::new();
            let mut failed = Vec::new();
            for path in paths {
                // Gone already (removed by its package manager meanwhile).
                if path.symlink_metadata().is_err() {
                    moved.push(path);
                    continue;
                }
                match gio::File::for_path(&path).trash_future(glib::Priority::DEFAULT).await {
                    Ok(()) => moved.push(path),
                    Err(e) => failed.push((path, e.message().to_owned())),
                }
            }
            let Some(m) = weak.upgrade() else { return };
            if let Some(scan) = m.scan.borrow_mut().as_mut() {
                for path in &moved {
                    scan.remove_location(path);
                }
            }
            m.save();
            match failed.first() {
                None => m.toast(&format!(
                    "Moved {} item{} to the Trash",
                    moved.len(),
                    plural(moved.len())
                )),
                Some((path, error)) => m.toast(&format!("Couldn't move {}: {error}", m.display_path(path))),
            }
            m.back_to_list();
            m.rebuild();
            // The list is current already; a scan catches what else changed.
            m.rescan();
        });
    }

    /// Opens a folder, or the folder holding a file, in the file manager.
    pub fn show_in_files(&self, path: &Path) {
        let file = gio::File::for_path(path);
        let launcher = gtk::FileLauncher::new(Some(&file));
        let weak = self.toasts.downgrade();
        let done = move |result: Result<(), glib::Error>| {
            if let (Err(e), Some(toasts)) = (result, weak.upgrade()) {
                toasts.add_toast(adw::Toast::new(e.message()));
            }
        };
        if path.is_dir() {
            launcher.launch(Some(&self.window), gio::Cancellable::NONE, done);
        } else {
            launcher.open_containing_folder(Some(&self.window), gio::Cancellable::NONE, done);
        }
    }

    pub fn display_path(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }
}

pub fn runtimes_title(source: Source) -> String {
    format!("{} runtimes", source.label())
}

pub fn format_size(bytes: u64) -> String {
    glib::format_size(bytes).to_string()
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// An app's icon: a theme name or a file, else a generic one.
pub fn app_icon(icon: Option<&str>, size: i32) -> gtk::Image {
    let image = match icon {
        Some(path) if path.starts_with('/') && Path::new(path).is_file() => gtk::Image::from_file(path),
        Some(name)
            if gdk::Display::default()
                .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(name)) =>
        {
            gtk::Image::from_icon_name(name)
        }
        _ => gtk::Image::from_icon_name("kairo-app-manager-muted"),
    };
    image.set_pixel_size(size);
    image
}

/// Within the last 30 days.
pub fn recently(modified: i64) -> bool {
    now() - modified < 30 * 24 * 3600
}

fn now() -> i64 {
    glib::real_time() / 1_000_000
}

/// "just now", "5 minutes ago", "3 days ago", "4 months ago".
pub fn ago(seconds: i64) -> String {
    if seconds <= 0 {
        return "at an unknown time".to_owned();
    }
    let elapsed = u64::try_from(now() - seconds).unwrap_or(0);
    let (n, unit) = match elapsed {
        0..60 => return "just now".to_owned(),
        60..3600 => (elapsed / 60, "minute"),
        3600..86_400 => (elapsed / 3600, "hour"),
        86_400..2_592_000 => (elapsed / 86_400, "day"),
        2_592_000..31_536_000 => (elapsed / 2_592_000, "month"),
        _ => (elapsed / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}
