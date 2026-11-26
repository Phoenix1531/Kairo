//! Power Rename: pick files (or bring them from the file manager), set the
//! rules, check the live preview, rename. The last batch can be undone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use kairo_rename::{Case, Change, File, Part, Rules};

/// Nautilus runs the scripts in this folder from its right-click menu.
const NAUTILUS_SCRIPT: &str = "nautilus/scripts/Rename with Kairo";

struct Renamer {
    window: adw::ApplicationWindow,
    find: adw::EntryRow,
    replace: adw::EntryRow,
    regex: adw::SwitchRow,
    match_case: adw::SwitchRow,
    part: adw::ComboRow,
    case: adw::ComboRow,
    start: adw::SpinRow,
    /// Indices into `changes`, as strings.
    items: gtk::StringList,
    stack: gtk::Stack,
    summary: gtk::Label,
    rename: gtk::Button,
    undo: gtk::Button,
    toasts: adw::ToastOverlay,
    files: RefCell<Vec<File>>,
    changes: RefCell<Vec<Change>>,
    /// The last batch renamed, to undo.
    done: RefCell<Vec<(PathBuf, PathBuf)>>,
}

thread_local! {
    /// The open window, if any.
    static OPEN: RefCell<Option<Rc<Renamer>>> = const { RefCell::new(None) };
}

/// Opens Power Rename, adding `paths` to the files in an open window.
pub fn present(app: &adw::Application, paths: Vec<PathBuf>) {
    let renamer = OPEN.with(|o| o.borrow().clone()).unwrap_or_else(|| Renamer::build(app));
    renamer.add(paths);
    renamer.window.present();
}

impl Renamer {
    fn build(app: &adw::Application) -> Rc<Renamer> {
        let find = adw::EntryRow::builder().title("Find").build();
        let replace = adw::EntryRow::builder().title("Replace with").build();
        let regex = adw::SwitchRow::builder()
            .title("Regular expression")
            .subtitle("Use $1 in the replacement for a group")
            .build();
        let match_case = adw::SwitchRow::builder().title("Match case").build();
        let text = adw::PreferencesGroup::builder()
            .title("Text")
            .description("Leave Find empty to replace the whole name.")
            .build();
        for row in [find.upcast_ref::<gtk::Widget>(), replace.upcast_ref(), regex.upcast_ref(), match_case.upcast_ref()] {
            text.add(row);
        }

        let part = adw::ComboRow::builder()
            .title("Apply to")
            .model(&gtk::StringList::new(&["Name", "Extension", "Name and extension"]))
            .build();
        let case = adw::ComboRow::builder()
            .title("Change case")
            .model(&gtk::StringList::new(&["Keep", "lowercase", "UPPERCASE", "Title Case", "Sentence case"]))
            .build();
        let start = adw::SpinRow::builder()
            .title("Numbers start at")
            .adjustment(&gtk::Adjustment::new(1.0, 0.0, 1_000_000.0, 1.0, 10.0, 0.0))
            .build();
        let options = adw::PreferencesGroup::builder().title("Options").build();
        options.add(&part);
        options.add(&case);
        options.add(&start);

        let tokens = adw::PreferencesGroup::builder().title("In the replacement").build();
        for (token, meaning) in [
            ("{n}", "A number per file: 1, 2, 3"),
            ("{n:3}", "The same, padded: 001, 002"),
            ("{name}", "The original name"),
            ("{date}", "The date it was last changed"),
        ] {
            let row = adw::ActionRow::builder().title(token).subtitle(meaning).css_classes(["property"]).build();
            tokens.add(&row);
        }

        let side = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        side.append(&text);
        side.append(&options);
        side.append(&tokens);
        let side_scroller = gtk::ScrolledWindow::builder()
            .child(&side)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(360)
            .build();

        // The preview.
        let items = gtk::StringList::new(&[]);
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::builder()
            .model(&gtk::NoSelection::new(Some(items.clone())))
            .factory(&factory)
            .css_classes(["rename-list"])
            .build();
        let list_scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .build();
        let add_first = gtk::Button::builder()
            .label("Add Files…")
            .halign(gtk::Align::Center)
            .css_classes(["suggested-action", "pill"])
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("kairo-power-rename")
            .title("Add files to rename")
            .description("Drop them here, add them with the button, or right-click files in Files → Scripts → Rename with Kairo.")
            .child(&add_first)
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&empty, Some("empty"));
        stack.add_named(&list_scroller, Some("list"));

