//! One operation's workspace. Always the same shape — files on the left,
//! settings on the right, one primary action below the settings — with only
//! the selected operation's controls. Files, processing and results all live
//! here, so every operation behaves the same way.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use kairo_filekit::Done;

use super::{ops, FileKit};

/// A queued file and its row.
struct Item {
    path: PathBuf,
    size: u64,
    row: gtk::ListBoxRow,
    detail: gtk::Label,
    action: gtk::Button,
    output: Rc<RefCell<Option<PathBuf>>>,
}

struct State {
    spec: &'static ops::Spec,
    items: RefCell<Vec<Item>>,
    files_stack: gtk::Stack,
    files_list: gtk::ListBox,
    count: gtk::Label,
    add_button: gtk::Button,
    clear: gtk::Button,
    total: gtk::Label,
    run: gtk::Button,
    /// The values behind every control.
    values: Rc<RunValues>,
    /// A run is in flight: the queue is frozen until it ends.
    running: Cell<bool>,
}

pub fn page(kit: &Rc<FileKit>, spec: &'static ops::Spec, pending: Vec<PathBuf>) -> gtk::Widget {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["filekit-ws"]).build();
    root.append(&top_bar(kit, spec));

    let body = gtk::Box::builder().spacing(0).vexpand(true).homogeneous(true).css_classes(["filekit-body"]).build();

    // Left: the file queue.
    let FilesColumn { column: files_col, stack: files_stack, list: files_list, count, add: add_button, clear, drop: drop_zone } =
        files_column(spec);
    body.append(&files_col);
    let clear_for_state = clear.clone();

    // Right: settings, the summary and the primary action.
    let settings = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(9).css_classes(["filekit-settings"]).build();
    let total = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["filekit-note"]).build();
    let run = gtk::Button::builder().label(spec.cta).sensitive(false).css_classes(["filekit-cta"]).build();

    let values = Rc::new(RunValues::build(spec, &settings));

    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(0).css_classes(["filekit-col"]).build();
    right.append(&section("SETTINGS"));
    right.append(
        &gtk::ScrolledWindow::builder()
            .child(&settings)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build(),
    );
    let action = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(7).css_classes(["filekit-action"]).build();
    action.append(&total);
    action.append(&run);
    right.append(&action);
    body.append(&right);
    root.append(&body);

    let state = Rc::new(State {
        spec,
        items: RefCell::new(Vec::new()),
        files_stack,
        files_list,
        count,
        add_button: add_button.clone(),
        clear: clear_for_state,
        total,
        run: run.clone(),
        values,
        running: Cell::new(false),
    });

    // The drop target covers the whole workspace, so files can land anywhere.
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let weak = Rc::downgrade(&state);
    drop.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else { return false };
        let paths: Vec<_> = files.files().iter().filter_map(|f| f.path()).collect();
        if let Some(state) = weak.upgrade() {
            state.add(paths);
        }
        true
    });
    root.add_controller(drop);

    {
        let button = &add_button;
        let weak = Rc::downgrade(&state);
        button.connect_clicked(move |button| {
            if let Some(state) = weak.upgrade() {
                state.choose(button);
            }
        });
    }
    // Clicking the empty drop zone does the same as the button below it.
    {
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_PRIMARY);
        let weak = Rc::downgrade(&state);
        let button = add_button.clone();
        // A click can't name the widget that opened the dialog, so the
        // chooser is parented to the window the drop zone lives in.
        click.connect_released(move |_, _, _, _| {
            if let Some(state) = weak.upgrade() {
                state.choose(&button);
            }
        });
        drop_zone.add_controller(click);
    }
    let weak = Rc::downgrade(&state);
    clear.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            state.clear();
        }
    });
    let weak = Rc::downgrade(&state);
    run.connect_clicked(move |_| {
        if let Some(state) = weak.upgrade() {
            state.start();
        }
    });

    // `add` refreshes too, and keeps its "Ignored …" note on screen.
    state.add(pending);

    // The widgets only hold weak references; this keeps the state alive
    // exactly as long as the workspace is on screen.
    let holder = RefCell::new(Some(state.clone()));
    root.connect_destroy(move |_| {
        holder.take();
    });

    // Development aid: press the primary action once the page is up.
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_FILEKIT_RUN").is_some() {
        let weak = Rc::downgrade(&state);
        glib::timeout_add_local_once(Duration::from_millis(400), move || {
            if let Some(state) = weak.upgrade() {
                state.start();
            }
        });
    }
    root.upcast()
}

