//! Recording a new shortcut for a utility: press the keys, see whether
//! anything else uses them, then set, reset to the default or remove.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib::translate::IntoGlib;
use gtk::{gdk, glib};
use kairo_config::UtilityConfig;
use kairo_core::UtilityId;

use crate::shell::Shell;
use crate::{catalog, shortcuts};

/// What pressing Set would do.
#[derive(Clone, PartialEq)]
enum Pending {
    Nothing,
    Set(String),
    Remove,
}

struct Editor {
    shell: Rc<Shell>,
    id: UtilityId,
    dialog: adw::Dialog,
    preview: gtk::Label,
    status: gtk::Label,
    set: gtk::Button,
    pending: RefCell<Pending>,
}

pub fn present(shell: &Rc<Shell>, id: UtilityId) {
    let current = shell.config.borrow().utility(id).shortcut;
    let default = UtilityConfig::default_shortcut(id);

    let prompt = gtk::Label::builder()
        .label("Press the new shortcut")
        .css_classes(["title-3"])
        .build();
    let preview = gtk::Label::builder()
        .label(
            current
                .as_deref()
                .map_or("No shortcut".to_owned(), catalog::format_accel),
        )
        .css_classes(["shortcut-preview"])
        .build();
    let status = gtk::Label::builder()
        .label("Use Ctrl, Alt or ⊞ Win with a key. Backspace removes it, Esc cancels.")
        .wrap(true)
        .justify(gtk::Justification::Center)
        .max_width_chars(42)
        .css_classes(["shortcut-status"])
        .build();

    let reset = gtk::Button::builder()
        // No default: resetting means having no shortcut.
        .label(default.map_or("Remove Shortcut".to_owned(), |d| {
            format!("Reset to {}", catalog::format_accel(d))
        }))
        .sensitive(current.as_deref() != default)
        .css_classes(["flat"])
        .build();
    let set = gtk::Button::builder()
        .label("Set")
        .sensitive(false)
        .css_classes(["suggested-action", "pill"])
        .build();
    let buttons = gtk::Box::builder()
        .spacing(8)
        .halign(gtk::Align::Center)
        .margin_top(6)
        .build();
    buttons.append(&reset);
    buttons.append(&set);

    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    body.append(&prompt);
    body.append(&preview);
    body.append(&status);
    body.append(
        &gtk::Label::builder()
            .label(
                "If GNOME shows “Allow inhibiting shortcuts”, click Allow: it lets the \
                 shortcut you press reach Kairo instead of GNOME.",
            )
            .wrap(true)
            .justify(gtk::Justification::Center)
            .max_width_chars(42)
            .css_classes(["shortcut-allow"])
            .build(),
    );
    body.append(&buttons);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title(format!("{} Shortcut", id.display_name()))
        .content_width(420)
        .child(&view)
        .build();

    let editor = Rc::new(Editor {
        shell: shell.clone(),
        id,
        dialog: dialog.clone(),
        preview,
        status,
        set: set.clone(),
        pending: RefCell::new(Pending::Nothing),
    });

    // On the window, not the dialog: keyboard focus can stay on the page
    // behind it, and then the dialog never sees a key.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let e = editor.clone();
    keys.connect_key_pressed(move |keys, key, code, state| e.key(key, code, keys.group(), state));
    shell.window.add_controller(keys.clone());

    let e = editor.clone();
    set.connect_clicked(move |_| e.apply());
    let e = editor.clone();
    reset.connect_clicked(move |_| match default {
        Some(default) => e.propose(default),
        None => e.propose_removal(),
    });

    // While recording, Kairo's own shortcuts would fire instead of reaching
    // the dialog; take them off until it closes.
    if let Err(message) = shortcuts::pause(&shell.config.borrow()) {
        eprintln!("kairo: {message}");
    }
    let weak = shell.weak();
    dialog.connect_closed(move |_| {
        let Some(shell) = weak.upgrade() else { return };
        shell.window.remove_controller(&keys);
        if let Some(toplevel) = toplevel(&shell) {
            toplevel.restore_system_shortcuts();
        }
        if let Err(message) = shortcuts::sync(&shell.config.borrow()) {
            shell.toast(&message);
        }
    });
    dialog.present(Some(&shell.window));
    // GNOME handles many Super combinations itself before an app sees them;
    // while recording, ask it to pass every key through, as GNOME Settings'
    // shortcut editor does. (GNOME may ask the user to allow it once.)
    if let Some(toplevel) = toplevel(shell) {
        // GNOME may hand focus to the desktop when its permission prompt
        // closes; take it back, or the keys pressed next go there.
        let window = shell.window.clone();
        let granted = toplevel.connect_shortcuts_inhibited_notify(move |toplevel| {
            if toplevel.is_shortcuts_inhibited() {
                window.present();
            }
        });
        let toplevel_ = toplevel.clone();
        let granted = std::cell::Cell::new(Some(granted));
        dialog.connect_closed(move |_| {
            if let Some(id) = granted.take() {
                toplevel_.disconnect(id);
            }
        });
        toplevel.inhibit_system_shortcuts(None::<&gdk::Event>);
    }
}

