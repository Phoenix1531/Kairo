//! Per-utility page: everything about one utility on a single scrolling
//! page (on/off, options, shortcut, what this desktop supports).

use std::cell::Cell;
use std::rc::{Rc, Weak};

use adw::prelude::*;
use gtk::glib;
use kairo_color::Format;
use kairo_config::zones::{WindowZonesConfig, ZoneLayout};
use kairo_config::{AlwaysOnTopConfig, ClosingEffectConfig, Config, Intensity, PasteFeedbackConfig};
use kairo_voice::languages::{self, LANGUAGES};
use kairo_voice::models::Size;
use kairo_core::{Capability, UtilityId};
use kairo_platform::gnome_extension::{self, ExtensionState};
use kairo_platform::{Compositor, Support};

use crate::catalog;
use crate::daemon;
use crate::shell::Shell;
use crate::widgets;
use crate::zone_editor::Editor;

pub fn page(shell: &Rc<Shell>, id: UtilityId) -> adw::NavigationPage {
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&content(shell, id)));
    adw::NavigationPage::builder()
        .title(id.display_name())
        .tag(id.as_str())
        .child(&view)
        .build()
}

fn content(shell: &Rc<Shell>, id: UtilityId) -> gtk::ScrolledWindow {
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
        UtilityId::PasteFeedback => body.append(&paste_feedback_options(shell)),
        UtilityId::Draw => body.append(&draw_options(shell)),
        UtilityId::AppManager => body.append(&app_manager_options(shell)),
        UtilityId::ScreenTime => body.append(&screen_time_options(shell)),
        UtilityId::IdleScreen => body.append(&idle_screen_options(shell)),
        UtilityId::ClosingEffect => body.append(&closing_effect_options(shell)),
        UtilityId::Cat => body.append(&cat_options(shell)),
        UtilityId::AlwaysOnTop => body.append(&always_on_top_options(shell)),
        UtilityId::WindowZones => {
            body.append(&zone_layout_options(shell));
            body.append(&zone_snapping_options(shell));
        }
        UtilityId::MagicLamp => body.append(&magic_lamp_options(shell)),
        UtilityId::DesktopCube => body.append(&desktop_cube_options(shell)),
        UtilityId::QuickLauncher => body.append(&open_group(
            shell,
            id,
            "Apps, files and folders in your home folder, sums like 12*4, \
             commands after > and a web search",
        )),
        UtilityId::PowerRename => body.append(&open_group(
            shell,
            id,
            "Also in Files: select files, right-click, Scripts → Rename with Kairo",
        )),
        UtilityId::VoiceTyping => {
            body.append(&voice_model_options(shell));
            body.append(&voice_typing_options(shell));
        }
        UtilityId::VolumeBooster => body.append(&open_group(
            shell,
            id,
            "Up to 200%, for the speakers or headphones in use. GNOME's own volume keys go up to 150% once you've boosted",
        )),
        UtilityId::Notch => body.append(&open_group(
            shell,
            id,
            "Or click the Notch in the top bar. Right-click it (or press ⊞ Win + M) for \
             GNOME's calendar and notifications",
        )),
    }
    if id.is_launchable() {
        body.append(&shortcut(shell, id));
    }
    body.append(&availability(shell, id));
    scroller
}