/// The header: back, the operation's name and what it takes.
fn top_bar(kit: &Rc<FileKit>, spec: &'static ops::Spec) -> gtk::Box {
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Back to File Kit").css_classes(["filekit-icbtn"]).build();
    let kit = kit.clone();
    back.connect_clicked(move |_| kit.home());

    let title = gtk::Label::builder().label(spec.label).xalign(0.0).css_classes(["filekit-ws-title"]).build();
    let subtitle = gtk::Label::builder().label(spec.short).xalign(0.0).css_classes(["filekit-ws-sub"]).build();
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).hexpand(true).build();
    text.append(&title);
    text.append(&subtitle);

    let badge = gtk::Label::builder().label(spec.accept).css_classes(["filekit-accept"]).build();

    let bar = gtk::Box::builder().spacing(10).css_classes(["filekit-top"]).build();
    bar.append(&back);
    bar.append(&gtk::Image::builder().icon_name(spec.icon).pixel_size(16).css_classes(["filekit-ws-icon"]).build());
    bar.append(&text);
    bar.append(&badge);
    bar
}

/// The pieces of the left column: the column itself, the empty/list switch,
/// the list, its header's count label and buttons, and the empty drop zone
/// (which `page` makes clickable once the state it needs exists).
struct FilesColumn {
    column: gtk::Box,
    stack: gtk::Stack,
    list: gtk::ListBox,
    count: gtk::Label,
    add: gtk::Button,
    clear: gtk::Button,
    drop: gtk::Box,
}

/// The left column: the queue, its empty drop-target and the add button.
fn files_column(spec: &'static ops::Spec) -> FilesColumn {
    let count = gtk::Label::builder().xalign(0.0).css_classes(["filekit-meta"]).build();
    let header = gtk::Box::builder().spacing(8).build();
    header.append(&gtk::Label::builder().label("FILES").css_classes(["filekit-seclabel"]).build());
    header.append(&count);
    header.append(&gtk::Box::builder().hexpand(true).build());

    let clear = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Clear the list").css_classes(["filekit-icbtn", "small"]).build();
    header.append(&clear);

    let files_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["filekit-list"]).build();
    let queued = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(7).vexpand(true).build();
    queued.append(&gtk::ScrolledWindow::builder().child(&files_list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());

    let add_button = gtk::Button::builder().css_classes(["filekit-addbtn"]).build();
    queued.append(&add_button);

    let drop_zone = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .css_classes(["filekit-drop"])
        .build();
    drop_zone.append(&gtk::Image::builder().icon_name("kairo-upload").pixel_size(22).css_classes(["filekit-drop-icon"]).build());
    drop_zone.append(&gtk::Label::builder().label(format!("Drop {} here", spec.drop_label)).css_classes(["filekit-drop-title"]).build());
    drop_zone.append(
        &gtk::Label::builder()
            .label(spec.min_note)
            .css_classes(["filekit-note"])
            .build(),
    );

    let files_stack = gtk::Stack::builder().vexpand(true).build();
    files_stack.add_named(&drop_zone, Some("empty"));
    files_stack.add_named(&queued, Some("files"));

    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(9).css_classes(["filekit-col"]).build();
    column.append(&header);
    column.append(&files_stack);
    FilesColumn { column, stack: files_stack, list: files_list, count, add: add_button, clear, drop: drop_zone }
}

