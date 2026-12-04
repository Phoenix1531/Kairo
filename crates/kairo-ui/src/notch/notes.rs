//! Notes: a list of notes beside the open one. Each has a title, a
//! checklist and free text, saved as you type.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use kairo_notch::notes::{Note, Notes};

/// Widgets of one todo row, so a single toggle doesn't rebuild the list.
#[derive(Clone)]
struct TodoRow {
    check: gtk::CheckButton,
    label: gtk::Label,
    /// Click the label to edit: swapped in place of it.
    entry: gtk::Entry,
    stack: gtk::Stack,
}

struct State {
    notes: RefCell<Notes>,
    path: Option<PathBuf>,
    /// The open note, an index into `notes.notes`.
    current: Cell<usize>,
    /// `notes.notes` indexes in list order.
    order: RefCell<Vec<usize>>,
    /// Current search query (lowercased).
    query: RefCell<String>,
    list: gtk::ListBox,
    title: gtk::Entry,
    todos: gtk::Box,
    /// Live widgets for the open note's todos, by index.
    todo_rows: RefCell<Vec<TodoRow>>,
    new_item: gtk::Entry,
    start_list: gtk::Button,
    toasts: adw::ToastOverlay,
    text: gtk::TextView,
    pin: gtk::ToggleButton,
    edited: gtk::Label,
    words: gtk::Label,
    /// Filling the editor: its change handlers aren't edits.
    loading: Cell<bool>,
    /// A pending save, so typing doesn't write per key.
    save_source: RefCell<Option<glib::SourceId>>,
}

fn now() -> i64 {
    glib::real_time() / 1_000_000
}

/// "10:13 PM" today, "Oct 28" before.
fn when(secs: i64) -> String {
    let (Ok(then), Ok(today)) = (glib::DateTime::from_unix_local(secs), glib::DateTime::now_local()) else {
        return String::new();
    };
    let format = if then.ymd() == today.ymd() { "%-I:%M %p" } else { "%b %-d" };
    then.format(format).map(Into::into).unwrap_or_default()
}