impl Editor {
    fn key(&self, key: gdk::Key, code: u32, group: u32, state: gdk::ModifierType) -> glib::Propagation {
        let mods = state & gtk::accelerator_get_default_mod_mask();
        // The key itself, not what Shift makes of it: Super+Shift+1 is
        // `<Shift><Super>1`, which GNOME can bind, not `exclam`, which it
        // never fires.
        let key = gdk::Display::default()
            .and_then(|d| d.translate_key(code, gdk::ModifierType::empty(), group as i32))
            .map_or(key, |(base, ..)| base);
        if is_modifier(key) {
            return glib::Propagation::Stop;
        }
        if mods.is_empty() {
            match key {
                gdk::Key::Escape => {
                    self.dialog.close();
                    return glib::Propagation::Stop;
                }
                gdk::Key::BackSpace => {
                    self.propose_removal();
                    return glib::Propagation::Stop;
                }
                // Keep keyboard navigation between the buttons.
                gdk::Key::Tab | gdk::Key::ISO_Left_Tab | gdk::Key::Return | gdk::Key::space => {
                    return glib::Propagation::Proceed;
                }
                _ => {}
            }
        }
        let accel = gtk::accelerator_name(key.to_lower(), mods).to_string();
        self.propose(&accel);
        glib::Propagation::Stop
    }

    /// Shows `accel` and checks whether it can be used.
    fn propose(&self, accel: &str) {
        self.preview.set_label(&catalog::format_accel(accel));
        self.preview.remove_css_class("unset");
        let Some((key, mods)) = gtk::accelerator_parse(accel) else {
            self.say("That key can't be used as a shortcut.", true);
            self.offer(Pending::Nothing);
            return;
        };
        let with_modifier = mods.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK,
        );
        if !with_modifier && !is_function_key(key) {
            self.say(
                "Add Ctrl, Alt or ⊞ Win; on its own (or with only Shift) the key would \
                 stop typing.",
                true,
            );
            self.offer(Pending::Nothing);
            return;
        }
        let config = self.shell.config.borrow();
        if let Some(owner) = shortcuts::conflict(accel, self.id, &config) {
            self.say(&format!("Already used by {owner}. Try another."), true);
            self.offer(Pending::Nothing);
            return;
        }
        let current = config.utility(self.id).shortcut;
        drop(config);
        if current.is_some_and(|c| shortcuts::same_accel(&c, accel)) {
            self.say("That's the current shortcut.", false);
            self.offer(Pending::Nothing);
            return;
        }
        self.say("Available. Press Set to use it.", false);
        self.offer(Pending::Set(accel.to_owned()));
    }

    fn propose_removal(&self) {
        self.preview.set_label("No shortcut");
        self.preview.add_css_class("unset");
        self.say("Press Set to remove the shortcut.", false);
        self.offer(Pending::Remove);
    }

    fn say(&self, text: &str, error: bool) {
        self.status.set_label(text);
        if error {
            self.status.add_css_class("error");
        } else {
            self.status.remove_css_class("error");
        }
    }

    fn offer(&self, pending: Pending) {
        self.set.set_sensitive(pending != Pending::Nothing);
        *self.pending.borrow_mut() = pending;
    }

    fn apply(&self) {
        let accel = match self.pending.replace(Pending::Nothing) {
            Pending::Nothing => return,
            Pending::Set(accel) => Some(accel),
            Pending::Remove => None,
        };
        let message = match &accel {
            Some(accel) => format!(
                "{} is now {}",
                self.id.display_name(),
                catalog::format_accel(accel)
            ),
            None => format!("{} has no shortcut now", self.id.display_name()),
        };
        self.shell.set_shortcut(self.id, accel);
        self.shell.toast(&message);
        self.dialog.close();
    }
}

fn toplevel(shell: &Shell) -> Option<gdk::Toplevel> {
    shell.window.surface().and_downcast::<gdk::Toplevel>()
}

fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key;
    matches!(
        key,
        Key::Shift_L
            | Key::Shift_R
            | Key::Control_L
            | Key::Control_R
            | Key::Alt_L
            | Key::Alt_R
            | Key::Super_L
            | Key::Super_R
            | Key::Meta_L
            | Key::Meta_R
            | Key::Hyper_L
            | Key::Hyper_R
            | Key::ISO_Level3_Shift
            | Key::Caps_Lock
            | Key::Num_Lock
    )
}

/// Keys that don't type anything, so they work without a modifier.
fn is_function_key(key: gdk::Key) -> bool {
    (gdk::Key::F1.into_glib()..=gdk::Key::F24.into_glib()).contains(&key.into_glib())
        || matches!(
            key,
            gdk::Key::Print | gdk::Key::Pause | gdk::Key::Scroll_Lock | gdk::Key::Insert
        )
}