fn section(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(["filekit-seclabel"]).build()
}

/* ------------------------------------------------------------------ values */

/// The face of a slider: its label, range, start and unit.
struct Slider {
    label: &'static str,
    min: f64,
    max: f64,
    start: f64,
    suffix: Option<&'static str>,
}

/// Holds the current value behind each control, so `start` can build a
/// `Run` without walking the widget tree. Widgets write into the shared
/// cell; the store is cloned freely and every clone sees the same values.
#[derive(Clone)]
pub struct RunValues {
    values: Rc<RefCell<ops::Run>>,
}

impl RunValues {
    /// Builds the settings widgets for `spec` and returns the value store
    /// they write into.
    fn build(spec: &ops::Spec, parent: &gtk::Box) -> Self {
        let store = RunValues { values: Rc::new(RefCell::new(ops::Run::default())) };
        if spec.fields.is_empty() {
            parent.append(&gtk::Label::builder()
                .label("No settings — just add files and go.")
                .xalign(0.0)
                .wrap(true)
                .css_classes(["filekit-note"])
                .build());
            return store;
        }
        for field in spec.fields {
            store.add_field(parent, *field);
        }
        store
    }

    fn set(&self, change: impl FnOnce(&mut ops::Run)) {
        change(&mut self.values.borrow_mut());
    }

    /// The current values, cloned out for a run.
    pub fn snapshot(&self) -> ops::Run {
        self.values.borrow().clone()
    }

