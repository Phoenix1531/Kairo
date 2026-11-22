//! Per-utility page: General and Shortcuts tabs.

use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::glib;
use kairo_color::Format;
use kairo_config::TextExtractorConfig;
use kairo_core::{Capability, UtilityId};
use kairo_platform::gnome_extension::{self, ExtensionState};
use kairo_platform::{Compositor, Support};

use crate::catalog;
use crate::daemon;
use crate::shell::Shell;
use crate::widgets;

pub fn page(shell: &Rc<Shell>, id: UtilityId) -> adw::NavigationPage {
    let tabs = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .transition_duration(120)
        .build();
    tabs.add_named(&general(shell, id), Some("general"));
    tabs.add_named(&shortcuts(shell, id), Some("shortcuts"));

    let tab_list = widgets::nav_list();
    tab_list.append(&widgets::nav_row("kairo-general-muted", "General"));
    tab_list.append(&widgets::nav_row("kairo-keyboard-muted", "Shortcuts"));
    tab_list.connect_row_selected(glib::clone!(
        #[weak]
        tabs,
        move |_, row| {
            let name = match row.map(|r| r.index()) {
                Some(1) => "shortcuts",
                _ => "general",
            };
            tabs.set_visible_child_name(name);
        }
    ));
    tab_list.select_row(tab_list.row_at_index(0).as_ref());

    let tab_pane = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(220)
        .margin_top(12)
        .css_classes(["subnav-pane"])
        .build();
    tab_pane.append(&tab_list);

    let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    content.append(&tab_pane);
    content.append(&tabs);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content));
    adw::NavigationPage::builder()
        .title(id.display_name())
        .tag(id.as_str())
        .child(&view)
        .build()
}

fn general(shell: &Rc<Shell>, id: UtilityId) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(820);

    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    text.append(&widgets::label(id.display_name(), &["detail-title"]));
    text.append(&widgets::wrapping_label(
        id.description(),
        &["page-subtitle"],
    ));
    let switch = gtk::Switch::builder()
        .action_name(format!("win.enable-{id}"))
        .valign(gtk::Align::Center)
        .build();
    switch.update_property(&[gtk::accessible::Property::Label(&format!(
        "Enable {}",
        id.display_name()
    ))]);
    let header = gtk::Box::builder().spacing(16).build();
    header.append(&widgets::icon_tile(catalog::icon(id), true));
    header.append(&text);
    header.append(&switch);
    body.append(&header);

    match id {
        UtilityId::TextExtractor => body.append(&text_extractor_options(shell)),
        UtilityId::ColorPicker => body.append(&color_picker_options(shell)),
        UtilityId::EmojiPicker => body.append(&emoji_picker_options(shell)),
        UtilityId::Clipboard => body.append(&clipboard_options(shell)),
    }
    body.append(&availability(shell, id));
    scroller
}

fn text_extractor_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("General").build();
    let current = shell.config.borrow().text_extractor.clone();
    type Field = fn(&mut TextExtractorConfig) -> &mut bool;
    let options: [(&str, &str, &str, bool, Field); 3] = [
        (
            "kairo-copy",
            "Copy result to clipboard",
            "Automatically copy extracted text",
            current.copy_to_clipboard,
            |c| &mut c.copy_to_clipboard,
        ),
        (
            "kairo-eye",
            "Show result window",
            "Review the extracted text before copying",
            current.show_result_window,
            |c| &mut c.show_result_window,
        ),
        (
            "kairo-sound",
            "Play sound",
            "Play a short sound when text is extracted",
            current.play_sound,
            |c| &mut c.play_sound,
        ),
    ];
    for (icon, title, subtitle, active, field) in options {
        group.add(&switch_row(
            shell.weak(),
            icon,
            title,
            subtitle,
            active,
            field,
        ));
    }
    group
}

fn switch_row(
    shell: Weak<Shell>,
    icon: &str,
    title: &str,
    subtitle: &str,
    active: bool,
    field: fn(&mut TextExtractorConfig) -> &mut bool,
) -> adw::ActionRow {
    let switch = gtk::Switch::builder()
        .active(active)
        .valign(gtk::Align::Center)
        .build();
    switch.connect_active_notify(move |switch| {
        if let Some(shell) = shell.upgrade() {
            *field(&mut shell.config.borrow_mut().text_extractor) = switch.is_active();
            shell.save();
        }
    });
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .activatable_widget(&switch)
        .build();
    row.add_prefix(&widgets::icon(icon, 22));
    row.add_suffix(&switch);
    row
}

