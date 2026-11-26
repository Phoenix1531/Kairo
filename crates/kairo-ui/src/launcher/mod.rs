//! Quick Launcher: one box to open apps, files and folders, do sums, run
//! commands (after `>`) and search the web.

mod calc;
mod files;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

const WINDOW_NAME: &str = "kairo-launcher";
const MAX_APPS: usize = 7;
const MAX_FILES: usize = 6;

#[derive(Clone)]
enum Hit {
    App(gio::AppInfo),
    Sum(String),
    File(PathBuf),
    Command(String),
    Web(String),
}

struct Launcher {
    window: adw::ApplicationWindow,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    results: gtk::ScrolledWindow,
    stack: gtk::Stack,
    hint: gtk::Label,
    apps: Vec<gio::AppInfo>,
    hits: RefCell<Vec<Hit>>,
    home: PathBuf,
}

thread_local! {
    /// The open launcher, for the file index to update when it's ready.
    static OPEN: RefCell<std::rc::Weak<Launcher>> = const { RefCell::new(std::rc::Weak::new()) };
}

pub fn present(app: &adw::Application) {
    let home = glib::home_dir();
    files::refresh(home.clone(), || {
        // Files typed for before the index was ready show up now.
        if let Some(l) = OPEN.with_borrow(|o| o.upgrade()) {
            if !l.hits.borrow().iter().any(|h| matches!(h, Hit::File(_))) {
                l.update();
            }
        }
    });
    if let Some(window) = app.windows().into_iter().find(|w| w.widget_name() == WINDOW_NAME) {
        window.present();
        return;
    }

    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search apps, files and folders")
        .hexpand(true)
        .css_classes(["launcher-search"])
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["launcher-list"])
        .build();
    let results = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    // While the box is empty: what it can do.
    let tips = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["launcher-list", "launcher-tips"])
        .build();
    for (icon, title, example) in [
        ("view-app-grid-symbolic", "Apps", "Type part of a name: “fire” for Firefox"),
        ("folder-symbolic", "Files and folders", "Anything in your home folder, by name"),
        ("accessories-calculator-symbolic", "Sums", "12*4, 15% of 80 as 80*15%, sqrt(2)"),
        ("utilities-terminal-symbolic", "Commands", "> then a command runs it in a terminal"),
        ("web-browser-symbolic", "The web", "The last result searches the web"),
    ] {
        tips.append(&tip_row(icon, title, example));
    }
    let stack = gtk::Stack::new();
    stack.add_named(&tips, Some("tips"));
    stack.add_named(&results, Some("results"));
    let hint = gtk::Label::builder()
        .label("Type an app or file name · 12*4 for sums · > to run a command")
        .xalign(0.0)
        .css_classes(["picker-hint"])
        .build();
    let footer = gtk::Box::builder().css_classes(["picker-footer"]).build();
    footer.append(&hint);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&search);
    content.append(&stack);
    content.append(&footer);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Quick Launcher")
        // A fixed size: Mutter doesn't grow a window when results appear.
        .default_width(640)
        .default_height(480)
        .resizable(false)
        .content(&content)
        .build();
    window.set_widget_name(WINDOW_NAME);
    window.add_css_class("launcher");

    let mut apps: Vec<gio::AppInfo> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect();
    apps.sort_by_key(|a| a.display_name().to_lowercase());
    let launcher = Rc::new(Launcher {
        window: window.clone(),
        search,
        list,
        results,
        stack,
        hint,
        apps,
        hits: RefCell::new(Vec::new()),
        home,
    });
    launcher.connect();
    OPEN.with_borrow_mut(|o| *o = Rc::downgrade(&launcher));
    crate::widgets::close_on_focus_loss(&window);
    window.present();
    launcher.search.grab_focus();
    // Development aid: start with a query (Broadway previews can't type).
    #[cfg(debug_assertions)]
    if let Ok(query) = std::env::var("KAIRO_LAUNCHER_QUERY") {
        launcher.search.set_text(&query);
    }
    // The launcher owns itself for as long as the window is open.
    let holder = RefCell::new(Some(launcher));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
}

