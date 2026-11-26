//! File Converter: images between PNG, JPG and WebP (smaller and resized
//! if asked), and smaller PDFs. Files queue on the left, options sit on
//! the right, and new files go next to the originals.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use kairo_notch::convert::{self, ImageJob, ImageKind, PdfLevel};

const MAX_SIDES: [(Option<u32>, &str); 6] = [
    (None, "Original size"),
    (Some(3840), "3840 px"),
    (Some(2560), "2560 px"),
    (Some(1920), "1920 px"),
    (Some(1280), "1280 px"),
    (Some(800), "800 px"),
];

/// A queued file and its row.
struct Item {
    path: PathBuf,
    size: u64,
    row: gtk::ListBoxRow,
    detail: gtk::Label,
    action: gtk::Button,
    /// The converted file, once there is one: the row's button shows it.
    output: Rc<RefCell<Option<PathBuf>>>,
}

struct Page {
    items: RefCell<Vec<Item>>,
    files: gtk::Stack,
    list: gtk::ListBox,
    count: gtk::Label,
    clear: gtk::Button,
    image_options: gtk::Box,
    pdf_options: gtk::Box,
    format: Segmented,
    quality: gtk::Scale,
    max_side: gtk::DropDown,
    level: Segmented,
    total: gtk::Label,
    run: gtk::Button,
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// One choice out of a few, as a row of pills.
#[derive(Clone)]
struct Segmented {
    root: gtk::Box,
    buttons: Vec<gtk::ToggleButton>,
}

impl Segmented {
    fn new(labels: &[&str], selected: usize) -> Segmented {
        let root = gtk::Box::builder().homogeneous(true).css_classes(["notch-segmented"]).build();
        let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
        for (i, label) in labels.iter().enumerate() {
            let button = gtk::ToggleButton::builder().label(*label).active(i == selected).build();
            if let Some(first) = buttons.first() {
                button.set_group(Some(first));
            }
            root.append(&button);
            buttons.push(button);
        }
        Segmented { root, buttons }
    }

    fn selected(&self) -> usize {
        self.buttons.iter().position(|b| b.is_active()).unwrap_or(0)
    }
}

/// "LABEL ........ widget" on one line.
fn option_row(label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::builder().spacing(8).build();
    let name = super::section(label);
    name.set_hexpand(true);
    name.set_valign(gtk::Align::Center);
    row.append(&name);
    row.append(widget);
    row
}

pub fn page() -> gtk::Widget {
    let (page, left, right) = super::columns(300);

    // Left: the files.
    let count = super::section("");
    count.set_hexpand(true);
    let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("Add files").css_classes(["notch-icon-button"]).build();
    let clear = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Clear the list").css_classes(["notch-icon-button"]).build();
    let top = gtk::Box::builder().spacing(4).build();
    top.append(&count);
    top.append(&add);
    top.append(&clear);
    left.append(&top);

    let choose = gtk::Button::builder().label("Choose files").halign(gtk::Align::Center).css_classes(["notch-pill"]).build();
    let drop_zone = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .valign(gtk::Align::Center)
        .vexpand(true)
        .css_classes(["notch-drop"])
        .build();
    drop_zone.append(&gtk::Image::builder().icon_name("kairo-convert").pixel_size(30).build());
    drop_zone.append(&gtk::Label::builder().label("Drop images or PDFs here").css_classes(["notch-row-title"]).build());
    drop_zone.append(
        &gtk::Label::builder()
            .label("PNG, JPG and WebP to convert or shrink, PDFs to compress")
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["notch-muted", "caption"])
            .build(),
    );
    drop_zone.append(&choose);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["notch-list"]).build();
    let queued = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    queued.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    queued.append(&gtk::Label::builder().label("Drop more files here").css_classes(["notch-muted", "caption"]).build());
    let files = gtk::Stack::builder().vexpand(true).build();
    files.add_named(&drop_zone, Some("empty"));
    files.add_named(&queued, Some("files"));
    left.append(&files);

    // Right: the options.
    let format = Segmented::new(&["Same", "JPG", "PNG", "WebP"], 0);
    let quality = gtk::Scale::with_range(gtk::Orientation::Horizontal, 10.0, 100.0, 5.0);
    quality.set_value(80.0);
    quality.set_hexpand(true);
    let quality_value = gtk::Label::builder().label("80%").width_chars(4).xalign(1.0).css_classes(["numeric"]).build();
    let qv = quality_value.clone();
    quality.connect_value_changed(move |s| qv.set_label(&format!("{:.0}%", s.value())));
    let quality_line = gtk::Box::builder().spacing(10).build();
    quality_line.append(&quality);
    quality_line.append(&quality_value);
    let max_side = gtk::DropDown::from_strings(&MAX_SIDES.map(|(_, label)| label));
    max_side.add_css_class("flat");
    let image_options = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    image_options.append(&super::section("FORMAT"));
    image_options.append(&format.root);
    image_options.append(&option_row("JPG QUALITY", &gtk::Label::builder().label("Lower is smaller").css_classes(["notch-muted", "caption"]).build()));
    image_options.append(&quality_line);
    image_options.append(&option_row("RESIZE", &max_side));
    right.append(&image_options);

    let level = Segmented::new(&["Smallest", "Balanced", "Print"], 1);
    let pdf_options = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).visible(false).build();
    pdf_options.append(&option_row("PDF SIZE", &gtk::Label::builder().label("Smallest is for screens").css_classes(["notch-muted", "caption"]).build()));
    pdf_options.append(&level.root);
    right.append(&pdf_options);
    right.append(&option_row("SAVE TO", &gtk::Label::builder().label("Next to each original, never over it").css_classes(["notch-muted"]).build()));

    let total = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["notch-muted", "caption"]).build();
    let run = gtk::Button::builder().label("Convert").sensitive(false).css_classes(["notch-pill"]).build();
    let footer = gtk::Box::builder().spacing(10).valign(gtk::Align::End).vexpand(true).build();
    footer.append(&total);
    footer.append(&run);
    right.append(&footer);

    let page_state = Rc::new(Page {
        items: RefCell::new(Vec::new()),
        files,
        list,
        count,
        clear: clear.clone(),
        image_options,
        pdf_options,
        format,
        quality,
        max_side,
        level,
        total,
        run: run.clone(),
    });
    page_state.update();
    // Development aid: queue files by path (Broadway previews can't drop).
    #[cfg(debug_assertions)]
    if let Ok(files) = std::env::var("KAIRO_CONVERT_FILES") {
        page_state.add(std::env::split_paths(&files).collect());
    }

    for button in [&add, &choose] {
        let p = page_state.clone();
        button.connect_clicked(move |button| p.choose(button));
    }
    let p = page_state.clone();
    clear.connect_clicked(move |_| {
        p.list.remove_all();
        p.items.borrow_mut().clear();
        p.update();
    });
    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let p = page_state.clone();
    drop.connect_drop(move |_, value, _, _| {
        let Ok(list) = value.get::<gdk::FileList>() else { return false };
        p.add(list.files().iter().filter_map(|f| f.path()).collect());
        true
    });
    page.add_controller(drop);
    let p = page_state.clone();
    run.connect_clicked(move |_| p.convert());
    page.upcast()
}

