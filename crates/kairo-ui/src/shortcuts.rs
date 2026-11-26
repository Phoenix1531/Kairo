//! Global shortcuts on GNOME.
//!
//! GNOME 46 predates the GlobalShortcuts portal, so Kairo writes its own
//! entries into GNOME's custom keybindings (the list behind Settings →
//! Keyboard → Custom Shortcuts). Each entry runs `kairo-ui --utility <id>`,
//! which forwards to the running instance when there is one. Entries are
//! named `kairo-<id>` so they can be told apart from the user's own.

use gtk::{gio, glib, prelude::*};
use kairo_config::Config;
use kairo_core::UtilityId;
use kairo_platform::{Compositor, Session};

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
const SHELL_KEYS: &str = "org.gnome.shell.keybindings";
const WM_KEYS: &str = "org.gnome.desktop.wm.keybindings";
/// GNOME Shell's own bindings win over custom ones, so a Kairo shortcut that
/// GNOME also uses would never fire. Only these are taken over, and only
/// for the keys a Kairo shortcut uses; each keeps its others (Super+M still
/// opens the notification list, the Keyboard key still switches layout).
const TAKEN_OVER: [(&str, &str); 2] = [(SHELL_KEYS, "toggle-message-tray"), (WM_KEYS, "switch-input-source")];
/// GNOME's built-in shortcut lists, checked for conflicts.
const GNOME_SCHEMAS: [&str; 5] = [
    WM_KEYS,
    SHELL_KEYS,
    "org.gnome.mutter.keybindings",
    "org.gnome.mutter.wayland.keybindings",
    MEDIA_KEYS,
];

/// Whether this desktop gets its shortcuts from [`sync`].
pub fn managed() -> bool {
    Session::detect().compositor == Compositor::Gnome && schemas_installed()
}

/// Makes GNOME's custom keybindings match the config: one entry per enabled,
/// implemented utility that has a shortcut, and none for the rest.
pub fn sync(config: &Config) -> Result<(), String> {
    write(config, false)
}

/// Unregisters every Kairo shortcut until the next [`sync`], so recording a
/// new one doesn't trigger the utility that has it now.
pub fn pause(config: &Config) -> Result<(), String> {
    write(config, true)
}

fn write(config: &Config, paused: bool) -> Result<(), String> {
    if !managed() {
        return Ok(());
    }
    // Side-by-side dev instances may run with a private XDG_CONFIG_HOME,
    // where dconf reads an empty database; writing that view back would
    // drop the user's other shortcuts.
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_NON_UNIQUE").is_some() {
        return Ok(());
    }
    let command = launcher()?;
    let media_keys = gio::Settings::new(MEDIA_KEYS);
    let before: Vec<String> = media_keys
        .strv("custom-keybindings")
        .iter()
        .map(|path| path.to_string())
        .collect();
    let mut paths = before.clone();

    for id in UtilityId::ALL {
        let path = format!("{BASE_PATH}kairo-{id}/");
        let entry = gio::Settings::with_path(CUSTOM, &path);
        let utility = config.utility(id);
        let accel = utility
            .shortcut
            .filter(|_| utility.enabled && crate::implemented(id) && id.is_launchable() && !paused);
        match accel {
            Some(accel) => {
                let set = |key: &str, value: &str| {
                    entry
                        .set_string(key, value)
                        .map_err(|e| format!("could not set the {id} shortcut: {e}"))
                };
                set("name", &format!("Kairo {}", id.display_name()))?;
                set("command", &format!("{command} --utility {id}"))?;
                set("binding", &accel)?;
                release_from_shell(&accel)?;
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
            None => {
                if let Some(at) = paths.iter().position(|p| *p == path) {
                    paths.remove(at);
                    for key in ["name", "command", "binding"] {
                        entry.reset(key);
                    }
                }
            }
        }
    }

    if paths != before {
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        media_keys
            .set_strv("custom-keybindings", paths.as_slice())
            .map_err(|e| format!("could not update GNOME's shortcut list: {e}"))?;
    }
    gio::Settings::sync();
    Ok(())
}