impl Launcher {
    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(l) = weak.upgrade() {
                l.update();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(l) = weak.upgrade() {
                let index = l.list.selected_row().map_or(0, |r| r.index().max(0) as usize);
                l.open(index);
            }
        });
        let weak = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(l) = weak.upgrade() {
                l.open(row.index().max(0) as usize);
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |_| {
            if let Some(l) = weak.upgrade() {
                l.window.close();
            }
        });
        // Up and Down move through the results while typing.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(l) = weak.upgrade() else { return glib::Propagation::Proceed };
            let step = match key {
                gdk::Key::Down => 1,
                gdk::Key::Up => -1,
                gdk::Key::Escape => {
                    l.window.close();
                    return glib::Propagation::Stop;
                }
                _ => return glib::Propagation::Proceed,
            };
            let count = l.hits.borrow().len() as i32;
            if count > 0 {
                let current = l.list.selected_row().map_or(0, |r| r.index());
                let next = (current + step).rem_euclid(count);
                if let Some(row) = l.list.row_at_index(next) {
                    l.list.select_row(Some(&row));
                    // Keep the selection in view; typing stays in the box.
                    if let Some(top) = row.compute_point(&l.list, &gtk::graphene::Point::zero()) {
                        let top = f64::from(top.y());
                        l.results.vadjustment().clamp_page(top, top + f64::from(row.height()));
                    }
                }
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    /// What `query` finds, best first.
    fn find(&self, query: &str) -> Vec<Hit> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        if let Some(command) = query.strip_prefix('>') {
            let command = command.trim();
            return if command.is_empty() { Vec::new() } else { vec![Hit::Command(command.to_owned())] };
        }
        let mut hits = Vec::new();
        if let Some(value) = calc::evaluate(query) {
            hits.push(Hit::Sum(calc::format(value)));
        }
        let needle = query.to_lowercase();
        let mut apps: Vec<(u8, &gio::AppInfo)> =
            self.apps.iter().filter_map(|a| app_score(a, &needle).map(|s| (s, a))).collect();
        apps.sort_by_key(|(score, a)| (*score, a.display_name().len()));
        hits.extend(apps.into_iter().take(MAX_APPS).map(|(_, a)| Hit::App(a.clone())));
        hits.extend(files::search(query, MAX_FILES).into_iter().map(Hit::File));
        hits.push(Hit::Web(query.to_owned()));
        hits
    }

    fn update(&self) {
        let hits = self.find(&self.search.text());
        self.list.remove_all();
        for hit in &hits {
            self.list.append(&self.row(hit));
        }
        if let Some(first) = self.list.row_at_index(0) {
            self.list.select_row(Some(&first));
        }
        self.stack.set_visible_child_name(if hits.is_empty() { "tips" } else { "results" });
        self.hint.set_label(match hits.first() {
            None => "Type an app or file name · 12*4 for sums · > to run a command",
            Some(Hit::Sum(_)) => "Enter copies the answer · ↑↓ to choose · Esc closes",
            Some(Hit::Command(_)) => "Enter runs it in a terminal · Esc closes",
            Some(_) => "Enter opens · ↑↓ to choose · Esc closes",
        });
        self.hits.replace(hits);
    }

    fn row(&self, hit: &Hit) -> gtk::ListBoxRow {
        let (icon, title, subtitle): (gio::Icon, String, String) = match hit {
            Hit::App(app) => (
                app.icon().unwrap_or_else(|| gio::ThemedIcon::new("application-x-executable").upcast()),
                app.display_name().into(),
                app.description().map_or_else(|| "App".to_owned(), String::from),
            ),
            Hit::Sum(value) => (
                gio::ThemedIcon::new("accessories-calculator-symbolic").upcast(),
                format!("= {value}"),
                "Press Enter to copy".to_owned(),
            ),
            Hit::File(path) => (
                file_icon(path),
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                self.display_dir(path),
            ),
            Hit::Command(command) => (
                gio::ThemedIcon::new("utilities-terminal-symbolic").upcast(),
                command.clone(),
                "Run in a terminal".to_owned(),
            ),
            Hit::Web(query) => (
                gio::ThemedIcon::new("web-browser-symbolic").upcast(),
                format!("Search the web for “{query}”"),
                "Opens your browser".to_owned(),
            ),
        };
        let image = gtk::Image::builder().gicon(&icon).pixel_size(32).build();
        let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        text.append(
            &gtk::Label::builder()
                .label(title)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["launcher-title"])
                .build(),
        );
        text.append(
            &gtk::Label::builder()
                .label(subtitle)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .css_classes(["caption", "dim-label"])
                .build(),
        );
        let body = gtk::Box::builder().spacing(12).css_classes(["launcher-row"]).build();
        body.append(&image);
        body.append(&text);
        gtk::ListBoxRow::builder().child(&body).build()
    }

    /// `path`'s folder, with the home folder as ~.
    fn display_dir(&self, path: &std::path::Path) -> String {
        let dir = path.parent().unwrap_or(path);
        match dir.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => dir.display().to_string(),
        }
    }

    fn open(&self, index: usize) {
        let Some(hit) = self.hits.borrow().get(index).cloned() else { return };
        let context = WidgetExt::display(&self.window).app_launch_context();
        let result = match hit {
            Hit::App(app) => app.launch(&[], Some(&context)).map_err(|e| e.to_string()),
            Hit::Sum(value) => {
                self.window.clipboard().set_text(&value);
                Ok(())
            }
            Hit::File(path) => {
                let uri = gio::File::for_path(&path).uri();
                gio::AppInfo::launch_default_for_uri(&uri, Some(&context)).map_err(|e| e.to_string())
            }
            Hit::Command(command) => run_in_terminal(&command),
            Hit::Web(query) => {
                let uri = format!("https://duckduckgo.com/?q={}", glib::Uri::escape_string(&query, None, false));
                gio::AppInfo::launch_default_for_uri(&uri, Some(&context)).map_err(|e| e.to_string())
            }
        };
        match result {
            Ok(()) => self.window.close(),
            Err(e) => self.hint.set_label(&format!("Couldn't open it: {e}")),
        }
    }
}