fn color_picker_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Behavior").build();
    let current = shell.config.borrow().color_picker.clone();

    let labels: Vec<&str> = Format::ALL.iter().map(|f| f.label()).collect();
    let format_row = adw::ComboRow::builder()
        .title("Copy format")
        .subtitle("Copied to the clipboard as soon as you pick")
        .model(&gtk::StringList::new(&labels))
        .selected(
            Format::ALL
                .iter()
                .position(|f| *f == current.copy_format)
                .unwrap_or(0) as u32,
        )
        .build();
    format_row.add_prefix(&widgets::icon("kairo-copy", 22));
    let weak = shell.weak();
    format_row.connect_selected_notify(move |row| {
        let (Some(shell), Some(format)) =
            (weak.upgrade(), Format::ALL.get(row.selected() as usize))
        else {
            return;
        };
        shell.config.borrow_mut().color_picker.copy_format = *format;
        shell.save();
    });
    group.add(&format_row);

    let editor = gtk::Switch::builder()
        .active(current.open_editor)
        .valign(gtk::Align::Center)
        .build();
    let weak = shell.weak();
    editor.connect_active_notify(move |switch| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().color_picker.open_editor = switch.is_active();
            shell.save();
        }
    });
    let editor_row = adw::ActionRow::builder()
        .title("Open editor after picking")
        .subtitle("Show every format, contrast and history")
        .activatable_widget(&editor)
        .build();
    editor_row.add_prefix(&widgets::icon("kairo-eye", 22));
    editor_row.add_suffix(&editor);
    group.add(&editor_row);

    let pick = adw::ActionRow::builder()
        .title("Pick a color now")
        .subtitle("Click to pick · arrows nudge · scroll zooms · Esc cancels")
        .activatable(true)
        .build();
    pick.add_prefix(&widgets::icon("kairo-color-picker", 22));
    pick.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    pick.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::ColorPicker);
        }
    });
    group.add(&pick);
    group
}

fn emoji_picker_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Behavior").build();
    let current = shell.config.borrow().emoji_picker.clone();

    let paste = gtk::Switch::builder()
        .active(current.paste)
        .valign(gtk::Align::Center)
        .build();
    let weak = shell.weak();
    paste.connect_active_notify(move |switch| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().emoji_picker.paste = switch.is_active();
            shell.save();
        }
    });
    let paste_row = adw::ActionRow::builder()
        .title("Paste into the active app")
        .subtitle(
            "Presses Ctrl+V after copying (Ctrl+Shift+V in terminals). Without \
             the GNOME extension, the desktop asks once for keyboard access.",
        )
        .activatable_widget(&paste)
        .build();
    paste_row.add_prefix(&widgets::icon("kairo-keyboard", 22));
    paste_row.add_suffix(&paste);
    group.add(&paste_row);

    const TONES: [&str; 6] = [
        "Default",
        "Light",
        "Medium-light",
        "Medium",
        "Medium-dark",
        "Dark",
    ];
    let tone_row = adw::ComboRow::builder()
        .title("Skin tone")
        .subtitle("Used for people and hand emoji")
        .model(&gtk::StringList::new(&TONES))
        .selected(u32::from(current.skin_tone.min(5)))
        .build();
    tone_row.add_prefix(&widgets::icon("kairo-emoji", 22));
    let weak = shell.weak();
    tone_row.connect_selected_notify(move |row| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().emoji_picker.skin_tone = row.selected().min(5) as u8;
            shell.save();
        }
    });
    group.add(&tone_row);

    let open = adw::ActionRow::builder()
        .title("Open the picker now")
        .subtitle("Type to search · arrows move · Enter inserts · Esc closes")
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon("kairo-emoji", 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::EmojiPicker);
        }
    });
    group.add(&open);
    group
}