pub fn page() -> gtk::Widget {
    let path = Notes::default_path();
    let mut notes = path.as_deref().map(Notes::load).unwrap_or_default();
    if notes.notes.is_empty() {
        notes.notes.push(Note { edited: now(), ..Note::default() });
    }
    let toasts = adw::ToastOverlay::new();
    let (page, left, right) = super::columns(240);

    // The list.
    let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("New note (Ctrl+N)").css_classes(["notch-icon-button"]).build();
    let search_toggle = gtk::ToggleButton::builder().icon_name("edit-find-symbolic").tooltip_text("Search").css_classes(["notch-icon-button"]).build();
    let top = gtk::Box::builder().spacing(6).build();
    top.append(&gtk::Label::builder().label("All notes").xalign(0.0).hexpand(true).css_classes(["notch-muted"]).build());
    top.append(&search_toggle);
    top.append(&add);
    left.append(&top);

    let search = gtk::SearchEntry::builder().placeholder_text("Search notes").visible(false).css_classes(["notch-note-search"]).build();
    left.append(&search);

    let list = gtk::ListBox::builder().css_classes(["notch-list"]).build();
    left.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());

    // The open note.
    let pin = gtk::ToggleButton::builder().icon_name("view-pin-symbolic").tooltip_text("Pin to the top").css_classes(["notch-icon-button"]).build();
    let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text("Copy note to clipboard").css_classes(["notch-icon-button"]).build();
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Delete note").css_classes(["notch-icon-button"]).build();
    let edited = gtk::Label::builder().css_classes(["notch-muted", "caption"]).build();
    let toolbar = gtk::Box::builder().spacing(6).build();
    toolbar.append(&edited);
    toolbar.append(&gtk::Box::builder().hexpand(true).build());
    toolbar.append(&pin);
    toolbar.append(&copy);
    toolbar.append(&delete);
    right.append(&toolbar);

    let title = gtk::Entry::builder().placeholder_text("Title").css_classes(["notch-note-title"]).build();
    let todos = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    let new_item = gtk::Entry::builder()
        .placeholder_text("Add to the checklist")
        .primary_icon_name("list-add-symbolic")
        .css_classes(["notch-new-item"])
        .build();
    // Start a checklist on a plain note: shown only when there are no todos.
    let start_list = gtk::Button::builder()
        .icon_name("view-list-symbolic")
        .label("Add a checklist")
        .halign(gtk::Align::Start)
        .css_classes(["notch-add-checklist", "flat"])
        .build();
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(6)
        .left_margin(4)
        .right_margin(4)
        .vexpand(true)
        .css_classes(["notch-note-text"])
        .build();
    let editor = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
    editor.append(&title);
    editor.append(&todos);
    editor.append(&new_item);
    editor.append(&start_list);
    editor.append(&text);
    right.append(&gtk::ScrolledWindow::builder().child(&editor).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    let words = gtk::Label::builder().xalign(1.0).css_classes(["notch-muted", "caption"]).build();
    right.append(&words);

    let state = Rc::new(State {
        current: Cell::new(notes.order()[0]),
        notes: RefCell::new(notes),
        path,
        order: RefCell::new(Vec::new()),
        query: RefCell::new(String::new()),
        list: list.clone(),
        title: title.clone(),
        todos,
        todo_rows: RefCell::new(Vec::new()),
        new_item: new_item.clone(),
        start_list: start_list.clone(),
        toasts: toasts.clone(),
        text: text.clone(),
        pin: pin.clone(),
        edited,
        words,
        loading: Cell::new(false),
        save_source: RefCell::new(None),
    });

    let weak = Rc::downgrade(&state);
    list.set_header_func(move |row, before| {
        let Some(s) = weak.upgrade() else { return };
        let notes = s.notes.borrow();
        let pinned = |r: &gtk::ListBoxRow| {
            s.order.borrow().get(r.index().max(0) as usize).is_some_and(|&i| notes.notes[i].pinned)
        };
        let label = match before {
            None if pinned(row) => Some("Pinned"),
            None => None,
            Some(b) if pinned(b) && !pinned(row) => Some("Notes"),
            Some(_) => None,
        };
        row.set_header(label.map(|l| gtk::Label::builder().label(l).xalign(0.0).css_classes(["notch-list-header"]).build()).as_ref());
    });
    state.show_list();
    state.open();

    let s = state.clone();
    list.connect_row_selected(move |_, row| {
        let Some(row) = row else { return };
        if s.loading.get() {
            return;
        }
        s.flush();
        if let Some(&i) = s.order.borrow().get(row.index().max(0) as usize) {
            s.current.set(i);
        }
        s.open();
    });
    let s = state.clone();
    add.connect_clicked(move |_| s.new_note());
    let s = state.clone();
    delete.connect_clicked(move |_| {
        s.delete_current();
        s.toasts.add_toast(adw::Toast::builder().title("Note deleted").timeout(2).build());
    });
    let s = state.clone();
    copy.connect_clicked(move |button| {
        let text = s.note(rendered);
        button.clipboard().set_text(&text);
        let toast = adw::Toast::builder().title("Note copied").timeout(2).build();
        s.toasts.add_toast(toast);
    });
    let s = state.clone();
    pin.connect_toggled(move |pin| {
        if !s.loading.get() {
            s.note_mut(|n| n.pinned = pin.is_active());
            s.save();
            s.show_list();
        }
    });
    let s = state.clone();
    title.connect_changed(move |entry| {
        if !s.loading.get() {
            s.note_mut(|n| n.title = entry.text().into());
            s.touched();
        }
    });
    let s = state.clone();
    text.buffer().connect_changed(move |buffer| {
        if !s.loading.get() {
            s.note_mut(|n| n.text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).into());
            s.touched();
        }
    });

    let s = state.clone();
    new_item.connect_activate(move |entry| {
        s.note_mut(|n| n.add(&entry.text()));
        entry.set_text("");
        s.touched();
        s.show_todos();
    });
    let (s, sl) = (state.clone(), start_list.clone());
    start_list.connect_clicked(move |_| {
        s.new_item.set_visible(true);
        sl.set_visible(false);
        s.new_item.grab_focus();
    });
    let (s, search_e) = (state.clone(), search.clone());
    search_toggle.connect_toggled(move |btn| {
        search_e.set_visible(btn.is_active());
        if btn.is_active() {
            search_e.grab_focus();
        } else {
            search_e.set_text("");
            s.query.replace(String::new());
            s.show_list();
        }
    });
    let s = state.clone();
    search.connect_search_changed(move |e| {
        s.query.replace(e.text().to_string().to_lowercase());
        s.show_list();
    });
    // Ctrl+N anywhere in the page = new note; Delete on a row = delete it.
    let keys = gtk::EventControllerKey::new();
    let s = state.clone();
    keys.connect_key_pressed(move |ctrl, key, _, modifiers| {
        let ctrl_key = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        if ctrl_key && key == gtk::gdk::Key::n {
            s.new_note();
            return glib::Propagation::Stop;
        }
        // Delete key on the list (not the editor): remove the selected note.
        if key == gtk::gdk::Key::Delete {
            let focus = ctrl.widget().and_then(|w| w.root()).and_downcast::<gtk::Window>().and_then(|w| gtk::prelude::GtkWindowExt::focus(&w));
            if focus.as_ref().is_some_and(|f| f.is::<gtk::ListBox>() || f.is::<gtk::ListBoxRow>()) {
                s.delete_current();
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    page.add_controller(keys);
    // Whatever is still pending goes to disk when the panel closes.
    let s = state.clone();
    page.connect_unrealize(move |_| s.flush());
    toasts.set_child(Some(&page));
    toasts.upcast()
}

impl State {
    fn note<T>(&self, f: impl FnOnce(&Note) -> T) -> T {
        f(&self.notes.borrow().notes[self.current.get()])
    }

    fn note_mut(&self, f: impl FnOnce(&mut Note)) {
        f(&mut self.notes.borrow_mut().notes[self.current.get()]);
    }

    fn new_note(self: &Rc<Self>) {
        if !self.note(|n| n.is_empty()) {
            self.flush();
            let mut notes = self.notes.borrow_mut();
            notes.notes.push(Note { edited: now(), ..Note::default() });
            self.current.set(notes.notes.len() - 1);
            drop(notes);
            self.show_list();
            self.open();
        }
        self.title.grab_focus();
    }

    fn delete_current(self: &Rc<Self>) {
        let mut notes = self.notes.borrow_mut();
        if notes.notes.len() <= self.current.get() {
            return;
        }
        notes.notes.remove(self.current.get());
        if notes.notes.is_empty() {
            notes.notes.push(Note { edited: now(), ..Note::default() });
        }
        self.current.set(notes.order()[0]);
        drop(notes);
        self.save();
        self.show_list();
        self.open();
    }

    /// The open note changed: say so now, save and re-list shortly.
    fn touched(self: &Rc<Self>) {
        self.note_mut(|n| n.edited = now());
        self.show_meta();
        if let Some(id) = self.save_source.take() {
            id.remove();
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(500), move || {
            if let Some(s) = weak.upgrade() {
                s.save_source.take();
                s.save();
                s.show_list();
            }
        });
        self.save_source.replace(Some(id));
    }

    /// Saves now if a save is pending.
    fn flush(&self) {
        if let Some(id) = self.save_source.take() {
            id.remove();
            self.save();
        }
    }

    fn save(&self) {
        if let Some(path) = &self.path {
            if let Err(e) = self.notes.borrow().save(path) {
                eprintln!("kairo: saving notes: {e}");
            }
        }
    }

    fn show_list(self: &Rc<Self>) {
        self.loading.set(true);
        self.list.remove_all();
        let notes = self.notes.borrow();
        let query = self.query.borrow().clone();
        let full_order = notes.order();
        let order: Vec<usize> = if query.is_empty() {
            full_order
        } else {
            full_order.into_iter().filter(|&i| matches(&notes.notes[i], &query)).collect()
        };
        self.order.replace(order.clone());
        for &i in &order {
            self.list.append(&row(&notes.notes[i]));
        }
        let selected = order.iter().position(|&i| i == self.current.get());
        drop(notes);
        self.list.select_row(selected.and_then(|p| self.list.row_at_index(p as i32)).as_ref());
        self.loading.set(false);
    }

    fn open(self: &Rc<Self>) {
        self.loading.set(true);
        let (title, text, pinned, has_todos) =
            self.note(|n| (n.title.clone(), n.text.clone(), n.pinned, !n.todos.is_empty()));
        self.title.set_text(&title);
        self.text.buffer().set_text(&text);
        self.pin.set_active(pinned);
        // When it has items (or the user clicked "Add a checklist"),
        // show the entry; on a plain note show the start button instead.
        self.new_item.set_visible(has_todos);
        self.start_list.set_visible(!has_todos);
        self.loading.set(false);
        self.show_todos();
        self.show_meta();
    }

    fn show_meta(&self) {
        let (edited, words) = self.note(|n| (n.edited, n.words()));
        self.edited.set_label(&format!("Edited {}", when(edited)));
        self.words.set_label(&format!("{words} word{}", if words == 1 { "" } else { "s" }));
    }

    /// Rebuilds the todo rows only when the count changes; otherwise
    /// updates the existing widgets in place to avoid flicker.
    fn show_todos(self: &Rc<Self>) {
        let todos = self.note(|n| n.todos.clone());
        let mut rows = self.todo_rows.borrow_mut();
        if rows.len() != todos.len() {
            drop(rows);
            self.rebuild_todos(&todos);
            return;
        }
        for (row, todo) in rows.iter_mut().zip(&todos) {
            if row.check.is_active() != todo.done {
                row.check.set_active(todo.done);
            }
            if row.label.label() != todo.text {
                row.label.set_label(&todo.text);
                row.entry.set_text(&todo.text);
            }
            let want_done = if todo.done { vec!["todo-done"] } else { vec![] };
            row.label.set_css_classes(&want_done);
            row.stack.set_visible_child_name("label");
        }
    }

    fn rebuild_todos(self: &Rc<Self>, todos: &[kairo_notch::notes::Todo]) {
        while let Some(child) = self.todos.first_child() {
            self.todos.remove(&child);
        }
        let mut rows = Vec::with_capacity(todos.len());
        for (i, todo) in todos.iter().enumerate() {
            let check = gtk::CheckButton::builder().active(todo.done).css_classes(["notch-check"]).build();
            let label = gtk::Label::builder()
                .label(&todo.text)
                .xalign(0.0)
                .wrap(true)
                .css_classes(if todo.done { vec!["todo-done"] } else { vec![] })
                .build();
            let entry = gtk::Entry::builder().text(&todo.text).css_classes(["notch-todo-entry"]).build();
            let stack = gtk::Stack::builder().hhomogeneous(false).vhomogeneous(false).hexpand(true).build();
            // Wrap label in a clickable box so the whole area toggles edit mode.
            let label_box = gtk::Box::builder().build();
            label_box.append(&label);
            stack.add_named(&label_box, Some("label"));
            stack.add_named(&entry, Some("entry"));
            let click = gtk::GestureClick::new();
            let (st, ent) = (stack.clone(), entry.clone());
            click.connect_released(move |_, _, _, _| {
                st.set_visible_child_name("entry");
                ent.grab_focus();
                ent.select_region(-1, -1);
            });
            label_box.add_controller(click);

            let delete = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text("Remove")
                .valign(gtk::Align::Center)
                .css_classes(["notch-icon-button", "small"])
                .build();
            let line = gtk::Box::builder().spacing(10).css_classes(["notch-todo"]).build();
            line.append(&check);
            line.append(&stack);
            line.append(&delete);
            self.todos.append(&line);

            // Commit on Enter or focus-out; Esc reverts.
            let (weak, st, lab) = (Rc::downgrade(self), stack.clone(), label.clone());
            let commit = move |entry: &gtk::Entry| {
                let text = entry.text().trim().to_string();
                let Some(s) = weak.upgrade() else { return };
                if text.is_empty() {
                    // Empty = delete.
                    s.note_mut(|n| {
                        if i < n.todos.len() {
                            n.todos.remove(i);
                        }
                    });
                    s.touched();
                    let todos = s.note(|n| n.todos.clone());
                    s.rebuild_todos(&todos);
                    return;
                }
                s.note_mut(|n| {
                    if let Some(t) = n.todos.get_mut(i) {
                        t.text = text.clone();
                    }
                });
                lab.set_label(&text);
                st.set_visible_child_name("label");
                s.touched();
            };
            let c = commit.clone();
            entry.connect_activate(move |e| c(e));
            let c = commit.clone();
            let focus = gtk::EventControllerFocus::new();
            let ent_f = entry.clone();
            focus.connect_leave(move |_| c(&ent_f));
            entry.add_controller(focus);
            let (st_k, lab_k) = (stack.clone(), label.clone());
            let keys = gtk::EventControllerKey::new();
            let ent_k = entry.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    ent_k.set_text(&lab_k.label());
                    st_k.set_visible_child_name("label");
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            entry.add_controller(keys);

            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                let Some(s) = weak.upgrade() else { return };
                let done = check.is_active();
                s.note_mut(|n| {
                    if let Some(t) = n.todos.get_mut(i) {
                        t.done = done;
                    }
                });
                // Only update this row's styling — no rebuild, no flicker.
                let rows = s.todo_rows.borrow();
                if let Some(row) = rows.get(i) {
                    row.label.set_css_classes(if done { &["todo-done"] } else { &[] });
                }
                drop(rows);
                s.touched();
            });
            let weak = Rc::downgrade(self);
            delete.connect_clicked(move |_| {
                let Some(s) = weak.upgrade() else { return };
                glib::idle_add_local_once(move || {
                    s.note_mut(|n| {
                        if i < n.todos.len() {
                            n.todos.remove(i);
                        }
                    });
                    s.touched();
                    let todos = s.note(|n| n.todos.clone());
                    s.rebuild_todos(&todos);
                });
            });
            rows.push(TodoRow { check, label, entry, stack });
        }
        self.todo_rows.replace(rows);
    }
}

/// True if the note's title or text contains `query` (lowercase).
fn matches(note: &Note, query: &str) -> bool {
    note.title.to_lowercase().contains(query)
        || note.text.to_lowercase().contains(query)
        || note.todos.iter().any(|t| t.text.to_lowercase().contains(query))
}

/// Plain-text rendering for clipboard copy: title, checklist (with
/// [x]/[ ]), then free text.
fn rendered(note: &Note) -> String {
    let mut out = String::new();
    let title = note.title.trim();
    if !title.is_empty() {
        out.push_str(title);
        out.push_str("\n\n");
    }
    for todo in &note.todos {
        out.push_str(if todo.done { "[x] " } else { "[ ] " });
        out.push_str(&todo.text);
        out.push('\n');
    }
    if !note.todos.is_empty() && !note.text.trim().is_empty() {
        out.push('\n');
    }
    out.push_str(note.text.trim_end());
    out
}

fn row(note: &Note) -> gtk::ListBoxRow {
    let detail = if note.todos.is_empty() {
        let first = note.text.lines().map(str::trim).find(|l| !l.is_empty() && *l != note.name()).unwrap_or("");
        if first.is_empty() { when(note.edited) } else { format!("{} · {first}", when(note.edited)) }
    } else {
        format!("{} · {}/{} done", when(note.edited), note.done(), note.todos.len())
    };
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).hexpand(true).build();
    text.append(&gtk::Label::builder().label(note.name()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-row-title"]).build());
    text.append(&gtk::Label::builder().label(detail).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-muted", "caption"]).build());
    let icon = if note.todos.is_empty() { "kairo-pen-muted" } else { "kairo-notes-muted" };
    let line = gtk::Box::builder().spacing(10).build();
    line.append(&gtk::Image::builder().icon_name(icon).pixel_size(18).valign(gtk::Align::Center).build());
    line.append(&text);
    gtk::ListBoxRow::builder().child(&line).build()
}