    fn add_field(&self, parent: &gtk::Box, field: ops::Field) {
        match field {
            ops::Field::Quality => {
                self.slider(parent, Slider { label: "QUALITY", min: 10.0, max: 100.0, start: 80.0, suffix: Some("%") }, |run, v| run.quality = v as u8);
            }
            ops::Field::EnhanceStrength => {
                self.slider(parent, Slider { label: "STRENGTH", min: 0.0, max: 100.0, start: 55.0, suffix: None }, |run, v| run.enhance_strength = v as u8);
            }
            ops::Field::Format => {
                self.segmented(parent, "OUTPUT FORMAT", &ops::FORMATS, 0, |run, i| run.format = i);
            }
            ops::Field::AlphaFormat => {
                self.segmented(parent, "OUTPUT FORMAT", &ops::ALPHA_FORMATS, 0, |run, i| run.format = i);
            }
            ops::Field::Scale => {
                self.segmented(parent, "SCALE", &ops::SCALES, 0, |run, i| run.scale = i);
            }
            ops::Field::SplitMode => {
                let modes = self.segmented(parent, "MODE", &ops::SPLITS, 0, |run, i| run.split_mode = i);
                let pages = gtk::Entry::builder().placeholder_text("Pages, e.g. 1-3, 5").visible(false).build();
                parent.append(&pages);
                let store = self.clone();
                pages.connect_changed(move |entry| store.set(|run| run.pages = ops::parse_pages(&entry.text())));
                show_for_mode(&modes, &[None, Some(pages.upcast())]);
                let note = gtk::Label::builder()
                    .label("Every page, own file\nsplits each page out on its own.\nExtract pages puts the pages you list into one new PDF.")
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["filekit-note"])
                    .build();
                parent.append(&note);
            }
            ops::Field::ImageOut => {
                self.segmented(parent, "FORMAT", &ops::IMAGE_OUTS, 0, |run, i| run.image_out = i);
            }
            ops::Field::Resize => {
                let modes = self.segmented(parent, "RESIZE BY", &ops::RESIZES, 0, |run, i| run.resize = i);
                self.size_inputs(parent, &modes);
            }
        }
    }

    /// A labelled 10–100 slider; `set` writes the value into the run.
    fn slider(&self, parent: &gtk::Box, face: Slider, set: fn(&mut ops::Run, f64)) {
        let Slider { label, min, max, start, suffix } = face;
        let head = gtk::Box::builder().spacing(8).build();
        head.append(&gtk::Label::builder().label(label).xalign(0.0).hexpand(true).css_classes(["filekit-flabel"]).build());
        let value = gtk::Label::builder().label(fmt_value(start, suffix)).css_classes(["filekit-fvalue"]).build();
        head.append(&value);
        parent.append(&head);

        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, 5.0);
        scale.set_value(start);
        scale.set_draw_value(false);
        scale.set_hexpand(true);
        parent.append(&scale);
        let suffix = suffix.map(str::to_owned);
        scale.connect_value_changed(move |scale| {
            value.set_label(&fmt_value(scale.value(), suffix.as_deref()));
        });
        let store = self.clone();
        scale.connect_value_changed(move |scale| store.set(|run| set(run, scale.value())));
    }

    /// A row of exclusive toggles; returns them so a field can follow the mode.
    fn segmented(&self, parent: &gtk::Box, label: &str, options: &[&str], start: usize, set: fn(&mut ops::Run, usize)) -> Vec<gtk::ToggleButton> {
        parent.append(&gtk::Label::builder().label(label).xalign(0.0).css_classes(["filekit-flabel"]).build());
        let group = gtk::Box::builder().spacing(3).css_classes(["filekit-seg"]).build();
        // The initial value, so `start` has it even if nothing is clicked.
        self.set(|run| set(run, start));
        let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
        for (i, text) in options.iter().enumerate() {
            let button = gtk::ToggleButton::builder().label(*text).active(i == start).css_classes(["filekit-segb"]).build();
            if let Some(first) = buttons.first() {
                button.set_group(Some(first));
            }
            group.append(&button);
            let store = self.clone();
            button.connect_toggled(move |button| {
                if button.is_active() {
                    store.set(|run| set(run, i));
                }
            });
            buttons.push(button);
        }
        parent.append(&group);

        // Development aid: switch to a mode the way a click would (Broadway
        // previews can't click reliably), before KAIRO_FILEKIT_RUN fires.
        #[cfg(debug_assertions)]
        if let Some(button) = std::env::var("KAIRO_FILEKIT_MODE").ok().and_then(|i| i.parse::<usize>().ok()).and_then(|i| buttons.get(i)) {
            let button = button.clone();
            glib::timeout_add_local_once(Duration::from_millis(200), move || button.set_active(true));
        }
        buttons
    }

    /// The inputs under RESIZE BY: one row per mode, only the chosen one shown.
    fn size_inputs(&self, parent: &gtk::Box, modes: &[gtk::ToggleButton]) {
        let spin = |max: f64, start: f64| {
            let spin = gtk::SpinButton::with_range(1.0, max, 1.0);
            spin.set_value(start);
            spin.set_width_chars(6);
            spin.add_css_class("filekit-spin");
            spin
        };
        let unit = |text: &str| gtk::Label::builder().label(text).css_classes(["filekit-note"]).build();
        let row = || gtk::Box::builder().spacing(8).build();

        let (width, height) = (spin(20000.0, 1280.0), spin(20000.0, 720.0));
        let size = row();
        size.append(&width);
        size.append(&gtk::Label::builder().label("×").css_classes(["filekit-x"]).build());
        size.append(&height);
        size.append(&unit("px"));
        let percent = spin(400.0, 100.0);
        let by_percent = row();
        by_percent.append(&percent);
        by_percent.append(&unit("%"));
        let side = spin(20000.0, 1280.0);
        let by_side = row();
        by_side.append(&side);
        by_side.append(&unit("px, longest side"));
        for row in [&size, &by_percent, &by_side] {
            parent.append(row);
        }
        show_for_mode(modes, &[Some(size.upcast()), Some(by_percent.upcast()), Some(by_side.upcast())]);

        let store = self.clone();
        width.connect_value_changed(move |spin| store.set(|run| run.width = spin.value() as u32));
        let store = self.clone();
        height.connect_value_changed(move |spin| store.set(|run| run.height = spin.value() as u32));
        let store = self.clone();
        percent.connect_value_changed(move |spin| store.set(|run| run.percent = spin.value() as u32));
        let store = self.clone();
        side.connect_value_changed(move |spin| store.set(|run| run.side = spin.value() as u32));
    }
}