fn text_extractor_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("General").build();
    let current = shell.config.borrow().text_extractor.clone();
    type Field = fn(&mut Config) -> &mut bool;
    let options: [(&str, &str, &str, bool, Field); 3] = [
        (
            "kairo-copy",
            "Copy result to clipboard",
            "Automatically copy extracted text",
            current.copy_to_clipboard,
            |c| &mut c.text_extractor.copy_to_clipboard,
        ),
        (
            "kairo-eye",
            "Show result window",
            "Review the extracted text before copying",
            current.show_result_window,
            |c| &mut c.text_extractor.show_result_window,
        ),
        (
            "kairo-sound",
            "Play sound",
            "Play a short sound when text is extracted",
            current.play_sound,
            |c| &mut c.text_extractor.play_sound,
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

/// The voice models: download, choose, remove; and the language TinyASR
/// listens for.
fn voice_model_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Voice Model")
        .description(
            "Speech becomes text on this computer, with Moonshine (MIT licence) or Telegram's TinyASR (Apache 2.0 licence). \
             Download a model once from Hugging Face; what you say never leaves your computer.",
        )
        .build();
    let chosen = shell.config.borrow().voice_typing.model.clone();
    let language = Rc::new(Cell::new(languages::language(&shell.config.borrow().voice_typing.language).1));
    let mut refreshes: Vec<Rc<dyn Fn()>> = Vec::new();
    let mut first: Option<gtk::CheckButton> = None;
    for size in Size::ALL {
        let row = adw::ActionRow::builder().build();
        let check = gtk::CheckButton::builder().active(chosen == size.as_str()).valign(gtk::Align::Center).build();
        match &first {
            Some(first) => check.set_group(Some(first)),
            None => first = Some(check.clone()),
        }
        row.add_prefix(&check);
        row.set_activatable_widget(Some(&check));
        let progress = gtk::ProgressBar::builder().valign(gtk::Align::Center).width_request(110).visible(false).build();
        let download = gtk::Button::builder().label("Download").valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("Remove this model")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        row.add_suffix(&progress);
        row.add_suffix(&download);
        row.add_suffix(&remove);
        group.add(&row);

        let refresh = {
            let (row, check, download, remove, language) = (row.clone(), check.clone(), download.clone(), remove.clone(), language.clone());
            Rc::new(move || {
                let installed = size.installed(language.get());
                row.set_title(&format!("{} · {} MB", size.label(), (size.download_size(language.get()) + 500_000) / 1_000_000));
                download.set_visible(!installed);
                remove.set_visible(installed);
                check.set_sensitive(installed);
                row.set_subtitle(&if installed { size.blurb().to_owned() } else { format!("{} (not downloaded)", size.blurb()) });
            })
        };
        refresh();
        refreshes.push(refresh.clone());
        let weak = shell.weak();
        check.connect_toggled(move |check| {
            if let (true, Some(shell)) = (check.is_active(), weak.upgrade()) {
                shell.config.borrow_mut().voice_typing.model = size.as_str().to_owned();
                shell.save();
            }
        });
        let r = refresh.clone();
        remove.connect_clicked(move |_| {
            if let Err(e) = size.remove() {
                eprintln!("kairo: removing the voice model: {e}");
            }
            r();
        });
        let (r, row_, check_, language) = (refresh.clone(), row.clone(), check.clone(), language.clone());
        download.connect_clicked(move |button| {
            button.set_visible(false);
            progress.set_visible(true);
            progress.set_fraction(0.0);
            let (sender, receiver) = std::sync::mpsc::channel();
            let language = language.get();
            std::thread::spawn(move || {
                let progress = sender.clone();
                let result = size.download(language, |done, total| {
                    let _ = progress.send(Ok((done, total)));
                });
                let _ = sender.send(result.map(|()| (0, 0)).map_err(|e| e.to_string()));
            });
            let (r, row, check, progress) = (r.clone(), row_.clone(), check_.clone(), progress.clone());
            glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                while let Ok(message) = receiver.try_recv() {
                    match message {
                        Ok((done, total)) if total > 0 => {
                            progress.set_fraction(done as f64 / total as f64);
                            row.set_subtitle(&format!("Downloading… {} of {} MB", done / 1_000_000, total / 1_000_000));
                        }
                        Ok(_) => {
                            progress.set_visible(false);
                            r();
                            // The first model downloaded is the one used.
                            check.set_active(true);
                            return glib::ControlFlow::Break;
                        }
                        Err(e) => {
                            progress.set_visible(false);
                            r();
                            row.set_subtitle(&e);
                            return glib::ControlFlow::Break;
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        });
    }

    let names: Vec<&str> = LANGUAGES.iter().map(|l| l.0).collect();
    let row = adw::ComboRow::builder()
        .title("Language you speak")
        .subtitle("For TinyASR, which downloads a pack for it")
        .model(&gtk::StringList::new(&names))
        .expression(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string"))
        .enable_search(true)
        .selected(LANGUAGES.iter().position(|l| l.1 == language.get()).map_or(0, |i| i as u32))
        .build();
    let weak = shell.weak();
    row.connect_selected_notify(move |row| {
        if let (Some(l), Some(shell)) = (LANGUAGES.get(row.selected() as usize), weak.upgrade()) {
            language.set(l.1);
            shell.config.borrow_mut().voice_typing.language = l.1.to_owned();
            shell.save();
            refreshes.iter().for_each(|refresh| refresh());
        }
    });
    group.add(&row);
    group
}

fn voice_typing_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Listening").build();
    let current = shell.config.borrow().voice_typing.clone();
    type Field = fn(&mut Config) -> &mut bool;
    let options: [(&str, &str, &str, bool, Field); 3] = [
        (
            "kairo-sound",
            "Filter background noise",
            "Ignores fans and chatter when deciding you've finished, and softens them",
            current.noise_suppression,
            |c| &mut c.voice_typing.noise_suppression,
        ),
        (
            "kairo-timer",
            "Stop when I pause",
            "Finish after 2 seconds of quiet; off waits for the shortcut, Enter or Done",
            current.auto_stop,
            |c| &mut c.voice_typing.auto_stop,
        ),
        (
            "kairo-paste-feedback",
            "Type into the app",
            "Off only copies the text",
            current.paste,
            |c| &mut c.voice_typing.paste,
        ),
    ];
    for (icon, title, subtitle, active, field) in options {
        group.add(&switch_row(shell.weak(), icon, title, subtitle, active, field));
    }
    group
}

fn switch_row(
    shell: Weak<Shell>,
    icon: &str,
    title: &str,
    subtitle: &str,
    active: bool,
    field: fn(&mut Config) -> &mut bool,
) -> adw::ActionRow {
    let switch = gtk::Switch::builder()
        .active(active)
        .valign(gtk::Align::Center)
        .build();
    switch.connect_active_notify(move |switch| {
        if let Some(shell) = shell.upgrade() {
            *field(&mut shell.config.borrow_mut()) = switch.is_active();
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

fn draw_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Draws over the live screen: meetings and videos keep running underneath. \
             Press the shortcut again to use your apps while the drawing stays, and again \
             to draw. Keys: P pen, H highlighter, E eraser, 1–7 colors, [ ] size, \
             Ctrl+Z undo, Ctrl+C copy, Ctrl+S save, Esc stop.",
        )
        .build();

    let folder = adw::ActionRow::builder()
        .title("Save folder")
        .subtitle(save_dir_label(&shell.config.borrow().draw.save_dir))
        .activatable(true)
        .build();
    folder.add_prefix(&widgets::icon("kairo-folder-open", 22));
    folder.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    folder.connect_activated(move |row| {
        let Some(shell) = weak.upgrade() else { return };
        let dialog = gtk::FileDialog::builder()
            .title("Save Annotations In")
            .modal(true)
            .build();
        let (weak, row) = (shell.weak(), row.clone());
        dialog.select_folder(
            Some(&shell.window),
            gtk::gio::Cancellable::NONE,
            move |result| {
                let (Ok(folder), Some(shell)) = (result, weak.upgrade()) else {
                    return;
                };
                if let Some(path) = folder.path() {
                    let path = path.display().to_string();
                    row.set_subtitle(&save_dir_label(&path));
                    shell.config.borrow_mut().draw.save_dir = path;
                    shell.save();
                }
            },
        );
    });
    group.add(&folder);

    let open = adw::ActionRow::builder()
        .title("Draw now")
        .subtitle("Start drawing over the screen")
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon("kairo-draw", 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::Draw);
        }
    });
    group.add(&open);
    group
}

fn app_manager_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("General").build();
    let open = adw::ActionRow::builder()
        .title("Open App Manager")
        .subtitle("apt, snap, Flatpak, AppImage and other apps, with their data")
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon("kairo-app-manager", 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::AppManager);
        }
    });
    group.add(&open);
    group
}

