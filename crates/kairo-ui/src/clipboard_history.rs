//! Clipboard history: search earlier copies and paste one into the app that
//! had focus. kairod records the copies (through the GNOME Shell extension on
//! GNOME); this window lists, pins and deletes them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use kairo_clipboard::{Entry, Kind, Store};
use kairo_config::Config;
use kairo_platform::gnome_extension::{self, ExtensionState};

use crate::daemon;

const WINDOW_NAME: &str = "kairo-clipboard";
/// Rows listed at once; search reaches the rest.
const MAX_ROWS: usize = 200;
/// Thumbnail edge for copied images, in logical pixels.
const THUMB: i32 = 48;

struct History {
    window: adw::ApplicationWindow,
    search: gtk::SearchEntry,
    /// Indices into `entries`, as strings; position n holds "n".
    items: gtk::StringList,
    selection: gtk::SingleSelection,
    list: gtk::ListView,
    stack: gtk::Stack,
    empty: adw::StatusPage,
    store: Result<Store, String>,
    entries: RefCell<Vec<Entry>>,
    thumbs: RefCell<HashMap<i64, gdk::Texture>>,
    /// App id → display name.
    apps: RefCell<HashMap<String, Option<String>>>,
    paste: bool,
}

/// The widgets of one row, kept on the row so binding can fill them in.
struct Row {
    icon: gtk::Image,
    thumb: gtk::Image,
    title: gtk::Label,
    subtitle: gtk::Label,
    pin: gtk::Button,
}

pub fn present(app: &adw::Application) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find(|w| w.widget_name() == WINDOW_NAME)
    {
        window.present();
        return;
    }

    let config = Config::load().unwrap_or_default().clipboard;

    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search clipboard history")
        .hexpand(true)
        .build();
    let header = adw::HeaderBar::builder()
        .title_widget(&search)
        .show_start_title_buttons(false)
        .build();

    let items = gtk::StringList::new(&[]);
    let selection = gtk::SingleSelection::builder()
        .model(&items)
        .autoselect(true)
        .build();
    let factory = gtk::SignalListItemFactory::new();
    let list = gtk::ListView::builder()
        .model(&selection)
        .factory(&factory)
        .single_click_activate(true)
        .css_classes(["clip-list"])
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    let empty = adw::StatusPage::builder()
        .icon_name("kairo-clipboard")
        .css_classes(["compact"])
        .build();
    let stack = gtk::Stack::new();
    stack.add_named(&scroller, Some("list"));
    stack.add_named(&empty, Some("empty"));

    let hint = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .label(if config.paste {
            "Enter pastes · Ctrl+P pins · Shift+Del removes · Esc closes"
        } else {
            "Enter copies · Ctrl+P pins · Shift+Del removes · Esc closes"
        })
        .css_classes(["picker-hint"])
        .build();
    let footer = gtk::Box::builder().css_classes(["picker-footer"]).build();
    footer.append(&hint);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&stack));
    view.add_bottom_bar(&footer);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Clipboard History")
        .default_width(520)
        .default_height(560)
        .content(&view)
        .build();
    window.set_widget_name(WINDOW_NAME);
    window.add_css_class("clipboard-history");
    search.set_key_capture_widget(Some(&window));

    let history = Rc::new(History {
        window: window.clone(),
        search,
        items,
        selection,
        list,
        stack,
        empty,
        store: Store::open_default().map_err(|e| e.to_string()),
        entries: RefCell::new(Vec::new()),
        thumbs: RefCell::new(HashMap::new()),
        apps: RefCell::new(HashMap::new()),
        paste: config.paste,
    });
    history.connect(&factory);
    history.refresh();
    crate::widgets::close_on_focus_loss(&window);
    window.present();
    history.search.grab_focus();
    history.explain_if_empty();

    // The history owns itself for as long as the window is open.
    let holder = RefCell::new(Some(history));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
}

