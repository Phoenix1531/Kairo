//! Emoji & Symbol Picker: search or browse, then copy and paste into the
//! app that had focus.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use kairo_config::{Config, EmojiHistory};
use kairo_emoji::{ENTRIES, Entry, Group};

use crate::daemon;

const WINDOW_NAME: &str = "kairo-emoji-picker";
/// Portal restore token, so pasting asks for keyboard access only once.
const PASTE_TOKEN: &str = "remote-desktop-token";
/// Search results beyond this are noise; capping keeps every keystroke cheap.
const MAX_RESULTS: usize = 400;
/// Hand ✋ in tones 0–5, for the tone selector.
const TONE_HANDS: [&str; 6] = ["✋", "✋🏻", "✋🏼", "✋🏽", "✋🏾", "✋🏿"];

/// What the grid shows when the search is empty.
#[derive(Clone, Copy, PartialEq)]
enum Section {
    Recent,
    Group(Group),
}

struct Picker {
    window: adw::ApplicationWindow,
    search: gtk::SearchEntry,
    /// Indices into `ENTRIES`, as strings (the cheapest list model GTK has).
    items: gtk::StringList,
    selection: gtk::SingleSelection,
    grid: gtk::GridView,
    stack: gtk::Stack,
    tabs: Vec<(Section, gtk::ToggleButton)>,
    tone_button: gtk::MenuButton,
    preview: gtk::Label,
    name: gtk::Label,
    section: Cell<Section>,
    tone: Cell<u8>,
    history: RefCell<EmojiHistory>,
    paste: bool,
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

    let config = Config::load().unwrap_or_default().emoji_picker;
    let history = EmojiHistory::load();

    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search emoji and symbols")
        .hexpand(true)
        .build();
    let tone_button = gtk::MenuButton::builder()
        .tooltip_text("Skin tone")
        .css_classes(["flat", "tone-button"])
        .build();
    let header = adw::HeaderBar::builder()
        .title_widget(&search)
        .show_start_title_buttons(false)
        .build();
    header.pack_end(&tone_button);

    let tab_strip = gtk::Box::builder()
        .spacing(2)
        .css_classes(["emoji-tabs"])
        .build();
    let mut sections = vec![Section::Recent];
    sections.extend(Group::ALL.map(Section::Group));
    let mut tabs = Vec::new();
    let mut first: Option<gtk::ToggleButton> = None;
    for section in sections {
        let (glyph, tooltip) = match section {
            Section::Recent => ("🕘", "Recently Used"),
            Section::Group(g) => (g.glyph(), g.label()),
        };
        if section == Section::Group(Group::Arrows) {
            tab_strip.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        }
        let tab = gtk::ToggleButton::builder()
            .label(glyph)
            .tooltip_text(tooltip)
            .css_classes(["flat", "emoji-tab"])
            .build();
        match &first {
            Some(first) => tab.set_group(Some(first)),
            None => first = Some(tab.clone()),
        }
        tab_strip.append(&tab);
        tabs.push((section, tab));
    }
    let tab_scroller = gtk::ScrolledWindow::builder()
        .child(&tab_strip)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .build();

    let items = gtk::StringList::new(&[]);
    let selection = gtk::SingleSelection::builder()
        .model(&items)
        .autoselect(true)
        .build();
    let factory = gtk::SignalListItemFactory::new();
    let grid = gtk::GridView::builder()
        .model(&selection)
        .factory(&factory)
        .min_columns(6)
        .max_columns(12)
        .single_click_activate(true)
        .css_classes(["emoji-grid"])
        .build();
    let grid_scroller = gtk::ScrolledWindow::builder()
        .child(&grid)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();
    let empty = adw::StatusPage::builder()
        .icon_name("kairo-emoji")
        .title("No Matches")
        .description("Try another word, like “heart”, “arrow” or “euro”.")
        .css_classes(["compact"])
        .build();
    let stack = gtk::Stack::new();
    stack.add_named(&grid_scroller, Some("grid"));
    stack.add_named(&empty, Some("empty"));