/// A General group with one row that opens `id`.
fn open_group(shell: &Rc<Shell>, id: UtilityId, subtitle: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("General").build();
    let open = adw::ActionRow::builder()
        .title(format!("Open {}", id.display_name()))
        .subtitle(subtitle)
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon(catalog::icon(id), 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(id);
        }
    });
    group.add(&open);
    group
}

fn idle_screen_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Shows after the minutes below without input, on every monitor. Not while a video, \
             music or a fullscreen game plays. Any key or move of the mouse ends it, and the \
             first key still reaches your app.",
        )
        .build();
    const MINUTES: [u32; 5] = [1, 2, 3, 5, 10];
    // GNOME turns the screen off (and locks) after its own idle delay.
    let screen_off = gtk::gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.session", true))
        .map(|_| gtk::gio::Settings::new("org.gnome.desktop.session").uint("idle-delay"))
        .filter(|secs| *secs > 0);
    let subtitle = move |minutes: u32| match screen_off {
        Some(secs) if minutes * 60 >= secs => format!(
            "GNOME turns the screen off after {} min, before this: pick less",
            secs / 60
        ),
        Some(secs) => format!("GNOME turns the screen off after {} min", secs / 60),
        None => "Minutes without input".to_owned(),
    };
    let current = shell.config.borrow().idle_screen.minutes;
    let labels = MINUTES.map(|m| format!("{m} min"));
    let delay = adw::ComboRow::builder()
        .title("Show after")
        .subtitle(subtitle(current))
        .model(&gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>()))
        .selected(MINUTES.iter().position(|m| *m == current).unwrap_or(3) as u32)
        .build();
    delay.add_prefix(&widgets::icon("kairo-timer", 22));
    let weak = shell.weak();
    delay.connect_selected_notify(move |row| {
        if let (Some(shell), Some(minutes)) = (weak.upgrade(), MINUTES.get(row.selected() as usize)) {
            row.set_subtitle(&subtitle(*minutes));
            shell.config.borrow_mut().idle_screen.minutes = *minutes;
            shell.save();
        }
    });
    group.add(&delay);

    const STYLES: [(&str, &str); 5] = [
        ("clock", "Clock"),
        ("text", "3D Text"),
        ("aurora", "Aurora"),
        ("bounce", "Bouncing Logo"),
        ("photos", "Photos"),
    ];
    let current = shell.config.borrow().idle_screen.clone();
    let style = adw::ComboRow::builder()
        .title("Style")
        .subtitle("How it looks")
        .model(&gtk::StringList::new(&STYLES.map(|(_, label)| label)))
        .selected(STYLES.iter().position(|(id, _)| *id == current.style).unwrap_or(0) as u32)
        .build();
    style.add_prefix(&widgets::icon("kairo-design", 22));
    let text = adw::EntryRow::builder()
        .title("Text")
        .text(&current.text)
        .show_apply_button(true)
        .visible(current.style == "text")
        .build();
    text.add_prefix(&widgets::icon("kairo-text-extractor", 22));
    let folder = adw::ActionRow::builder()
        .title("Photos folder")
        .subtitle(photos_label(&current.photos_dir))
        .activatable(true)
        .visible(current.style == "photos")
        .build();
    folder.add_prefix(&widgets::icon("kairo-folder-open", 22));
    folder.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    folder.connect_activated(move |row| {
        let Some(shell) = weak.upgrade() else { return };
        let dialog = gtk::FileDialog::builder().title("Show Photos From").modal(true).build();
        let (weak, row) = (shell.weak(), row.clone());
        dialog.select_folder(Some(&shell.window), gtk::gio::Cancellable::NONE, move |result| {
            let (Ok(folder), Some(shell)) = (result, weak.upgrade()) else { return };
            if let Some(path) = folder.path() {
                let path = path.display().to_string();
                row.set_subtitle(&photos_label(&path));
                shell.config.borrow_mut().idle_screen.photos_dir = path;
                shell.save();
            }
        });
    });
    let (weak, text_row, folder_row) = (shell.weak(), text.clone(), folder.clone());
    style.connect_selected_notify(move |row| {
        if let (Some(shell), Some((id, _))) = (weak.upgrade(), STYLES.get(row.selected() as usize)) {
            text_row.set_visible(*id == "text");
            folder_row.set_visible(*id == "photos");
            shell.config.borrow_mut().idle_screen.style = (*id).to_owned();
            shell.save();
        }
    });
    let weak = shell.weak();
    text.connect_apply(move |row| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().idle_screen.text = row.text().trim().to_owned();
            shell.save();
        }
    });
    group.add(&style);
    group.add(&text);
    group.add(&folder);

    let preview = adw::ActionRow::builder()
        .title("Try it")
        .subtitle("Shows it now; move the mouse to end it")
        .activatable(true)
        .build();
    preview.add_prefix(&widgets::icon("kairo-idle-screen", 22));
    preview.add_suffix(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
    let weak = shell.weak();
    preview.connect_activated(move |_| {
        let weak = weak.clone();
        glib::spawn_future_local(async move {
            let shown = daemon::run_async(async {
                let conn = zbus::Connection::session().await?;
                gnome_extension::preview_idle_screen(&conn).await
            })
            .await;
            if !matches!(shown, Some(Ok(())))
                && let Some(shell) = weak.upgrade()
            {
                shell.toast(
                    "The Kairo GNOME extension isn't running this version yet; log out and back in",
                );
            }
        });
    });
    group.add(&preview);
    group
}