/// Shows `widgets[i]` only while `modes[i]` is active (`None`: nothing to show).
fn show_for_mode(modes: &[gtk::ToggleButton], widgets: &[Option<gtk::Widget>]) {
    let widgets: Rc<Vec<Option<gtk::Widget>>> = Rc::new(widgets.to_vec());
    let show = move |active: usize| {
        for (i, widget) in widgets.iter().enumerate() {
            if let Some(widget) = widget {
                widget.set_visible(i == active);
            }
        }
    };
    if let Some(active) = modes.iter().position(|m| m.is_active()) {
        show(active);
    }
    for (i, mode) in modes.iter().enumerate() {
        let show = show.clone();
        mode.connect_toggled(move |mode| {
            if mode.is_active() {
                show(i);
            }
        });
    }
}

fn fmt_value(v: f64, suffix: Option<&str>) -> String {
    match suffix {
        Some(s) => format!("{v:.0}{s}"),
        None => format!("{v:.0}"),
    }
}

/* -------------------------------------------------------------- behaviour */

impl State {
    /// Queues the files among `paths` this operation takes, once each;
    /// anything else is counted and told to the user rather than silently
    /// dropped. Nothing is added while a run is in flight.
    fn add(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if self.running.get() {
            return;
        }
        let mut skipped = 0;
        for path in paths {
            if !path.is_file() || !self.spec.accepts(&path) {
                skipped += 1;
                continue;
            }
            if self.items.borrow().iter().any(|i| i.path == path) {
                continue;
            }
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let detail = gtk::Label::builder()
                .label(file_meta(&path, size))
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["filekit-file-meta"])
                .build();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
            text.append(&gtk::Label::builder().label(name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).css_classes(["filekit-file-name"]).build());
            text.append(&detail);
            let action = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Remove").css_classes(["filekit-file-rm"]).build();
            let line = gtk::Box::builder().spacing(9).css_classes(["filekit-file-row"]).build();
            line.append(&thumb(&path));
            line.append(&text);
            line.append(&action);
            let row = gtk::ListBoxRow::builder().child(&line).activatable(false).build();
            self.files_list.append(&row);

            let output: Rc<RefCell<Option<PathBuf>>> = Rc::default();
            let (weak, p, o) = (Rc::downgrade(self), path.clone(), output.clone());
            action.connect_clicked(move |button| {
                if let Some(output) = o.borrow().as_ref() {
                    let window = button.root().and_downcast::<gtk::Window>();
                    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(output)));
                    launcher.open_containing_folder(window.as_ref(), gio::Cancellable::NONE, |_| {});
                    return;
                }
                let Some(state) = weak.upgrade() else { return };
                state.remove(&p);
            });
            self.items.borrow_mut().push(Item { path, size, row, detail, action, output });
        }
        self.refresh();
        if skipped > 0 {
            self.total.set_label(&format!("Ignored {skipped} file{} — {}.", plural(skipped), self.spec.accept));
        }
    }

    fn remove(self: &Rc<Self>, path: &std::path::Path) {
        let mut items = self.items.borrow_mut();
        if let Some(i) = items.iter().position(|i| i.path == path) {
            let item = items.remove(i);
            self.files_list.remove(&item.row);
        }
        drop(items);
        self.refresh();
    }

    fn clear(self: &Rc<Self>) {
        self.files_list.remove_all();
        self.items.borrow_mut().clear();
        self.refresh();
    }

    /// Updates the queue's header, the empty/list switch and the action.
    fn refresh(self: &Rc<Self>) {
        let items = self.items.borrow();
        let count = items.len();
        let bytes: u64 = items.iter().map(|i| i.size).sum();
        self.files_stack.set_visible_child_name(if count == 0 { "empty" } else { "files" });
        if count == 0 {
            self.count.set_label("");
        } else {
            self.count.set_label(&format!("{count} file{} · {}", plural(count), glib::format_size(bytes)));
        }
        self.clear.set_sensitive(count > 0 && !self.running.get());
        self.add_button.set_label(if count == 0 { "Choose files" } else { "Add more files" });
        summary(self, count);
    }

    fn choose(self: &Rc<Self>, button: &gtk::Button) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(self.spec.accept));
        for pattern in self.spec.patterns {
            filter.add_pattern(pattern);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title(format!("Choose files for {}", self.spec.label)).filters(&filters).modal(true).build();
        let window = button.root().and_downcast::<gtk::Window>();
        // The panel must not close itself when the chooser takes focus.
        crate::notch::set_choosing(true);
        let weak = Rc::downgrade(self);
        let parent = window.clone();
        dialog.open_multiple(window.as_ref(), gio::Cancellable::NONE, move |result| {
            crate::notch::set_choosing(false);
            if let Some(window) = &parent {
                window.present();
            }
            if let (Ok(files), Some(state)) = (result, weak.upgrade()) {
                let paths = (0..files.n_items())
                    .filter_map(|i| files.item(i).and_downcast::<gio::File>()?.path())
                    .collect();
                state.add(paths);
            }
        });
    }

    /// Runs the operation: markers on every row, a progress label, then the
    /// per-file results as they arrive.
    fn start(self: &Rc<Self>) {
        let files: Vec<PathBuf> = self.items.borrow().iter().map(|i| i.path.clone()).collect();
        if files.len() < self.spec.min {
            self.total.set_label(&format!("Needs {}.", self.spec.min_note));
            return;
        }
        let run = self.values.snapshot();
        self.running.set(true);
        self.run.set_sensitive(false);
        self.clear.set_sensitive(false);
        self.add_button.set_sensitive(false);
        self.run.set_label("Working…");

        // Mark every row as queued, clearing a previous run's result.
        for item in self.items.borrow().iter() {
            item.detail.set_label(&format!("{} · queued", file_kind(&item.path)));
            item.detail.remove_css_class("filekit-file-good");
            item.detail.remove_css_class("filekit-file-bad");
            item.detail.add_css_class("filekit-file-meta");
        }

        let spec = self.spec;
        let (sender, receiver) = mpsc::channel::<(PathBuf, Result<Done, String>)>();
        std::thread::spawn(move || match &spec.run {
            ops::RunKind::Each(one) => {
                for file in files {
                    let result = one(&file, &run);
                    let _ = sender.send((file, result));
                }
            }
            ops::RunKind::Together(together) => {
                // One result for the whole queue, shown on every row.
                let result = together(&files, &run);
                for file in files {
                    let _ = sender.send((file, result.clone()));
                }
            }
        });

        let page = self.clone();
        let total = self.items.borrow().len();
        let mut done = 0usize;
        let mut saved = 0i64;
        let mut failed = 0usize;
        glib::timeout_add_local(Duration::from_millis(90), move || loop {
            match receiver.try_recv() {
                Ok((file, result)) => {
                    done += 1;
                    match result {
                        Ok(d) => {
                            saved += d.before as i64 - d.after as i64;
                            page.finished(&file, &d);
                        }
                        Err(e) => {
                            failed += 1;
                            page.failed(&file, &e);
                        }
                    }
                    page.run.set_label(&format!("Working… {done}/{total}"));
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    page.running.set(false);
                    page.run.set_sensitive(true);
                    page.clear.set_sensitive(true);
                    page.add_button.set_sensitive(true);
                    page.run.set_label(&format!("{} again", page.spec.cta));
                    page.total.set_label(&if failed > 0 {
                        format!("Done with {failed} error{}.", plural(failed))
                    } else if saved > 0 && page.spec.shows_saving() {
                        format!("Saved {} across {total} file{}.", glib::format_size(saved as u64), plural(total))
                    } else {
                        "Done. Originals untouched.".to_owned()
                    });
                    return glib::ControlFlow::Break;
                }
            }
        });
    }

    fn finished(&self, file: &std::path::Path, done: &Done) {
        let items = self.items.borrow();
        let Some(item) = items.iter().find(|i| i.path == file) else { return };
        let name = done.output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let save = done
            .saving()
            .filter(|_| self.spec.shows_saving())
            .map_or(String::new(), |s| format!(" · {} saved", fmt_percent(s)));
        item.detail.set_label(&format!("→ {name} · {}{save}", glib::format_size(done.after)));
        item.detail.remove_css_class("filekit-file-meta");
        item.detail.add_css_class("filekit-file-good");
        item.action.set_icon_name("folder-open-symbolic");
        item.action.set_tooltip_text(Some("Show in Files"));
        item.output.replace(Some(done.output.clone()));
    }

    fn failed(&self, file: &std::path::Path, message: &str) {
        let items = self.items.borrow();
        let Some(item) = items.iter().find(|i| i.path == file) else { return };
        item.detail.set_label(message);
        item.detail.remove_css_class("filekit-file-meta");
        item.detail.add_css_class("filekit-file-bad");
        // A previous run's output no longer stands for this row.
        item.action.set_icon_name("window-close-symbolic");
        item.action.set_tooltip_text(Some("Remove"));
        item.output.replace(None);
    }
}