/// Removes `accel` from the GNOME bindings in [`TAKEN_OVER`].
fn release_from_shell(accel: &str) -> Result<(), String> {
    for (schema, key) in TAKEN_OVER {
        let installed = gio::SettingsSchemaSource::default()
            .is_some_and(|source| source.lookup(schema, true).is_some());
        if !installed {
            continue;
        }
        let shell = gio::Settings::new(schema);
        let keys: Vec<String> = shell.strv(key).iter().map(|k| k.to_string()).collect();
        if !keys.iter().any(|k| same_accel(k, accel)) {
            continue;
        }
        let kept: Vec<&str> = keys
            .iter()
            .filter(|k| !same_accel(k, accel))
            .map(String::as_str)
            .collect();
        shell
            .set_strv(key, kept.as_slice())
            .map_err(|e| format!("could not free {accel} from GNOME's {key}: {e}"))?;
    }
    Ok(())
}

/// What else uses `accel`, if anything: another Kairo utility, a GNOME
/// shortcut, or one of the user's custom shortcuts. `id` is the utility
/// being changed, which may keep its own shortcut.
pub fn conflict(accel: &str, id: UtilityId, config: &Config) -> Option<String> {
    for other in UtilityId::ALL {
        if other != id
            && config
                .utility(other)
                .shortcut
                .is_some_and(|a| same_accel(&a, accel))
        {
            return Some(format!("Kairo's {}", other.display_name()));
        }
    }
    if !managed() {
        return None;
    }
    let source = gio::SettingsSchemaSource::default()?;
    for schema_id in GNOME_SCHEMAS {
        let Some(schema) = source.lookup(schema_id, true) else {
            continue;
        };
        let settings = gio::Settings::new(schema_id);
        for key in schema.list_keys() {
            // Kairo takes these over (see release_from_shell).
            if TAKEN_OVER.contains(&(schema_id, key.as_str())) {
                continue;
            }
            let schema_key = schema.key(&key);
            if schema_key.value_type().as_str() != "as"
                || !settings.strv(&key).iter().any(|a| same_accel(a, accel))
            {
                continue;
            }
            let what = schema_key
                .summary()
                .map_or_else(|| key.to_string(), |s| s.to_string());
            return Some(format!("GNOME's “{what}”"));
        }
    }
    let media_keys = gio::Settings::new(MEDIA_KEYS);
    for path in media_keys.strv("custom-keybindings") {
        if path.starts_with(&format!("{BASE_PATH}kairo-")) {
            continue;
        }
        let entry = gio::Settings::with_path(CUSTOM, &path);
        if same_accel(&entry.string("binding"), accel) {
            return Some(format!("your custom shortcut “{}”", entry.string("name")));
        }
    }
    None
}

/// Whether two accelerators mean the same keys (`<Super><Shift>v` and
/// `<Shift><Super>V` do).
pub fn same_accel(a: &str, b: &str) -> bool {
    match (gtk::accelerator_parse(a), gtk::accelerator_parse(b)) {
        (Some((ka, ma)), Some((kb, mb))) => ka.to_lower() == kb.to_lower() && ma == mb,
        _ => false,
    }
}

fn schemas_installed() -> bool {
    gio::SettingsSchemaSource::default().is_some_and(|source| {
        source.lookup(MEDIA_KEYS, true).is_some() && source.lookup(CUSTOM, true).is_some()
    })
}

/// This executable as a shell word, for the shortcut's command line.
fn launcher() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find kairo-ui: {e}"))?;
    // Linux reports a binary replaced by a rebuild as "<path> (deleted)";
    // the path itself is what the shortcut should run next time.
    let exe = exe.to_string_lossy();
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
    Ok(glib::shell_quote(exe).to_string_lossy().into_owned())
}