fn cat_options(shell: &Rc<Shell>) -> gtk::Box {
    let current = shell.config.borrow().cat.clone();
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).build();

    // Character: four cards, one chosen.
    let characters = adw::PreferencesGroup::builder()
        .title("Character")
        .description("Each cat has its own personality, moods and things to say")
        .build();
    let cards = gtk::FlowBox::builder()
        .homogeneous(true)
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(2)
        .max_children_per_line(4)
        .column_spacing(12)
        .row_spacing(12)
        .build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (id, name, title) in kairo_config::CatConfig::CHARACTERS {
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
        let portrait = gtk::Picture::for_resource(&format!("/dev/kairo/Kairo/cats/{id}.png"));
        portrait.set_can_shrink(false);
        content.append(&portrait);
        content.append(&widgets::label(name, &["card-title"]));
        content.append(&widgets::label(title, &["card-body"]));
        if id == "mochi" {
            let points = kairo_config::load_state("cat-love-mochi").and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            content.append(&widgets::label(&format!("♥ {}", kairo_config::CatConfig::love_level(points)), &["card-body", "cat-love"]));
        }
        let card = gtk::ToggleButton::builder()
            .child(&content)
            .active(current.character_id() == id)
            .css_classes(["kairo-card", "cat-card"])
            .tooltip_text(format!("{name}, {title}"))
            .build();
        card.update_property(&[gtk::accessible::Property::Label(&format!("{name}, {title}"))]);
        match &first {
            Some(f) => card.set_group(Some(f)),
            None => first = Some(card.clone()),
        }
        let weak = shell.weak();
        card.connect_toggled(move |card| {
            if card.is_active()
                && let Some(shell) = weak.upgrade()
            {
                shell.config.borrow_mut().cat.character = id.to_owned();
                shell.save();
            }
        });
        cards.append(&card);
    }
    characters.add(&cards);
    page.append(&characters);

    let behaviour = adw::PreferencesGroup::builder().title("Behavior").build();
    let sizes = kairo_config::CatConfig::SIZES;
    let size = adw::ComboRow::builder()
        .title("Size")
        .model(&gtk::StringList::new(&sizes.map(|(_, name, _)| name)))
        .selected(sizes.iter().position(|(id, ..)| *id == current.size).unwrap_or(1) as u32)
        .build();
    size.add_prefix(&widgets::icon("kairo-cat", 22));
    let weak = shell.weak();
    size.connect_selected_notify(move |row| {
        if let (Some(shell), Some((id, ..))) = (weak.upgrade(), sizes.get(row.selected() as usize)) {
            shell.config.borrow_mut().cat.size = (*id).to_owned();
            shell.save();
        }
    });
    behaviour.add(&size);
    let rows: [(&str, &str, &str, bool, fn(&mut Config) -> &mut bool); 7] = [
        ("kairo-emoji", "Speech bubbles", "Lets the cat talk now and then", current.dialogue, |c| &mut c.cat.dialogue),
        ("kairo-cat", "Random behaviour", "Wanders, naps and plays on its own; off, it only reacts to you", current.random_behaviour, |c| &mut c.cat.random_behaviour),
        ("kairo-idle-screen", "Reduce motion", "Stays where it is and keeps its animations calm", current.reduced_motion, |c| &mut c.cat.reduced_motion),
        ("kairo-cat", "Walk on windows", "Jumps onto window tops and rides along when they move", current.roam_windows, |c| &mut c.cat.roam_windows),
        ("kairo-service", "React to the system", "Low battery, charging, a busy or hot computer, losing the internet", current.system_reactions, |c| &mut c.cat.system_reactions),
        ("kairo-emoji", "Daily greeting", "A line to start the day, the first time it sees you", current.greeting, |c| &mut c.cat.greeting),
        ("kairo-volume-booster", "Sounds", "Purrs when petted and meows hello", current.sounds, |c| &mut c.cat.sounds),
    ];
    for (icon, title, subtitle, active, field) in rows {
        behaviour.add(&switch_row(shell.weak(), icon, title, subtitle, active, field));
    }
    page.append(&behaviour);

    // Previews, so reactions can be seen without draining the battery.
    let tryout = adw::PreferencesGroup::builder().title("Try it").build();
    let say_hi = adw::ActionRow::builder()
        .title("Say hi")
        .subtitle("Double-click the cat to pet it; drag it anywhere")
        .activatable(true)
        .build();
    say_hi.add_prefix(&widgets::icon("kairo-cat", 22));
    say_hi.add_suffix(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
    let weak = shell.weak();
    say_hi.connect_activated(move |_| preview_cat(weak.clone(), ""));
    tryout.add(&say_hi);
    const REACTIONS: [(&str, &str); 9] = [
        ("pet", "Being petted"),
        ("battery-low", "Battery low"),
        ("battery-critical", "Battery critically low"),
        ("charging", "Charging"),
        ("cpu-high", "Computer busy"),
        ("temperature-high", "Running hot"),
        ("idle", "You've stepped away"),
        ("offline", "Internet lost"),
        ("online", "Internet back"),
    ];
    let reaction = adw::ComboRow::builder()
        .title("Reaction")
        .model(&gtk::StringList::new(&REACTIONS.map(|(_, name)| name)))
        .build();
    reaction.add_prefix(&widgets::icon("kairo-service", 22));
    let show = gtk::Button::builder()
        .icon_name("media-playback-start-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Show this reaction")
        .css_classes(["flat"])
        .build();
    let (weak, row) = (shell.weak(), reaction.clone());
    show.connect_clicked(move |_| {
        if let Some((what, _)) = REACTIONS.get(row.selected() as usize) {
            preview_cat(weak.clone(), what);
        }
    });
    reaction.add_suffix(&show);
    tryout.add(&reaction);
    page.append(&tryout);
    page
}

