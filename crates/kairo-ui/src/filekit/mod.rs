//! File Kit: the Notch's file-processing tab. A home screen with three
//! categories, and one shared workspace per operation (files on the left,
//! settings on the right, one primary action). The work itself is in
//! `kairo-filekit`; this is only the interface.

mod home;
mod ops;
mod workspace;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_filekit::{images, office};

/// The File Kit tab and its shared state.
struct FileKit {
    stack: gtk::Stack,
    /// Files dropped on the home screen, waiting for the workspace to open.
    pending: RefCell<Vec<PathBuf>>,
}

thread_local! {
    /// Last operation viewed, kept while the panel is closed and reopened.
    static LAST: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// The File Kit tab.
pub fn page() -> gtk::Widget {
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .transition_duration(160)
        .vexpand(true)
        .build();

    let kit = Rc::new(FileKit { stack: stack.clone(), pending: RefCell::new(Vec::new()) });
    stack.add_named(&home::page(&kit), Some("home"));

    // Development aid for previews: open an operation with files queued.
    #[cfg(debug_assertions)]
    if let Ok(id) = std::env::var("KAIRO_FILEKIT_OP") {
        if let Ok(files) = std::env::var("KAIRO_FILEKIT_FILES") {
            let paths: Vec<PathBuf> = files.split(':').map(PathBuf::from).collect();
            *kit.pending.borrow_mut() = paths;
        }
        kit.show(ops::id_of(&id));
        return stack.upcast();
    }
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_FILEKIT_CHOOSE").is_some() {
        let weak = Rc::downgrade(&kit);
        glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
            if let Some(kit) = weak.upgrade() {
                kit.choose();
            }
        });
    }

    // A fresh open shows home; a reopen returns to the last operation.
    match LAST.with(|cell| cell.get()) {
        Some(id) => kit.show(id),
        None => stack.set_visible_child_name("home"),
    }
    stack.upcast()
}

impl FileKit {
    /// Opens an operation's workspace, replacing any previous one. Files
    /// dropped on the home screen are handed over to it.
    fn show(self: &Rc<Self>, id: &'static str) {
        let Some(spec) = ops::get(id) else { return };
        LAST.set(Some(id));
        if let Some(old) = self.stack.child_by_name("workspace") {
            self.stack.remove(&old);
        }
        let pending = std::mem::take(&mut *self.pending.borrow_mut());
        let page = workspace::page(self, spec, pending);
        self.stack.add_named(&page, Some("workspace"));
        self.stack.set_visible_child_name("workspace");
    }

    /// Back to the home screen.
    fn home(self: &Rc<Self>) {
        LAST.set(None);
        self.stack.set_visible_child_name("home");
    }

    /// Drops on the home screen: File Kit queues the files and opens the
    /// operation that fits them best.
    fn open_with(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let id = quickest_op(&paths);
        *self.pending.borrow_mut() = paths;
        self.show(id);
    }

    /// Opens the picker from the home screen's drop box, then routes what was
    /// chosen the same way a drop is. The panel is kept open while the dialog
    /// has focus, and refocused when it closes.
    fn choose(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title("Choose files for File Kit")
            .modal(true)
            .build();
        let window = self.stack.root().and_downcast::<gtk::Window>();
        crate::notch::set_choosing(true);
        let weak = Rc::downgrade(self);
        let parent = window.clone();
        dialog.open_multiple(window.as_ref(), gio::Cancellable::NONE, move |result| {
            crate::notch::set_choosing(false);
            if let Some(window) = &parent {
                window.present();
            }
            let (Ok(files), Some(kit)) = (result, weak.upgrade()) else { return };
            let paths: Vec<PathBuf> = (0..files.n_items())
                .filter_map(|i| files.item(i).and_downcast::<gio::File>()?.path())
                .collect();
            kit.open_with(paths);
        });
    }
}

/// The operation that best fits `paths`: several PDFs merge and one
/// compresses, images convert, Office files of one kind become PDFs, and
/// anything else lands on image compression, whose filter says what fits.
pub fn quickest_op(paths: &[PathBuf]) -> &'static str {
    let all_pdf = paths.iter().all(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")));
    let office_kind = office::Kind::of(&paths[0]).filter(|&k| paths.iter().all(|p| office::Kind::of(p) == Some(k)));
    if all_pdf {
        return if paths.len() > 1 { "merge-pdf" } else { "compress-pdf" };
    }
    if paths.iter().all(|p| images::Kind::of(p).is_some()) {
        return "convert-image";
    }
    match office_kind {
        Some(office::Kind::Word) => "word-to-pdf",
        Some(office::Kind::Excel) => "excel-to-pdf",
        Some(office::Kind::PowerPoint) => "ppt-to-pdf",
        None => "compress-image",
    }
}