        let summary = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["dim-label"]).build();
        let undo = gtk::Button::builder().label("Undo").visible(false).build();
        let rename = gtk::Button::builder()
            .label("Rename")
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let footer = gtk::Box::builder()
            .spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(12)
            .margin_end(12)
            .build();
        footer.append(&summary);
        footer.append(&undo);
        footer.append(&rename);

        let preview = gtk::Box::new(gtk::Orientation::Vertical, 0);
        preview.append(&stack);
        preview.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        preview.append(&footer);

        let panes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        panes.append(&side_scroller);
        panes.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        panes.append(&preview);

        let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("Add files").build();
        let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text("Clear the list").build();
        let header = adw::HeaderBar::new();
        header.pack_start(&add);
        header.pack_start(&clear);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&panes));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&toasts));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Power Rename")
            .default_width(1000)
            .default_height(640)
            .content(&view)
            .build();

        let renamer = Rc::new(Renamer {
            window: window.clone(),
            find,
            replace,
            regex,
            match_case,
            part,
            case,
            start,
            items,
            stack,
            summary,
            rename,
            undo,
            toasts,
            files: RefCell::new(Vec::new()),
            changes: RefCell::new(Vec::new()),
            done: RefCell::new(Vec::new()),
        });
        renamer.connect(&factory, &[&add, &add_first], &clear);
        // Development aid: start with rules, as `find|replace`.
        #[cfg(debug_assertions)]
        if let Some((find, replace)) = std::env::var("KAIRO_RENAME_RULES").ok().as_deref().and_then(|r| r.split_once('|')) {
            renamer.find.set_text(find);
            renamer.replace.set_text(replace);
        }
        OPEN.with(|o| o.replace(Some(renamer.clone())));
        window.connect_close_request(|_| {
            OPEN.with(|o| o.take());
            glib::Propagation::Proceed
        });
        renamer
    }

    fn connect(self: &Rc<Self>, factory: &gtk::SignalListItemFactory, adds: &[&gtk::Button], clear: &gtk::Button) {
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            // A tiny natural width, so the two names split the row evenly.
            let old = gtk::Label::builder().xalign(0.0).hexpand(true).max_width_chars(1).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
            let arrow = gtk::Image::from_icon_name("go-next-symbolic");
            arrow.add_css_class("dim-label");
            let new = gtk::Label::builder().xalign(0.0).hexpand(true).max_width_chars(1).ellipsize(gtk::pango::EllipsizeMode::Middle).build();
            let names = gtk::Box::builder().spacing(10).build();
            names.append(&old);
            names.append(&arrow);
            names.append(&new);
            let problem = gtk::Label::builder().xalign(0.0).css_classes(["caption", "error"]).build();
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(2)
                .css_classes(["rename-row"])
                .build();
            row.append(&names);
            row.append(&problem);
            item.set_child(Some(&row));
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let (Some(item), Some(r)) = (item.downcast_ref::<gtk::ListItem>(), weak.upgrade()) else { return };
            let Some(row) = item.child() else { return };
            let names = row.first_child().expect("names");
            let old = names.first_child().and_downcast::<gtk::Label>().expect("old");
            let new = names.last_child().and_downcast::<gtk::Label>().expect("new");
            let problem = row.last_child().and_downcast::<gtk::Label>().expect("problem");
            let Some(index) = r.items.string(item.position()).and_then(|s| s.parse::<usize>().ok()) else { return };
            let changes = r.changes.borrow();
            let Some(change) = changes.get(index) else { return };
            let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            old.set_label(&name(&change.from));
            old.set_tooltip_text(Some(&change.from.to_string_lossy()));
            new.set_label(&if change.changes() { name(&change.to) } else { "Unchanged".to_owned() });
            new.set_css_classes(match (change.changes(), change.problem) {
                (false, _) => &["dim-label"],
                (true, Some(_)) => &["error"],
                (true, None) => &["accent"],
            });
            problem.set_label(change.problem.map_or("", |p| p.describe()));
            problem.set_visible(change.problem.is_some() && change.changes());
        });

        let weak = Rc::downgrade(self);
        let refresh = move || {
            if let Some(r) = weak.upgrade() {
                r.refresh();
            }
        };
        for entry in [&self.find, &self.replace] {
            let refresh = refresh.clone();
            entry.connect_changed(move |_| refresh());
        }
        for switch in [&self.regex, &self.match_case] {
            let refresh = refresh.clone();
            switch.connect_active_notify(move |_| refresh());
        }
        for combo in [&self.part, &self.case] {
            let refresh = refresh.clone();
            combo.connect_selected_notify(move |_| refresh());
        }
        self.start.connect_value_notify(move |_| refresh());

        for add in adds {
            let weak = Rc::downgrade(self);
            add.connect_clicked(move |_| {
                if let Some(r) = weak.upgrade() {
                    r.choose_files();
                }
            });
        }
        let weak = Rc::downgrade(self);
        clear.connect_clicked(move |_| {
            if let Some(r) = weak.upgrade() {
                r.files.borrow_mut().clear();
                r.refresh();
            }
        });
        let weak = Rc::downgrade(self);
        self.rename.connect_clicked(move |_| {
            if let Some(r) = weak.upgrade() {
                r.apply();
            }
        });
        let weak = Rc::downgrade(self);
        self.undo.connect_clicked(move |_| {
            if let Some(r) = weak.upgrade() {
                r.undo();
            }
        });

        // Files dropped from the file manager.
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let (Some(r), Ok(list)) = (weak.upgrade(), value.get::<gdk::FileList>()) else { return false };
            r.add(list.files().iter().filter_map(|f| f.path()).collect());
            true
        });
        self.window.add_controller(drop);
    }

    fn choose_files(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder().title("Add Files to Rename").modal(true).build();
        let weak = Rc::downgrade(self);
        dialog.open_multiple(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let (Some(r), Ok(files)) = (weak.upgrade(), result) else { return };
            let paths = (0..files.n_items())
                .filter_map(|i| files.item(i).and_downcast::<gio::File>())
                .filter_map(|f| f.path())
                .collect();
            r.add(paths);
        });
    }

    /// Adds files not in the list yet, in name order.
    fn add(&self, mut paths: Vec<PathBuf>) {
        paths.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        {
            let mut files = self.files.borrow_mut();
            for path in paths {
                if path.symlink_metadata().is_err() || files.iter().any(|f| f.path == path) {
                    continue;
                }
                let date = path
                    .symlink_metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .and_then(|d| glib::DateTime::from_unix_local(d.as_secs() as i64).ok())
                    .and_then(|d| d.format("%Y-%m-%d").ok())
                    .map(String::from)
                    .unwrap_or_default();
                files.push(File { path, date });
            }
        }
        self.refresh();
    }

    fn rules(&self) -> Rules {
        Rules {
            find: self.find.text().into(),
            replace: self.replace.text().into(),
            regex: self.regex.is_active(),
            match_case: self.match_case.is_active(),
            part: match self.part.selected() {
                1 => Part::Extension,
                2 => Part::Both,
                _ => Part::Name,
            },
            case: match self.case.selected() {
                1 => Case::Lower,
                2 => Case::Upper,
                3 => Case::Title,
                4 => Case::Sentence,
                _ => Case::Keep,
            },
            start: self.start.value() as u64,
        }
    }

    /// Plans again and redraws the preview.
    fn refresh(&self) {
        let files = self.files.borrow();
        let plan = kairo_rename::plan(&files, &self.rules(), |p| p.symlink_metadata().is_ok());
        let error = match plan {
            Ok(changes) => {
                self.changes.replace(changes);
                self.find.remove_css_class("error");
                None
            }
            Err(e) => {
                // Keep showing names unchanged while the pattern is half typed.
                self.changes.replace(
                    files.iter().map(|f| Change { from: f.path.clone(), to: f.path.clone(), problem: None }).collect(),
                );
                self.find.add_css_class("error");
                Some(e.0)
            }
        };
        let changes = self.changes.borrow();
        let indices: Vec<String> = (0..changes.len()).map(|i| i.to_string()).collect();
        let refs: Vec<&str> = indices.iter().map(String::as_str).collect();
        self.items.splice(0, self.items.n_items(), &refs);
        self.stack.set_visible_child_name(if files.is_empty() { "empty" } else { "list" });

        let ready = changes.iter().filter(|c| c.ready()).count();
        let problems = changes.iter().filter(|c| c.changes() && c.problem.is_some()).count();
        let text = match (error, files.len()) {
            (Some(_), _) => "The regular expression isn't complete".to_owned(),
            (None, 0) => String::new(),
            (None, total) if problems > 0 => {
                format!("{ready} of {total} will be renamed · {problems} can't be (shown in red)")
            }
            (None, total) => format!("{ready} of {total} will be renamed"),
        };
        self.summary.set_label(&text);
        self.rename.set_sensitive(ready > 0);
        self.rename.set_label(&if ready > 0 { format!("Rename {ready}") } else { "Rename".to_owned() });
    }

    fn apply(&self) {
        let outcome = kairo_rename::apply(&self.changes.borrow());
        // The list follows the files to their new names.
        let done = outcome.done.clone();
        for file in self.files.borrow_mut().iter_mut() {
            if let Some((_, to)) = done.iter().find(|(from, _)| *from == file.path) {
                file.path = to.clone();
            }
        }
        self.report(&outcome, "Renamed");
        self.undo.set_visible(!outcome.done.is_empty());
        self.done.replace(outcome.done);
        self.refresh();
    }

    fn undo(&self) {
        let done = self.done.take();
        let outcome = kairo_rename::undo(&done);
        for file in self.files.borrow_mut().iter_mut() {
            if let Some((original, _)) = done.iter().find(|(_, to)| *to == file.path) {
                file.path = original.clone();
            }
        }
        self.report(&outcome, "Put back");
        self.undo.set_visible(false);
        self.refresh();
    }

    fn report(&self, outcome: &kairo_rename::Outcome, verb: &str) {
        let n = outcome.done.len();
        let message = match outcome.failed.first() {
            None => format!("{verb} {n} file{}", if n == 1 { "" } else { "s" }),
            Some((path, error)) => format!(
                "{verb} {n}; couldn't rename {}: {error}",
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ),
        };
        self.toasts.add_toast(adw::Toast::new(&message));
    }
}

/// Adds or removes "Rename with Kairo" in Files' right-click Scripts menu,
/// following whether Power Rename is on.
pub fn sync_file_manager(enabled: bool) {
    let path = glib::user_data_dir().join(NAUTILUS_SCRIPT);
    if !enabled {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let script = "#!/bin/sh\n# Added by Kairo: opens the selected files in Power Rename.\nexec kairo-ui --rename \"$@\"\n";
    if std::fs::read_to_string(&path).is_ok_and(|s| s == script) {
        return;
    }
    let write = || -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, script)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
    };
    if let Err(e) = write() {
        eprintln!("kairo: adding the Files script: {e}");
    }
}