impl History {
    fn connect(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let row = Row::new();
            let pin = row.pin.clone();
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Remove (Shift+Del)")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular", "clip-action"])
                .build();
            let child = row.layout(&remove);
            // Buttons act on whichever entry the row shows when clicked.
            for (button, action) in [(&pin, Action::TogglePin), (&remove, Action::Remove)] {
                let weak = weak.clone();
                let item = item.downgrade();
                button.connect_clicked(move |_| {
                    if let (Some(history), Some(item)) = (weak.upgrade(), item.upgrade()) {
                        history.act(item.position(), action);
                    }
                });
            }
            // Rows are recycled: refill whenever the row is given another entry.
            let weak = weak.clone();
            item.connect_item_notify(move |item| {
                let Some(history) = weak.upgrade() else {
                    return;
                };
                let index = item
                    .item()
                    .and_downcast::<gtk::StringObject>()
                    .and_then(|s| s.string().parse::<usize>().ok());
                if let Some(entry) = index.and_then(|i| history.entries.borrow().get(i).cloned()) {
                    history.fill(&row, &entry);
                }
            });
            item.set_child(Some(&child));
        });

        let weak = Rc::downgrade(self);
        self.list.connect_activate(move |_, position| {
            if let Some(history) = weak.upgrade() {
                history.paste_entry(position);
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(history) = weak.upgrade() {
                history.refresh();
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(history) = weak.upgrade() {
                history.paste_entry(history.selection.selected());
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |_| {
            if let Some(history) = weak.upgrade() {
                history.window.close();
            }
        });

        // Keys work while the search keeps focus.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(history) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
            let selected = history.selection.selected();
            match key {
                gdk::Key::Escape => history.window.close(),
                gdk::Key::Down => history.move_selection(1),
                gdk::Key::Up => history.move_selection(-1),
                gdk::Key::Page_Down => history.move_selection(8),
                gdk::Key::Page_Up => history.move_selection(-8),
                gdk::Key::p | gdk::Key::P if ctrl => history.act(selected, Action::TogglePin),
                gdk::Key::Delete | gdk::Key::KP_Delete if shift => {
                    history.act(selected, Action::Remove)
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
    }

    fn entry_at(&self, position: u32) -> Option<Entry> {
        self.entries.borrow().get(position as usize).cloned()
    }

    /// Re-reads the store for the current search, keeping the selection's
    /// position where it can.
    fn refresh(&self) {
        let query = self.search.text();
        let entries = match &self.store {
            Ok(store) => store.list(&query, MAX_ROWS).unwrap_or_else(|e| {
                eprintln!("kairo: {e}");
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        let keep = self.selection.selected();
        let indices: Vec<String> = (0..entries.len()).map(|i| i.to_string()).collect();
        let indices: Vec<&str> = indices.iter().map(String::as_str).collect();
        let n = entries.len() as u32;
        *self.entries.borrow_mut() = entries;
        self.items.splice(0, self.items.n_items(), &indices);

        if n == 0 {
            self.show_empty(&query);
            return;
        }
        self.stack.set_visible_child_name("list");
        let at = if keep == gtk::INVALID_LIST_POSITION {
            0
        } else {
            keep.min(n - 1)
        };
        self.selection.set_selected(at);
        self.list.scroll_to(at, gtk::ListScrollFlags::NONE, None);
    }

    fn show_empty(&self, query: &str) {
        self.stack.set_visible_child_name("empty");
        let (title, description) = match &self.store {
            Err(e) => ("History Unavailable", e.clone()),
            Ok(_) if !query.trim().is_empty() => (
                "No Matches",
                "Nothing you copied contains that text.".to_owned(),
            ),
            Ok(_) => (
                "Nothing Copied Yet",
                "Copy some text, an image or files and they will show up here.".to_owned(),
            ),
        };
        self.empty.set_title(title);
        self.empty.set_description(Some(&description));
    }

    /// When there is no history at all, says why if it's the extension.
    fn explain_if_empty(self: &Rc<Self>) {
        if !self.entries.borrow().is_empty() || self.store.is_err() {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let state = daemon::run_async(async {
                let conn = zbus::Connection::session().await.ok()?;
                Some(gnome_extension::state(&conn).await)
            })
            .await
            .flatten();
            let Some(history) = weak.upgrade() else {
                return;
            };
            let reason = match state {
                Some(ExtensionState::NotInstalled) => {
                    "Clipboard history needs the Kairo GNOME Shell extension, which isn't \
                     installed."
                }
                Some(ExtensionState::NeedsRelogin) => {
                    "The Kairo GNOME Shell extension is installed. Log out and back in so \
                     GNOME loads it, then copy something."
                }
                Some(ExtensionState::Disabled) => {
                    "The Kairo GNOME Shell extension is turned off. Turn it on in \
                     Kairo → Clipboard Manager, or in the Extensions app."
                }
                Some(ExtensionState::Error(_)) => {
                    "The Kairo GNOME Shell extension failed to load. Kairo → Clipboard \
                     Manager shows the error."
                }
                _ => return,
            };
            if history.entries.borrow().is_empty() && history.search.text().is_empty() {
                history.empty.set_title("Not Recording Yet");
                history.empty.set_description(Some(reason));
            }
        });
    }

    fn move_selection(&self, delta: i32) {
        let n = self.items.n_items() as i32;
        if n == 0 {
            return;
        }
        let at = (self.selection.selected() as i32 + delta).clamp(0, n - 1) as u32;
        self.selection.set_selected(at);
        self.list.scroll_to(at, gtk::ListScrollFlags::NONE, None);
    }

    fn act(&self, position: u32, action: Action) {
        let (Some(entry), Ok(store)) = (self.entry_at(position), &self.store) else {
            return;
        };
        let result = match action {
            Action::TogglePin => store.set_pinned(entry.id, !entry.pinned),
            Action::Remove => store.delete(entry.id),
        };
        if let Err(e) = result {
            eprintln!("kairo: {e}");
        }
        if action == Action::Remove {
            self.thumbs.borrow_mut().remove(&entry.id);
        }
        self.refresh();
    }

    fn fill(&self, row: &Row, entry: &Entry) {
        let mut details = vec![ago(entry.used)];
        if let Some(app) = self.app_name(&entry.source) {
            details.push(app);
        }
        row.thumb.set_visible(entry.kind == Kind::Image);
        row.icon.set_visible(entry.kind != Kind::Image);
        match entry.kind {
            Kind::Text => {
                row.icon.set_icon_name(Some("text-x-generic-symbolic"));
                row.title.set_label(&snippet(&entry.preview));
            }
            Kind::Files => {
                row.icon.set_icon_name(Some("folder-symbolic"));
                let paths = entry.paths();
                let names: Vec<&str> = paths
                    .iter()
                    .map(|p| p.rsplit('/').find(|s| !s.is_empty()).unwrap_or(p))
                    .collect();
                row.title.set_label(&names.join(", "));
                if paths.len() > 1 {
                    details.insert(0, format!("{} files", paths.len()));
                }
            }
            Kind::Image => {
                row.title.set_label("Image");
                row.thumb.set_paintable(self.thumbnail(entry).as_ref());
                details.insert(0, glib::format_size(entry.bytes as u64).to_string());
            }
        }
        row.subtitle.set_label(&details.join(" · "));
        row.pin.set_tooltip_text(Some(if entry.pinned {
            "Unpin (Ctrl+P)"
        } else {
            "Pin (Ctrl+P)"
        }));
        if entry.pinned {
            row.pin.add_css_class("pinned");
        } else {
            row.pin.remove_css_class("pinned");
        }
    }

    fn thumbnail(&self, entry: &Entry) -> Option<gdk::Texture> {
        if let Some(texture) = self.thumbs.borrow().get(&entry.id) {
            return Some(texture.clone());
        }
        let size = THUMB * self.window.scale_factor().max(1);
        let pixbuf =
            gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(entry.image.as_ref()?, size, size, true)
                .ok()?;
        #[allow(deprecated)] // the non-deprecated loaders can't scale while decoding
        let texture = gdk::Texture::for_pixbuf(&pixbuf);
        self.thumbs.borrow_mut().insert(entry.id, texture.clone());
        Some(texture)
    }

    fn app_name(&self, id: &str) -> Option<String> {
        // GNOME names windows without a desktop file "window:<n>".
        if id.is_empty() || id.starts_with("window:") {
            return None;
        }
        self.apps
            .borrow_mut()
            .entry(id.to_owned())
            .or_insert_with(|| {
                gio::DesktopAppInfo::new(id).map(|info| info.display_name().to_string())
            })
            .clone()
    }

    /// Puts the entry at `position` on the clipboard, closes, and pastes.
    fn paste_entry(&self, position: u32) {
        let (Some(entry), Ok(store)) = (self.entry_at(position), &self.store) else {
            return;
        };
        let clipboard = self.window.clipboard();
        let full = || store.content(entry.id).ok().flatten().unwrap_or_default();
        match entry.kind {
            Kind::Text => clipboard.set_text(&full()),
            Kind::Image => {
                let Some(texture) = entry
                    .image
                    .as_ref()
                    .and_then(|path| gdk::Texture::from_filename(path).ok())
                else {
                    self.empty_error("The copied image is missing from disk.");
                    return;
                };
                clipboard.set_texture(&texture);
            }
            Kind::Files => {
                let uris: Vec<String> = full().lines().map(str::to_owned).collect();
                if let Err(e) = clipboard.set_content(Some(&files_provider(&uris))) {
                    eprintln!("kairo: could not copy files: {e}");
                    return;
                }
            }
        }
        crate::paste::close_then_paste(&self.window, self.paste);
    }

    fn empty_error(&self, message: &str) {
        self.stack.set_visible_child_name("empty");
        self.empty.set_title("Can't Paste That");
        self.empty.set_description(Some(message));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    TogglePin,
    Remove,
}

impl Row {
    fn new() -> Self {
        // As wide as a thumbnail, so titles line up whatever the row shows.
        let icon = gtk::Image::builder()
            .pixel_size(18)
            .width_request(THUMB)
            .css_classes(["clip-icon"])
            .build();
        // An Image scales its texture to the pixel size, at any display scale.
        let thumb = gtk::Image::builder()
            .pixel_size(THUMB)
            .css_classes(["clip-thumb"])
            .build();
        let title = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .lines(2)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["clip-title"])
            .build();
        let subtitle = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["clip-subtitle"])
            .build();
        let pin = gtk::Button::builder()
            .icon_name("view-pin-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "clip-action", "clip-pin"])
            .build();
        Self {
            icon,
            thumb,
            title,
            subtitle,
            pin,
        }
    }

    fn layout(&self, remove: &gtk::Button) -> gtk::Box {
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        text.append(&self.title);
        text.append(&self.subtitle);
        let row = gtk::Box::builder()
            .spacing(12)
            .css_classes(["clip-row"])
            .build();
        let lead = gtk::Box::builder().valign(gtk::Align::Center).build();
        lead.append(&self.icon);
        lead.append(&self.thumb);
        row.append(&lead);
        row.append(&text);
        row.append(&self.pin);
        row.append(remove);
        row
    }
}

/// Copied files, in the forms file managers and other apps read.
fn files_provider(uris: &[String]) -> gdk::ContentProvider {
    let bytes = |s: String| glib::Bytes::from_owned(s.into_bytes());
    let paths: Vec<String> = uris
        .iter()
        .map(|u| kairo_clipboard::uri_to_path(u))
        .collect();
    gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_bytes(
            "x-special/gnome-copied-files",
            &bytes(format!("copy\n{}", uris.join("\n"))),
        ),
        gdk::ContentProvider::for_bytes(
            "text/uri-list",
            &bytes(format!("{}\r\n", uris.join("\r\n"))),
        ),
        gdk::ContentProvider::for_bytes("text/plain;charset=utf-8", &bytes(paths.join("\n"))),
    ])
}

/// The first two lines of a text, with blank lines and indentation dropped.
/// (The label's two-line limit counts per paragraph, so cap them here.)
fn snippet(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect();
    let joined = lines.join("\n");
    match joined.char_indices().nth(300) {
        Some((end, _)) => joined[..end].to_owned(),
        None => joined,
    }
}

/// "Just now", "5 min ago", "Yesterday", "Nov 3".
fn ago(unix_ms: i64) -> String {
    let secs = (glib::real_time() / 1000 - unix_ms) / 1000;
    match secs {
        ..60 => "Just now".to_owned(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        86_400..172_800 => "Yesterday".to_owned(),
        _ => glib::DateTime::from_unix_local(unix_ms / 1000)
            .and_then(|t| t.format("%b %-e"))
            .map(|s| s.to_string())
            .unwrap_or_default(),
    }
}