    let preview = gtk::Label::builder().css_classes(["emoji-preview"]).build();
    let name = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["emoji-name"])
        .build();
    let hint = gtk::Label::builder()
        .xalign(0.0)
        .label(if config.paste {
            "Enter inserts · Esc closes"
        } else {
            "Enter copies · Esc closes"
        })
        .css_classes(["emoji-hint"])
        .build();
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .hexpand(true)
        .build();
    text.append(&name);
    text.append(&hint);
    let footer = gtk::Box::builder()
        .spacing(12)
        .css_classes(["emoji-footer"])
        .build();
    footer.append(&preview);
    footer.append(&text);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&tab_scroller);
    content.append(&stack);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&content));
    view.add_bottom_bar(&footer);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Emoji & Symbols")
        .default_width(460)
        .default_height(500)
        .content(&view)
        .build();
    window.set_widget_name(WINDOW_NAME);
    window.add_css_class("emoji-picker");
    search.set_key_capture_widget(Some(&window));

    let picker = Rc::new(Picker {
        window: window.clone(),
        search,
        items,
        selection,
        grid,
        stack,
        tabs,
        tone_button,
        preview,
        name,
        section: Cell::new(Section::Recent),
        tone: Cell::new(config.skin_tone.min(5)),
        history: RefCell::new(history),
        paste: config.paste,
    });
    picker.connect(&factory);
    picker.build_tone_menu();

    let start = if picker.history.borrow().recent.is_empty() {
        Section::Group(Group::Smileys)
    } else {
        Section::Recent
    };
    picker.show_section(start);
    window.present();
    picker.search.grab_focus();
    // The picker owns itself for as long as the window is open.
    let holder = RefCell::new(Some(picker));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
}

fn entry_at(items: &gtk::StringList, position: u32) -> Option<&'static Entry> {
    let index: usize = items.string(position)?.parse().ok()?;
    ENTRIES.get(index)
}

fn index_of(entry: &Entry) -> usize {
    // Entries are elements of ENTRIES, so pointer offset is their index.
    (entry as *const Entry as usize - ENTRIES.as_ptr() as usize) / size_of::<Entry>()
}