impl Page {
    fn choose(self: &Rc<Self>, button: &gtk::Button) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Images and PDFs"));
        for mime in ["image/png", "image/jpeg", "image/webp", "application/pdf"] {
            filter.add_mime_type(mime);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Choose Files to Convert").filters(&filters).modal(true).build();
        let window = button.root().and_downcast::<gtk::Window>();
        super::set_choosing(true);
        let (p, parent) = (self.clone(), window.clone());
        dialog.open_multiple(parent.as_ref(), gio::Cancellable::NONE, move |result| {
            super::set_choosing(false);
            if let Some(w) = &window {
                w.present();
            }
            if let Ok(files) = result {
                p.add((0..files.n_items()).filter_map(|i| files.item(i).and_downcast::<gio::File>()?.path()).collect());
            }
        });
    }

    /// Queues the images and PDFs among `paths`, once each.
    fn add(self: &Rc<Self>, paths: Vec<PathBuf>) {
        for path in paths {
            if !(is_pdf(&path) || ImageKind::of(&path).is_some()) || self.items.borrow().iter().any(|i| i.path == path) {
                continue;
            }
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let kind = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            let detail = gtk::Label::builder()
                .label(format!("{kind} · {}", glib::format_size(size)))
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["notch-muted", "caption"])
                .build();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
            text.append(&gtk::Label::builder().label(name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).css_classes(["notch-row-title"]).build());
            text.append(&detail);
            let action = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text("Remove")
                .valign(gtk::Align::Center)
                .css_classes(["notch-icon-button", "small"])
                .build();
            let line = gtk::Box::builder().spacing(10).build();
            line.append(&thumbnail(&path));
            line.append(&text);
            line.append(&action);
            let row = gtk::ListBoxRow::builder().child(&line).activatable(false).build();
            self.list.append(&row);

            let output: Rc<RefCell<Option<PathBuf>>> = Rc::default();
            let (weak, p, o) = (Rc::downgrade(self), path.clone(), output.clone());
            action.connect_clicked(move |button| {
                if let Some(output) = o.borrow().as_ref() {
                    let window = button.root().and_downcast::<gtk::Window>();
                    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(output)));
                    launcher.open_containing_folder(window.as_ref(), gio::Cancellable::NONE, |_| {});
                    return;
                }
                let Some(s) = weak.upgrade() else { return };
                let mut items = s.items.borrow_mut();
                if let Some(i) = items.iter().position(|i| i.path == p) {
                    s.list.remove(&items.remove(i).row);
                }
                drop(items);
                s.update();
            });
            self.items.borrow_mut().push(Item { path, size, row, detail, action, output });
        }
        self.update();
    }

    fn update(&self) {
        let items = self.items.borrow();
        let pdfs = items.iter().filter(|i| is_pdf(&i.path)).count();
        let images = items.len() - pdfs;
        let bytes: u64 = items.iter().map(|i| i.size).sum();
        self.files.set_visible_child_name(if items.is_empty() { "empty" } else { "files" });
        self.count.set_label(&if items.is_empty() {
            "NO FILES YET".to_owned()
        } else {
            format!("{} FILE{} · {}", items.len(), if items.len() == 1 { "" } else { "S" }, glib::format_size(bytes)).to_uppercase()
        });
        self.clear.set_sensitive(!items.is_empty());
        self.image_options.set_visible(images > 0 || pdfs == 0);
        self.pdf_options.set_visible(pdfs > 0);
        self.total.set_label(&match (images, pdfs) {
            (0, 0) => String::new(),
            (i, 0) => format!("{i} image{}", plural(i)),
            (0, p) => format!("{p} PDF{}", plural(p)),
            (i, p) => format!("{i} image{} and {p} PDF{}", plural(i), plural(p)),
        });
        self.run.set_sensitive(!items.is_empty());
        self.run.set_label(&match items.len() {
            0 => "Convert".to_owned(),
            1 => "Convert 1 file".to_owned(),
            n => format!("Convert {n} files"),
        });
    }

    fn convert(self: &Rc<Self>) {
        let files: Vec<PathBuf> = self.items.borrow().iter().map(|i| i.path.clone()).collect();
        let job = ImageJob {
            to: match self.format.selected() {
                1 => Some(ImageKind::Jpeg),
                2 => Some(ImageKind::Png),
                3 => Some(ImageKind::Webp),
                _ => None,
            },
            quality: self.quality.value() as u8,
            max_side: MAX_SIDES.get(self.max_side.selected() as usize).and_then(|(side, _)| *side),
        };
        let level = match self.level.selected() {
            0 => PdfLevel::Smallest,
            2 => PdfLevel::High,
            _ => PdfLevel::Balanced,
        };
        self.run.set_sensitive(false);
        self.run.set_label("Converting…");
        self.clear.set_sensitive(false);

        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            for file in files {
                let result = if is_pdf(&file) { convert::pdf(&file, level) } else { convert::image(&file, &job) };
                let _ = sender.send((file, result.map_err(|e| e.to_string())));
            }
        });
        let page = self.clone();
        let (mut saved, mut before_all) = (0i64, 0u64);
        glib::timeout_add_local(Duration::from_millis(100), move || loop {
            match receiver.try_recv() {
                Ok((file, result)) => {
                    if let Ok(done) = &result {
                        saved += done.before as i64 - done.after as i64;
                        before_all += done.before;
                    }
                    page.finished(&file, result);
                }
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    page.run.set_label("Done");
                    page.clear.set_sensitive(true);
                    page.total.set_label(&if saved > 0 && before_all > 0 {
                        format!("Saved {} ({:.0}% smaller)", glib::format_size(saved as u64), saved as f64 / before_all as f64 * 100.0)
                    } else {
                        "Done. Clear the list to start again".to_owned()
                    });
                    return glib::ControlFlow::Break;
                }
            }
        });
    }

    /// Shows a file's result in its row; the remove button becomes "Show
    /// in Files".
    fn finished(&self, file: &Path, result: Result<convert::Done, String>) {
        let items = self.items.borrow();
        let Some(item) = items.iter().find(|i| i.path == file) else { return };
        match result {
            Ok(done) => {
                let change = if done.before > 0 { (done.after as f64 / done.before as f64 - 1.0) * 100.0 } else { 0.0 };
                let name = done.output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                item.detail.set_label(&format!(
                    "→ {name} · {} ({}{change:.0}%)",
                    glib::format_size(done.after),
                    if change > 0.0 { "+" } else { "" }
                ));
                item.detail.remove_css_class("notch-muted");
                item.detail.add_css_class("notch-good");
                item.action.set_icon_name("kairo-folder-open");
                item.action.set_tooltip_text(Some("Show in Files"));
                item.output.replace(Some(done.output));
            }
            Err(e) => {
                item.detail.set_label(&e);
                item.detail.add_css_class("error");
            }
        }
    }
}

/// A small preview: the image, scaled down off the main thread; a PDF icon.
fn thumbnail(path: &Path) -> gtk::Widget {
    if is_pdf(path) {
        return gtk::Image::builder().icon_name("kairo-files").pixel_size(36).css_classes(["notch-thumb"]).build().upcast();
    }
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .width_request(40)
        .height_request(40)
        .css_classes(["notch-thumb"])
        .build();
    let (p, path) = (picture.clone(), path.to_owned());
    glib::spawn_future_local(async move {
        let bytes = gio::spawn_blocking(move || {
            let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, 96, 96, true).ok()?;
            pixbuf.save_to_bufferv("png", &[]).ok()
        })
        .await
        .ok()
        .flatten();
        if let Some(texture) = bytes.and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_owned(b)).ok()) {
            p.set_paintable(Some(&texture));
        }
    });
    picture.upcast()
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}