fn clipboard_options(shell: &Rc<Shell>) -> gtk::Box {
    let groups = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .build();
    if shell.session.compositor == Compositor::Gnome {
        groups.append(&extension_status(shell));
    }

    let group = adw::PreferencesGroup::builder().title("Behavior").build();
    let current = shell.config.borrow().clipboard.clone();

    let paste = gtk::Switch::builder()
        .active(current.paste)
        .valign(gtk::Align::Center)
        .build();
    let weak = shell.weak();
    paste.connect_active_notify(move |switch| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().clipboard.paste = switch.is_active();
            shell.save();
        }
    });
    let paste_row = adw::ActionRow::builder()
        .title("Paste into the active app")
        .subtitle(
            "Presses Ctrl+V after you pick an entry (Ctrl+Shift+V in terminals). \
             Without the GNOME extension, the desktop asks once for keyboard access.",
        )
        .activatable_widget(&paste)
        .build();
    paste_row.add_prefix(&widgets::icon("kairo-keyboard", 22));
    paste_row.add_suffix(&paste);
    group.add(&paste_row);

    let size = adw::SpinRow::builder()
        .title("History size")
        .subtitle("Older entries are deleted; pinned ones are always kept")
        .adjustment(&gtk::Adjustment::new(
            f64::from(current.max_entries),
            50.0,
            5000.0,
            50.0,
            500.0,
            0.0,
        ))
        .build();
    size.add_prefix(&widgets::icon("kairo-clipboard", 22));
    let weak = shell.weak();
    size.connect_value_notify(move |row| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().clipboard.max_entries = row.value() as u32;
            shell.save();
        }
    });
    group.add(&size);

    let open = adw::ActionRow::builder()
        .title("Open clipboard history now")
        .subtitle("Type to search · Enter pastes · Ctrl+P pins · Esc closes")
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon("kairo-clipboard", 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::Clipboard);
        }
    });
    group.add(&open);

    let clear = gtk::Button::builder()
        .label("Clear")
        .valign(gtk::Align::Center)
        .css_classes(["destructive-action"])
        .build();
    let clear_row = adw::ActionRow::builder()
        .title("Clear history")
        .subtitle("Deletes everything except pinned entries")
        .build();
    clear_row.add_prefix(&widgets::icon("kairo-files", 22));
    clear_row.add_suffix(&clear);
    let weak = shell.weak();
    clear.connect_clicked(move |button| {
        if let Some(shell) = weak.upgrade() {
            confirm_clear(&shell, button);
        }
    });
    group.add(&clear_row);

    groups.append(&group);
    groups
}

fn confirm_clear(shell: &Rc<Shell>, parent: &gtk::Button) {
    let dialog = adw::AlertDialog::new(
        Some("Clear Clipboard History?"),
        Some("Everything you copied is deleted, except pinned entries. This can't be undone."),
    );
    dialog.add_responses(&[("cancel", "Cancel"), ("clear", "Clear")]);
    dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    let weak = shell.weak();
    dialog.connect_response(None, move |_, response| {
        let Some(shell) = weak.upgrade() else { return };
        if response != "clear" {
            return;
        }
        match kairo_clipboard::Store::open_default().and_then(|store| store.clear()) {
            Ok(()) => shell.toast("Clipboard history cleared"),
            Err(e) => shell.toast(&e.to_string()),
        }
    });
    dialog.present(Some(parent));
}

/// Whether GNOME is running the extension that clipboard history needs.
fn extension_status(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("GNOME Shell Extension")
        .description(
            "GNOME only lets its own extensions watch the clipboard, so Kairo \
             ships a small one that passes each copy to the Kairo service.",
        )
        .build();
    let row = adw::ActionRow::builder()
        .title("Kairo extension")
        .subtitle("Checking…")
        .build();
    row.add_prefix(&widgets::icon("kairo-service", 22));
    group.add(&row);
    refresh_extension_row(shell.weak(), row);
    group
}

fn refresh_extension_row(shell: Weak<Shell>, row: adw::ActionRow) {
    glib::spawn_future_local(async move {
        let state = daemon::run_async(async {
            let conn = zbus::Connection::session().await.ok()?;
            Some(gnome_extension::state(&conn).await)
        })
        .await
        .flatten()
        .unwrap_or(ExtensionState::Unknown);
        let subtitle = match &state {
            ExtensionState::Active => "On. Copies are being recorded.".to_owned(),
            ExtensionState::Disabled => "Installed but turned off.".to_owned(),
            ExtensionState::NeedsRelogin => {
                "Installed. Log out and back in so GNOME loads it.".to_owned()
            }
            ExtensionState::NotInstalled => format!(
                "Not installed. Install extensions/gnome-shell/{} from the Kairo \
                 sources, then log out and back in.",
                gnome_extension::UUID
            ),
            ExtensionState::Error(e) => format!("Failed to load: {e}"),
            ExtensionState::Unknown => "Couldn't ask GNOME Shell.".to_owned(),
        };
        row.set_subtitle(&subtitle);
        if state != ExtensionState::Disabled {
            return;
        }
        let button = gtk::Button::builder()
            .label("Turn On")
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let row_for_click = row.clone();
        button.connect_clicked(move |button| {
            button.set_sensitive(false);
            let (shell, row) = (shell.clone(), row_for_click.clone());
            let button = button.clone();
            glib::spawn_future_local(async move {
                let enabled = daemon::run_async(async {
                    let conn = zbus::Connection::session().await?;
                    gnome_extension::enable(&conn).await
                })
                .await;
                row.remove(&button);
                if !matches!(enabled, Some(Ok(true)))
                    && let Some(shell) = shell.upgrade()
                {
                    shell.toast("GNOME Shell didn't turn the extension on");
                }
                refresh_extension_row(shell, row);
            });
        });
        row.add_suffix(&button);
    });
}