fn preview_cat(shell: Weak<Shell>, what: &'static str) {
    glib::spawn_future_local(async move {
        let shown = daemon::run_async(async {
            let conn = zbus::Connection::session().await?;
            gnome_extension::preview_cat(&conn, what).await
        })
        .await;
        if !matches!(shown, Some(Ok(())))
            && let Some(shell) = shell.upgrade()
        {
            shell.toast("The Kairo GNOME extension isn't running this version yet; log out and back in");
        }
    });
}

fn closing_effect_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Plays as an app's window closes. Not in the Activities overview, and not when \
             GNOME's animations are off.",
        )
        .build();
    let effects = ClosingEffectConfig::EFFECTS;
    let current = shell.config.borrow().closing_effect.clone();
    let effect = adw::ComboRow::builder()
        .title("Effect")
        .subtitle("What closing windows do")
        .model(&gtk::StringList::new(&effects.map(|(_, label)| label)))
        .selected(effects.iter().position(|(id, _)| *id == current.effect).unwrap_or(0) as u32)
        .build();
    effect.add_prefix(&widgets::icon("kairo-design", 22));
    let weak = shell.weak();
    effect.connect_selected_notify(move |row| {
        if let (Some(shell), Some((id, _))) = (weak.upgrade(), effects.get(row.selected() as usize)) {
            shell.config.borrow_mut().closing_effect.effect = (*id).to_owned();
            shell.save();
        }
    });
    group.add(&effect);

    group.add(&speed_row(
        shell,
        "How long the effect plays",
        [(500, "Quick"), (800, "Normal"), (1200, "Slow"), (1800, "Slower")],
        |c| &mut c.closing_effect.duration_ms,
    ));

    let preview = adw::ActionRow::builder()
        .title("Try it")
        .subtitle("Opens a sample window and closes it")
        .activatable(true)
        .build();
    preview.add_prefix(&widgets::icon("kairo-closing-effect", 22));
    preview.add_suffix(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
    let weak = shell.weak();
    preview.connect_activated(move |_| {
        let Some(shell) = weak.upgrade() else { return };
        if !shell.config.borrow().utility(UtilityId::ClosingEffect).enabled {
            shell.toast("Turn on the Closing Window Effect first");
            return;
        }
        closing_effect_sample(shell.window.application().as_ref());
    });
    group.add(&preview);
    group
}

/// Picks one of `speeds`, a duration in milliseconds and its name.
fn speed_row(
    shell: &Rc<Shell>,
    subtitle: &str,
    speeds: [(u32, &'static str); 4],
    field: fn(&mut Config) -> &mut u32,
) -> adw::ComboRow {
    let current = *field(&mut shell.config.borrow_mut());
    let row = adw::ComboRow::builder()
        .title("Speed")
        .subtitle(subtitle)
        .model(&gtk::StringList::new(&speeds.map(|(_, label)| label)))
        .selected(speeds.iter().position(|(ms, _)| *ms == current).unwrap_or(1) as u32)
        .build();
    row.add_prefix(&widgets::icon("kairo-timer", 22));
    let weak = shell.weak();
    row.connect_selected_notify(move |row| {
        if let (Some(shell), Some((ms, _))) = (weak.upgrade(), speeds.get(row.selected() as usize)) {
            *field(&mut shell.config.borrow_mut()) = *ms;
            shell.save();
        }
    });
    row
}

fn magic_lamp_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Plays when you minimize a window and when you bring it back, towards its icon in the dock. \
             Not when GNOME's animations are off.",
        )
        .build();
    group.add(&speed_row(
        shell,
        "How long the effect plays",
        [(300, "Quick"), (500, "Normal"), (800, "Slow"), (1500, "Slower")],
        |c| &mut c.magic_lamp.duration_ms,
    ));
    group
}

fn desktop_cube_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("General")
        .description(
            "Turns when you switch workspaces with a shortcut or a three-finger swipe. \
             Not when GNOME's animations are off.",
        )
        .build();
    group.add(&speed_row(
        shell,
        "How long a turn takes",
        [(450, "Quick"), (700, "Normal"), (1000, "Slow"), (1600, "Slower")],
        |c| &mut c.desktop_cube.duration_ms,
    ));
    let current = shell.config.borrow().desktop_cube.clone();
    group.add(&switch_row(
        shell.weak(),
        "kairo-desktop-cube",
        "Cube in the overview",
        "Workspaces fold around a cube in Activities",
        current.overview,
        |c| &mut c.desktop_cube.overview,
    ));
    group.add(&switch_row(
        shell.weak(),
        "kairo-utilities",
        "Drag the top bar",
        "Drag an empty part of the top bar sideways to turn the cube",
        current.drag,
        |c| &mut c.desktop_cube.drag,
    ));
    group
}