impl Picker {
    fn connect(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            item.set_child(Some(&gtk::Label::new(None)));
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let (Some(item), Some(picker)) = (item.downcast_ref::<gtk::ListItem>(), weak.upgrade())
            else {
                return;
            };
            let Some(label) = item.child().and_downcast::<gtk::Label>() else {
                return;
            };
            let Some(entry) = entry_at(&picker.items, item.position()) else {
                return;
            };
            label.set_label(entry.with_tone(picker.tone.get()));
            label.set_tooltip_text(Some(entry.name));
            label.set_css_classes(if entry.group.is_emoji() {
                &["emoji-cell"]
            } else {
                &["emoji-cell", "symbol"]
            });
        });

        let weak = Rc::downgrade(self);
        self.grid.connect_activate(move |_, position| {
            if let Some(picker) = weak.upgrade() {
                picker.insert(position);
            }
        });
        let weak = Rc::downgrade(self);
        self.selection.connect_selected_notify(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.update_footer();
            }
        });

        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |search| {
            if let Some(picker) = weak.upgrade() {
                picker.filter(&search.text());
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_activate(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.insert(picker.selection.selected());
            }
        });
        let weak = Rc::downgrade(self);
        self.search.connect_stop_search(move |_| {
            if let Some(picker) = weak.upgrade() {
                picker.window.close();
            }
        });
        // Arrow keys move through the grid while the search keeps focus.
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(picker) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let columns = picker.columns();
            let delta = match key {
                gtk::gdk::Key::Down => columns,
                gtk::gdk::Key::Up => -columns,
                gtk::gdk::Key::Left if picker.search.text().is_empty() => -1,
                gtk::gdk::Key::Right if picker.search.text().is_empty() => 1,
                _ => return glib::Propagation::Proceed,
            };
            picker.move_selection(delta);
            glib::Propagation::Stop
        });
        self.search.add_controller(keys);

        let window_keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        window_keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape
                && let Some(picker) = weak.upgrade()
            {
                picker.window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.window.add_controller(window_keys);

        for (section, tab) in &self.tabs {
            let weak = Rc::downgrade(self);
            let section = *section;
            tab.connect_clicked(move |tab| {
                if let (true, Some(picker)) = (tab.is_active(), weak.upgrade()) {
                    picker.search.set_text("");
                    picker.show_section(section);
                }
            });
        }
    }

    fn build_tone_menu(self: &Rc<Self>) {
        let row = gtk::Box::builder().spacing(4).margin_top(4).build();
        let popover = gtk::Popover::builder().child(&row).build();
        for (tone, hand) in TONE_HANDS.iter().enumerate() {
            let button = gtk::Button::builder()
                .label(*hand)
                .css_classes(["flat", "emoji-cell"])
                .build();
            let weak = Rc::downgrade(self);
            let popover = popover.clone();
            button.connect_clicked(move |_| {
                popover.popdown();
                if let Some(picker) = weak.upgrade() {
                    picker.set_tone(tone as u8);
                }
            });
            row.append(&button);
        }
        self.tone_button.set_popover(Some(&popover));
        self.tone_button
            .set_label(TONE_HANDS[usize::from(self.tone.get())]);
    }

    fn set_tone(&self, tone: u8) {
        self.tone.set(tone);
        self.tone_button.set_label(TONE_HANDS[usize::from(tone)]);
        // Rebind every cell so toned emoji redraw.
        let n = self.items.n_items();
        self.items.items_changed(0, n, n);
        self.update_footer();
        let mut config = Config::load().unwrap_or_default();
        config.emoji_picker.skin_tone = tone;
        let _ = config.save();
    }

    fn show_section(&self, section: Section) {
        self.section.set(section);
        for (s, tab) in &self.tabs {
            if *s == section && !tab.is_active() {
                tab.set_active(true);
            }
        }
        let entries: Vec<&Entry> = match section {
            Section::Recent => self
                .history
                .borrow()
                .recent
                .iter()
                .filter_map(|u| kairo_emoji::find(&u.text))
                .collect(),
            Section::Group(group) => kairo_emoji::group(group).collect(),
        };
        self.set_entries(&entries);
    }

    fn filter(&self, query: &str) {
        if query.trim().is_empty() {
            self.show_section(self.section.get());
            return;
        }
        let history = self.history.borrow();
        let mut results = kairo_emoji::search(query, |e| history.uses(e.text).min(10) * 3);
        results.truncate(MAX_RESULTS);
        drop(history);
        self.set_entries(&results);
    }

    fn set_entries(&self, entries: &[&Entry]) {
        let indices: Vec<String> = entries.iter().map(|e| index_of(e).to_string()).collect();
        let indices: Vec<&str> = indices.iter().map(String::as_str).collect();
        self.items.splice(0, self.items.n_items(), &indices);
        self.stack
            .set_visible_child_name(if entries.is_empty() { "empty" } else { "grid" });
        if !entries.is_empty() {
            self.selection.set_selected(0);
            self.grid.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
        self.update_footer();
    }

    fn columns(&self) -> i32 {
        // GridView doesn't expose its column count; derive it from the cell
        // width the theme gives us.
        let cell = self.grid.first_child().map_or(40, |c| c.width().max(1));
        (self.grid.width() / cell).max(1)
    }

    fn move_selection(&self, delta: i32) {
        let n = self.items.n_items() as i32;
        if n == 0 {
            return;
        }
        let at = (self.selection.selected() as i32 + delta).clamp(0, n - 1) as u32;
        self.selection.set_selected(at);
        self.grid.scroll_to(at, gtk::ListScrollFlags::NONE, None);
    }

    fn update_footer(&self) {
        match entry_at(&self.items, self.selection.selected()) {
            Some(entry) => {
                self.preview.set_label(entry.with_tone(self.tone.get()));
                self.name.set_label(&capitalize(entry.name));
            }
            None => {
                self.preview.set_label("");
                self.name.set_label("");
            }
        }
    }

    /// Copies the entry at `position`, closes, and pastes into the app that
    /// regains focus.
    fn insert(&self, position: u32) {
        let Some(entry) = entry_at(&self.items, position) else {
            return;
        };
        let text = entry.with_tone(self.tone.get());
        // Copy while our window still has focus; Wayland ignores clipboard
        // writes from unfocused surfaces.
        self.window.clipboard().set_text(text);
        {
            let mut history = self.history.borrow_mut();
            history.push(entry.text);
            let _ = history.save();
        }

        let Some(app) = self.window.application() else {
            return;
        };
        let hold = app.hold();
        // Close after the current event: tearing down the window that is
        // handling a click leaves GTK's pointer state stuck.
        let window = self.window.clone();
        glib::idle_add_local_once(move || window.close());
        if !self.paste {
            return;
        }
        glib::spawn_future_local(async move {
            let _hold = hold;
            // Give the compositor time to hand focus back to the previous app.
            glib::timeout_future(Duration::from_millis(180)).await;
            let token = kairo_config::load_state(PASTE_TOKEN);
            match daemon::run_async(
                async move { kairo_platform::paste::paste(token.as_deref()).await },
            )
            .await
            {
                Some(Ok(Some(token))) => {
                    let _ = kairo_config::save_state(PASTE_TOKEN, &token);
                }
                Some(Ok(None)) => {}
                Some(Err(e)) => eprintln!("kairo: paste failed, text is on the clipboard: {e}"),
                None => eprintln!("kairo: paste task failed"),
            }
        });
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