fn availability(shell: &Rc<Shell>, id: UtilityId) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("On This Desktop")
        .description(format!(
            "How {} {} provides what {} needs.",
            shell.session.compositor,
            shell.session.kind,
            id.display_name()
        ))
        .build();

    let required = id.required_capabilities();
    let optional = catalog::optional_capabilities(id);
    if required.is_empty() && optional.is_empty() {
        group.add(
            &adw::ActionRow::builder()
                .title("No special permissions")
                .subtitle("Works the same on every desktop")
                .build(),
        );
        return group;
    }

    let entries: Vec<(Capability, bool)> = required
        .iter()
        .map(|c| (*c, true))
        .chain(optional.iter().map(|c| (*c, false)))
        .collect();
    let rows: Vec<(Capability, adw::ActionRow, gtk::Box)> = entries
        .into_iter()
        .map(|(cap, needed)| {
            let title = if needed {
                cap.display_name().to_owned()
            } else {
                format!("{} (optional)", cap.display_name())
            };
            let row = adw::ActionRow::builder()
                .title(title)
                .subtitle("Checking…")
                .use_markup(false)
                .build();
            let status = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.add_suffix(&status);
            group.add(&row);
            (cap, row, status)
        })
        .collect();

    let session = shell.session.clone();
    shell.with_portals(move |portals| {
        for (cap, row, status) in rows {
            let support: Support = session.support(cap, &portals);
            row.set_subtitle(&widgets::support_detail(support));
            status.append(&widgets::support_status(support));
        }
    });
    group
}

fn shortcuts(shell: &Rc<Shell>, id: UtilityId) -> gtk::ScrolledWindow {
    let (scroller, body) = widgets::page_body(820);

    let shortcut_group = adw::PreferencesGroup::builder().title("Shortcut").build();
    let accel = shell.config.borrow().utility(id).shortcut;
    let row = adw::ActionRow::builder()
        .title(format!("Open {}", id.display_name()))
        .use_markup(false)
        .build();
    row.add_prefix(&widgets::icon("kairo-keyboard", 22));
    match accel {
        Some(accel) => {
            let chip = widgets::shortcut_chip(&catalog::format_accel(&accel));
            chip.set_valign(gtk::Align::Center);
            row.add_suffix(&chip);
        }
        None => row.set_subtitle("No shortcut set"),
    }
    shortcut_group.add(&row);
    body.append(&shortcut_group);

    if crate::shortcuts::managed() {
        shortcut_group.set_description(Some(if crate::implemented(id) {
            "Registered in GNOME's keyboard settings while this utility is turned on."
        } else {
            "Registered in GNOME's keyboard settings once this utility is available."
        }));
        return scroller;
    }

    let command = format!("kairo trigger {id}");
    let setup = adw::PreferencesGroup::builder()
        .title("Bind It on This Desktop")
        .description(
            "Kairo can't register global shortcuts by itself yet. Until it can, \
             add a custom shortcut in your desktop settings that runs this command.",
        )
        .build();

    let command_row = adw::ActionRow::builder()
        .title(command.as_str())
        .subtitle("Command")
        .title_selectable(true)
        .css_classes(["property"])
        .build();
    command_row.add_prefix(&widgets::icon("kairo-terminal", 22));
    let copy = gtk::Button::builder()
        .child(&widgets::icon("kairo-copy", 18))
        .tooltip_text("Copy command")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let weak = shell.weak();
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&command);
        if let Some(shell) = weak.upgrade() {
            shell.toast("Command copied");
        }
    });
    command_row.add_suffix(&copy);
    setup.add(&command_row);

    if shell.session.compositor == Compositor::Gnome {
        let open = adw::ActionRow::builder()
            .title("Open Keyboard Settings")
            .subtitle("Keyboard Shortcuts → Custom Shortcuts → Add Shortcut")
            .activatable(true)
            .build();
        open.add_prefix(&widgets::icon("kairo-settings", 22));
        open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let weak = shell.weak();
        open.connect_activated(move |_| {
            let launched = std::process::Command::new("gnome-control-center")
                .arg("keyboard")
                .spawn();
            if let (Err(e), Some(shell)) = (launched, weak.upgrade()) {
                shell.toast(&format!("Could not open Settings: {e}"));
            }
        });
        setup.add(&open);
    }
    body.append(&setup);
    scroller
}