/// The layout of each monitor: a ready-made one, or the editor's.
fn zone_layout_options(shell: &Rc<Shell>) -> gtk::Box {
    // Each monitor's connector, what to call it and its shape.
    let monitors: Vec<(String, String, f64)> = crate::screen::monitors()
        .iter()
        .map(|m| {
            let connector = m.connector().map(String::from).unwrap_or_default();
            let model = m.model().map(String::from).unwrap_or_default();
            let size = m.geometry();
            let ratio = f64::from(size.width()) / f64::from(size.height().max(1));
            (connector.clone(), format!("{model} ({connector})").trim().to_owned(), ratio)
        })
        .collect();
    let monitors = Rc::new(monitors);
    let chosen = Rc::new(Cell::new(0usize));
    // Setting the rows from the config: not a change to save.
    let loading = Rc::new(Cell::new(false));

    let group = adw::PreferencesGroup::builder()
        .title("Layout")
        .description(
            "Hold Shift while you drag a window and drop it on a zone. Drop it on the line \
             between two to fill both.",
        )
        .build();
    let names: Vec<&str> = monitors.iter().map(|m| m.1.as_str()).collect();
    let monitor = adw::ComboRow::builder()
        .title("Monitor")
        .subtitle("Each one remembers its own layout")
        .model(&gtk::StringList::new(&names))
        .visible(monitors.len() > 1)
        .build();
    monitor.add_prefix(&widgets::icon("kairo-idle-screen", 22));
    group.add(&monitor);
    let kind = adw::ComboRow::builder()
        .title("Layout")
        .model(&gtk::StringList::new(&ZoneLayout::KINDS.map(|(_, name)| name)))
        .build();
    kind.add_prefix(&widgets::icon("kairo-window-zones", 22));
    group.add(&kind);
    let counts = ZoneLayout::COUNTS;
    let count = adw::SpinRow::with_range(f64::from(*counts.start()), f64::from(*counts.end()), 1.0);
    count.set_title("Zones");
    count.add_prefix(&widgets::icon("kairo-utilities", 22));
    group.add(&count);

    let connector = {
        let (monitors, chosen) = (monitors.clone(), chosen.clone());
        move || monitors.get(chosen.get()).map(|m| m.0.clone()).unwrap_or_default()
    };
    // Changes the chosen monitor's layout and saves it.
    let update = {
        let (weak, connector) = (shell.weak(), connector.clone());
        Rc::new(move |change: &dyn Fn(&mut ZoneLayout)| {
            let Some(shell) = weak.upgrade() else { return };
            change(shell.config.borrow_mut().window_zones.monitors.entry(connector()).or_default());
            shell.save();
        })
    };

    let editor = {
        // Weak: the rows hold the editor through their own signals.
        let (update, kind, count, loading) = (update.clone(), kind.downgrade(), count.downgrade(), loading.clone());
        Editor::new(1.6, Vec::new(), move |zones| {
            update(&|layout| {
                layout.kind = "custom".to_owned();
                layout.custom = zones.to_vec();
            });
            // Any edit makes the layout a custom one.
            let (Some(kind), Some(count)) = (kind.upgrade(), count.upgrade()) else { return };
            loading.set(true);
            kind.set_selected(ZoneLayout::KINDS.len() as u32 - 1);
            count.set_visible(false);
            loading.set(false);
        })
    };
    let show = {
        let (weak, editor, monitors) = (shell.weak(), editor.clone(), monitors.clone());
        let (kind, count, loading, chosen) = (kind.downgrade(), count.downgrade(), loading.clone(), chosen.clone());
        Rc::new(move || {
            let (Some(shell), Some(kind), Some(count)) = (weak.upgrade(), kind.upgrade(), count.upgrade()) else { return };
            let layout = shell.config.borrow().window_zones.layout(&connector());
            loading.set(true);
            kind.set_selected(ZoneLayout::KINDS.iter().position(|(id, _)| *id == layout.kind).unwrap_or(0) as u32);
            count.set_value(f64::from(layout.count));
            count.set_visible(layout.kind != "custom");
            loading.set(false);
            if let Some((_, _, ratio)) = monitors.get(chosen.get()) {
                editor.set_ratio(*ratio);
            }
            editor.show(layout.zones());
        })
    };
    show();

    let (s, c) = (show.clone(), chosen.clone());
    monitor.connect_selected_notify(move |row| {
        c.set(row.selected() as usize);
        s();
    });
    let (s, u, l) = (show.clone(), update.clone(), loading.clone());
    kind.connect_selected_notify(move |row| {
        let Some((id, _)) = ZoneLayout::KINDS.get(row.selected() as usize).filter(|_| !l.get()) else { return };
        u(&|layout| {
            // A first custom layout starts from the one on screen.
            if *id == "custom" && layout.custom.is_empty() {
                layout.custom = layout.zones();
            }
            layout.kind = (*id).to_owned();
        });
        s();
    });
    let l = loading.clone();
    count.connect_value_notify(move |row| {
        if !l.get() {
            update(&|layout| layout.count = row.value() as u32);
            show();
        }
    });

    let hint = widgets::wrapping_label(
        "Click a zone to split it, or Shift+click to split it the other way. Drag a line to \
         resize, and drag from one zone to another to merge them.",
        &["page-subtitle"],
    );
    hint.set_hexpand(true);
    let undo = gtk::Button::builder().label("Undo").valign(gtk::Align::Center).build();
    let e = editor.clone();
    undo.connect_clicked(move |_| e.undo());
    let foot = gtk::Box::builder().spacing(16).build();
    foot.append(&hint);
    foot.append(&undo);

    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(16).build();
    body.append(&group);
    body.append(&editor.area);
    body.append(&foot);
    body
}

fn zone_snapping_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Snapping").build();
    let current = shell.config.borrow().window_zones.clone();
    group.add(&switch_row(
        shell.weak(),
        "kairo-keyboard",
        "Move windows with the keyboard",
        "⊞ Win + Ctrl + an arrow moves the window in use to the next zone that way",
        current.keyboard,
        |c| &mut c.window_zones.keyboard,
    ));
    let gaps = WindowZonesConfig::GAPS;
    let gap = adw::SpinRow::with_range(f64::from(*gaps.start()), f64::from(*gaps.end()), 2.0);
    gap.set_title("Space around zones");
    gap.set_subtitle("In pixels");
    gap.set_value(f64::from(current.gap));
    gap.add_prefix(&widgets::icon("kairo-general", 22));
    let weak = shell.weak();
    gap.connect_value_notify(move |row| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().window_zones.gap = row.value() as u32;
            shell.save();
        }
    });
    group.add(&gap);
    group
}