fn tip_row(icon: &str, title: &str, example: &str) -> gtk::ListBoxRow {
    let image = gtk::Image::builder().icon_name(icon).pixel_size(20).css_classes(["dim-label"]).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    text.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["launcher-title"]).build());
    text.append(&gtk::Label::builder().label(example).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    let body = gtk::Box::builder().spacing(14).css_classes(["launcher-row"]).build();
    body.append(&image);
    body.append(&text);
    gtk::ListBoxRow::builder().child(&body).activatable(false).build()
}

/// How well an app matches (lower is better), or `None`.
fn app_score(app: &gio::AppInfo, needle: &str) -> Option<u8> {
    let name = app.display_name().to_lowercase();
    if name.starts_with(needle) {
        return Some(0);
    }
    if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(needle)) {
        return Some(1);
    }
    if name.contains(needle) {
        return Some(2);
    }
    // Other names it goes by: "browser" finds Firefox, "code" VS Code.
    let desktop = app.downcast_ref::<gio::DesktopAppInfo>();
    let mut others: Vec<String> = desktop.map(|d| d.keywords().iter().map(|k| k.to_lowercase()).collect()).unwrap_or_default();
    others.extend(desktop.and_then(|d| d.generic_name()).map(|g| g.to_lowercase()));
    others.push(app.executable().to_string_lossy().to_lowercase());
    if others.iter().any(|o| o.contains(needle)) {
        return Some(3);
    }
    // Initials: "vsc" for Visual Studio Code.
    let initials: String = name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    (needle.len() >= 2 && initials.starts_with(needle)).then_some(4)
}

fn file_icon(path: &std::path::Path) -> gio::Icon {
    gio::File::for_path(path)
        .query_info("standard::icon", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
        .ok()
        .and_then(|info| info.icon())
        .unwrap_or_else(|| gio::ThemedIcon::new("text-x-generic").upcast())
}

/// Opens the user's terminal running `command`, left open afterwards so
/// its output can be read.
fn run_in_terminal(command: &str) -> Result<(), String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
    let script = format!("{command}; exec \"{shell}\"");
    // Each terminal's way of being given a command.
    let terminals: [(&str, &[&str]); 4] = [
        ("ptyxis", &["--"]),
        ("gnome-terminal", &["--"]),
        ("kgx", &["--"]),
        ("x-terminal-emulator", &["-e"]),
    ];
    let (program, flags) = terminals
        .iter()
        .find(|(p, _)| glib::find_program_in_path(p).is_some())
        .ok_or("no terminal app found")?;
    let mut argv: Vec<&std::ffi::OsStr> = vec![std::ffi::OsStr::new(program)];
    argv.extend(flags.iter().map(std::ffi::OsStr::new));
    argv.extend(["sh", "-c", script.as_str()].map(std::ffi::OsStr::new));
    gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE).map(|_| ()).map_err(|e| e.to_string())
}
