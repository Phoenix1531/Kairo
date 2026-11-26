//! Notes: a list of notes beside the open one. Each has a title, a
//! checklist and free text, saved as you type.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use kairo_notch::notes::{Note, Notes};

struct State {
    notes: RefCell<Notes>,
    path: Option<PathBuf>,
    /// The open note, an index into `notes.notes`.
    current: Cell<usize>,
    /// `notes.notes` indexes in list order.
    order: RefCell<Vec<usize>>,
    list: gtk::ListBox,
    title: gtk::Entry,
    todos: gtk::Box,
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
    let (page, left, right) = super::columns(240);

    // The list.
    let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("New note").css_classes(["notch-icon-button"]).build();
    let top = gtk::Box::builder().spacing(6).build();
    top.append(&gtk::Label::builder().label("All notes").xalign(0.0).hexpand(true).css_classes(["notch-muted"]).build());
    top.append(&add);
    left.append(&top);
    let list = gtk::ListBox::builder().css_classes(["notch-list"]).build();
    left.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());

    // The open note.
    let pin = gtk::ToggleButton::builder().icon_name("view-pin-symbolic").tooltip_text("Pin to the top").css_classes(["notch-icon-button"]).build();
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Delete note").css_classes(["notch-icon-button"]).build();
    let edited = gtk::Label::builder().css_classes(["notch-muted", "caption"]).build();
    let toolbar = gtk::Box::builder().spacing(6).build();
    toolbar.append(&edited);
    toolbar.append(&gtk::Box::builder().hexpand(true).build());
    toolbar.append(&pin);
    toolbar.append(&delete);
    right.append(&toolbar);

    let title = gtk::Entry::builder().placeholder_text("Title").css_classes(["notch-note-title"]).build();
    let todos = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    let new_item = gtk::Entry::builder()
        .placeholder_text("Add to the checklist")
        .primary_icon_name("list-add-symbolic")
        .css_classes(["notch-new-item"])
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
    editor.append(&text);
    right.append(&gtk::ScrolledWindow::builder().child(&editor).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    let words = gtk::Label::builder().xalign(1.0).css_classes(["notch-muted", "caption"]).build();
    right.append(&words);

    let state = Rc::new(State {
        current: Cell::new(notes.order()[0]),
        notes: RefCell::new(notes),
        path,
        order: RefCell::new(Vec::new()),
        list: list.clone(),
        title: title.clone(),
        todos,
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
    add.connect_clicked(move |_| {
        if !s.note(|n| n.is_empty()) {
            s.flush();
            let mut notes = s.notes.borrow_mut();
            notes.notes.push(Note { edited: now(), ..Note::default() });
            s.current.set(notes.notes.len() - 1);
            drop(notes);
            s.show_list();
            s.open();
        }
        s.title.grab_focus();
    });
    let s = state.clone();
    delete.connect_clicked(move |_| {
        let mut notes = s.notes.borrow_mut();
        notes.notes.remove(s.current.get());
        if notes.notes.is_empty() {
            notes.notes.push(Note { edited: now(), ..Note::default() });
        }
        s.current.set(notes.order()[0]);
        drop(notes);
        s.save();
        s.show_list();
        s.open();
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
    // Whatever is still pending goes to disk when the panel closes.
    let s = state.clone();
    page.connect_unrealize(move |_| s.flush());
    page.upcast()
}

impl State {
    fn note<T>(&self, f: impl FnOnce(&Note) -> T) -> T {
        f(&self.notes.borrow().notes[self.current.get()])
    }

    fn note_mut(&self, f: impl FnOnce(&mut Note)) {
        f(&mut self.notes.borrow_mut().notes[self.current.get()]);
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
        // Before the rows: the header func reads it as they go in.
        self.order.replace(notes.order());
        let order = self.order.borrow();
        for &i in order.iter() {
            self.list.append(&row(&notes.notes[i]));
        }
        let selected = order.iter().position(|&i| i == self.current.get());
        drop((order, notes));
        self.list.select_row(selected.and_then(|p| self.list.row_at_index(p as i32)).as_ref());
        self.loading.set(false);
    }

    fn open(self: &Rc<Self>) {
        self.loading.set(true);
        let (title, text, pinned) = self.note(|n| (n.title.clone(), n.text.clone(), n.pinned));
        self.title.set_text(&title);
        self.text.buffer().set_text(&text);
        self.pin.set_active(pinned);
        self.loading.set(false);
        self.show_todos();
        self.show_meta();
    }

    fn show_meta(&self) {
        let (edited, words) = self.note(|n| (n.edited, n.words()));
        self.edited.set_label(&format!("Edited {}", when(edited)));
        self.words.set_label(&format!("{words} word{}", if words == 1 { "" } else { "s" }));
    }

    fn show_todos(self: &Rc<Self>) {
        while let Some(child) = self.todos.first_child() {
            self.todos.remove(&child);
        }
        let todos = self.note(|n| n.todos.clone());
        for (i, todo) in todos.iter().enumerate() {
            let check = gtk::CheckButton::builder().active(todo.done).css_classes(["notch-check"]).build();
            let label = gtk::Label::builder()
                .label(&todo.text)
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(if todo.done { vec!["todo-done"] } else { vec![] })
                .build();
            let delete = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text("Remove")
                .valign(gtk::Align::Center)
                .css_classes(["notch-icon-button", "small"])
                .build();
            let line = gtk::Box::builder().spacing(10).css_classes(["notch-todo"]).build();
            line.append(&check);
            line.append(&label);
            line.append(&delete);
            self.todos.append(&line);

            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                let Some(s) = weak.upgrade() else { return };
                let done = check.is_active();
                // Rebuilding inside the handler would destroy this button.
                glib::idle_add_local_once(move || {
                    s.note_mut(|n| {
                        if let Some(t) = n.todos.get_mut(i) {
                            t.done = done;
                        }
                    });
                    s.touched();
                    s.show_todos();
                });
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
                    s.show_todos();
                });
            });
        }
    }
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