fn always_on_top_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Border")
        .description(
            "Press the shortcut to pin the window you're using, and again to unpin it. \
             GNOME can't keep a maximized window on top; it goes on top once you restore it.",
        )
        .build();
    let current = shell.config.borrow().always_on_top.clone();
    group.add(&switch_row(
        shell.weak(),
        "kairo-always-on-top",
        "Show a border",
        "Around pinned windows, so you can tell which they are",
        current.border,
        |c| &mut c.always_on_top.border,
    ));

    let button = gtk::ColorDialogButton::builder()
        .dialog(&gtk::ColorDialog::builder().title("Border Color").with_alpha(false).build())
        .rgba(&gtk::gdk::RGBA::parse(current.safe_color()).expect("safe_color is #RRGGBB"))
        .valign(gtk::Align::Center)
        .build();
    let weak = shell.weak();
    button.connect_rgba_notify(move |button| {
        if let Some(shell) = weak.upgrade() {
            let c = button.rgba();
            let [r, g, b] = [c.red(), c.green(), c.blue()].map(|v| (v * 255.0).round() as u8);
            shell.config.borrow_mut().always_on_top.color = format!("#{r:02X}{g:02X}{b:02X}");
            shell.save();
        }
    });
    let color = adw::ActionRow::builder().title("Color").activatable_widget(&button).build();
    color.add_prefix(&widgets::icon("kairo-design", 22));
    color.add_suffix(&button);
    group.add(&color);

    let range = AlwaysOnTopConfig::THICKNESS;
    let thickness = adw::SpinRow::with_range(f64::from(*range.start()), f64::from(*range.end()), 1.0);
    thickness.set_title("Thickness");
    thickness.set_subtitle("In pixels");
    thickness.set_value(f64::from(current.thickness));
    thickness.add_prefix(&widgets::icon("kairo-general", 22));
    let weak = shell.weak();
    thickness.connect_value_notify(move |row| {
        if let Some(shell) = weak.upgrade() {
            shell.config.borrow_mut().always_on_top.thickness = row.value() as u32;
            shell.save();
        }
    });
    group.add(&thickness);
    group
}

/// A window that closes itself once it has been on screen for a moment, so
/// the effect plays on something real. Not transient for the hub: GNOME would
/// treat it as a dialog, which keeps its own animation.
fn closing_effect_sample(app: Option<&gtk::Application>) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .valign(gtk::Align::Center)
        .build();
    content.append(&widgets::icon("kairo-closing-effect", 64));
    content.append(&gtk::Label::builder().label("Closing Window Effect").css_classes(["title-2"]).build());
    content.append(&gtk::Label::builder().label("This window closes by itself").css_classes(["dim-label"]).build());
    let window = adw::ApplicationWindow::builder()
        .title("Closing Window Effect")
        .default_width(460)
        .default_height(300)
        .content(&content)
        .build();
    window.set_application(app);
    window.present();
    let window = window.downgrade();
    // Long enough to map and paint: the shell has nothing to animate before.
    glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
        if let Some(window) = window.upgrade() {
            window.close();
        }
    });
}

fn screen_time_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("General").build();
    let open = adw::ActionRow::builder()
        .title("Open Screen Time")
        .subtitle("Today and the last 7 days, by app")
        .activatable(true)
        .build();
    open.add_prefix(&widgets::icon("kairo-screen-time", 22));
    open.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let weak = shell.weak();
    open.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.trigger(UtilityId::ScreenTime);
        }
    });
    group.add(&open);

    const KEEP: [(u32, &str); 4] = [(7, "1 week"), (30, "1 month"), (90, "3 months"), (365, "1 year")];
    let current = shell.config.borrow().screen_time.keep_days;
    let keep = adw::ComboRow::builder()
        .title("Keep history for")
        .subtitle("Older days are deleted")
        .model(&gtk::StringList::new(&KEEP.map(|(_, label)| label)))
        .selected(KEEP.iter().position(|(days, _)| *days == current).unwrap_or(2) as u32)
        .build();
    keep.add_prefix(&widgets::icon("kairo-timer", 22));
    let weak = shell.weak();
    keep.connect_selected_notify(move |row| {
        if let (Some(shell), Some((days, _))) = (weak.upgrade(), KEEP.get(row.selected() as usize)) {
            shell.config.borrow_mut().screen_time.keep_days = *days;
            shell.save();
        }
    });
    group.add(&keep);

    // Apps marked "Stop tracking" in the Screen Time window.
    let ignored = shell.config.borrow().screen_time.ignore_apps.clone();
    for app in ignored {
        let (name, _) = crate::screen_time::describe(&app);
        let row = adw::ActionRow::builder()
            .title(&name)
            .subtitle("Not tracked")
            .use_markup(false)
            .build();
        row.add_prefix(&widgets::icon("kairo-eye", 22));
        let track = gtk::Button::builder()
            .label("Track Again")
            .valign(gtk::Align::Center)
            .build();
        let (weak, row_) = (shell.weak(), row.clone());
        track.connect_clicked(move |_| {
            if let Some(shell) = weak.upgrade() {
                shell.config.borrow_mut().screen_time.ignore_apps.retain(|a| *a != app);
                shell.save();
                row_.set_visible(false);
            }
        });
        row.add_suffix(&track);
        group.add(&row);
    }

    let clear = adw::ActionRow::builder()
        .title("Clear history")
        .subtitle("Deletes everything Screen Time has recorded")
        .build();
    clear.add_prefix(&gtk::Image::from_icon_name("user-trash-symbolic"));
    let button = gtk::Button::builder()
        .label("Clear…")
        .valign(gtk::Align::Center)
        .css_classes(["destructive-action"])
        .build();
    let weak = shell.weak();
    button.connect_clicked(move |_| {
        let Some(shell) = weak.upgrade() else { return };
        let dialog = adw::AlertDialog::builder()
            .heading("Clear Screen Time history?")
            .body("Every day recorded so far is deleted. This can't be undone.")
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("clear", "Clear History");
        dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
        let weak = shell.weak();
        dialog.choose(&shell.window, gtk::gio::Cancellable::NONE, move |response| {
            let Some(shell) = weak.upgrade() else { return };
            if response == "clear" {
                match kairo_usage::Store::open_default().and_then(|s| s.clear()) {
                    Ok(()) => shell.toast("Screen Time history cleared"),
                    Err(e) => shell.toast(&format!("Couldn't clear: {e}")),
                }
            }
        });
    });
    clear.add_suffix(&button);
    group.add(&clear);
    group
}