/// The line above the primary action: what's queued and whether it's ready.
fn summary(state: &State, count: usize) {
    state.run.set_sensitive(count >= state.spec.min && !state.running.get());
    state.total.set_label(&match count {
        0 => String::new(),
        n if n < state.spec.min => format!("Needs {}.", state.spec.min_note),
        n => match &state.spec.run {
            // A join reads best as "3 files → one PDF", not "3 files ready".
            ops::RunKind::Together(_) if n > 1 => format!("{n} files → one {}", state.spec.join_noun),
            _ => format!("{n} file{} ready", plural(n)),
        },
    });
}

fn file_kind(path: &std::path::Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default()
}

fn file_meta(path: &std::path::Path, size: u64) -> String {
    let kind = file_kind(path);
    let size = glib::format_size(size).to_string();
    if kind.is_empty() { size } else { format!("{kind} · {size}") }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn fmt_percent(saving: f64) -> String {
    format!("{:.0}%", saving * 100.0)
}

/// A small preview: the picture scaled down off the main thread, or a file icon.
fn thumb(path: &std::path::Path) -> gtk::Widget {
    let kind = file_kind(path);
    if !matches!(kind.as_str(), "PNG" | "JPG" | "JPEG" | "WEBP") {
        return gtk::Image::builder()
            .icon_name("kairo-files")
            .pixel_size(30)
            .css_classes(["filekit-thumb"])
            .build()
            .upcast();
    }
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .width_request(34)
        .height_request(34)
        .css_classes(["filekit-thumb"])
        .build();
    let (weak_pic, path) = (picture.downgrade(), path.to_owned());
    glib::spawn_future_local(async move {
        let picture = weak_pic;
        let bytes = gio::spawn_blocking(move || {
            let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, 96, 96, true).ok()?;
            pixbuf.save_to_bufferv("png", &[]).ok()
        })
        .await
        .ok()
        .flatten();
        if let (Some(picture), Some(texture)) = (picture.upgrade(), bytes.and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok())) {
            picture.set_paintable(Some(&texture));
        }
    });
    picture.upcast()
}