/// The photos folder as shown: chosen photos also come from its folders.
fn photos_label(dir: &str) -> String {
    let dir = if dir.is_empty() { "Pictures" } else { dir };
    format!("{dir}, and the folders in it")
}

fn save_dir_label(dir: &str) -> String {
    if dir.is_empty() {
        "Pictures/Kairo".to_owned()
    } else {
        dir.to_owned()
    }
}

fn paste_feedback_options(shell: &Rc<Shell>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Behavior")
        .description(
            "Pastes you make yourself are recognised in apps that report text changes to \
             accessibility tools (GTK, Qt, LibreOffice, Firefox). Chrome and Electron apps \
             only do so with a screen reader running; pastes from Kairo's pickers animate \
             everywhere.",
        )
        .build();
    let current = shell.config.borrow().paste_feedback.clone();
    type Field = fn(&mut PasteFeedbackConfig) -> &mut bool;
    let switches: [(&str, &str, &str, bool, Field); 2] = [
        (
            "kairo-copy",
            "Animate copies",
            "A brief lift at what you copied",
            current.copy,
            |c| &mut c.copy,
        ),
        (
            "kairo-paste-feedback",
            "Animate pastes",
            "A soft ripple where the text went in",
            current.paste,
            |c| &mut c.paste,
        ),
    ];
    for (icon, title, subtitle, active, field) in switches {
        let switch = gtk::Switch::builder()
            .active(active)
            .valign(gtk::Align::Center)
            .build();
        let weak = shell.weak();
        switch.connect_active_notify(move |switch| {
            if let Some(shell) = weak.upgrade() {
                *field(&mut shell.config.borrow_mut().paste_feedback) = switch.is_active();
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
        group.add(&row);
    }

    let labels: Vec<&str> = Intensity::ALL.iter().map(|i| i.label()).collect();
    let intensity = adw::ComboRow::builder()
        .title("Intensity")
        .subtitle("Subtle suits all-day use")
        .model(&gtk::StringList::new(&labels))
        .selected(
            Intensity::ALL
                .iter()
                .position(|i| *i == current.intensity)
                .unwrap_or(0) as u32,
        )
        .build();
    intensity.add_prefix(&widgets::icon("kairo-eye", 22));
    let weak = shell.weak();
    intensity.connect_selected_notify(move |row| {
        if let (Some(shell), Some(level)) =
            (weak.upgrade(), Intensity::ALL.get(row.selected() as usize))
        {
            shell.config.borrow_mut().paste_feedback.intensity = *level;
            shell.save();
        }
    });
    group.add(&intensity);

    let preview = adw::ActionRow::builder()
        .title("Try it")
        .subtitle("Plays both animations under the pointer")
        .activatable(true)
        .build();
    preview.add_prefix(&widgets::icon("kairo-paste-feedback", 22));
    preview.add_suffix(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
    let weak = shell.weak();
    preview.connect_activated(move |_| {
        let weak = weak.clone();
        glib::spawn_future_local(async move {
            let played = daemon::run_async(async {
                let conn = zbus::Connection::session().await?;
                gnome_extension::preview_feedback(&conn).await
            })
            .await;
            if !matches!(played, Some(Ok(())))
                && let Some(shell) = weak.upgrade()
            {
                shell.toast(
                    "The Kairo GNOME extension isn't running this version yet; log out and back in",
                );
            }
        });
    });
    group.add(&preview);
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

/// The shortcut, editable; on desktops where Kairo can't register it, how
/// to bind the command by hand.
fn shortcut(shell: &Rc<Shell>, id: UtilityId) -> gtk::Box {
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .build();
    let shortcut_group = adw::PreferencesGroup::builder().title("Shortcut").build();
    let row = adw::ActionRow::builder()
        .title(if id == UtilityId::AlwaysOnTop {
            "Pin or unpin the window in use".to_owned()
        } else {
            format!("Open {}", id.display_name())
        })
        .subtitle("Click to change")
        .use_markup(false)
        .activatable(true)
        .build();
    row.add_prefix(&widgets::icon("kairo-keyboard", 22));
    let chip = shell.shortcut_label(id);
    chip.set_valign(gtk::Align::Center);
    row.add_suffix(&chip);
    row.add_suffix(&gtk::Image::from_icon_name("document-edit-symbolic"));
    let weak = shell.weak();
    row.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.edit_shortcut(id);
        }
    });
    shortcut_group.add(&row);
    body.append(&shortcut_group);

    if crate::shortcuts::managed() {
        shortcut_group.set_description(Some(
            "Registered in GNOME's keyboard settings while this utility is turned on.",
        ));
        return body;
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
    body
}
