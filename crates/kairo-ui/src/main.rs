//! kairo-ui — the GTK4 process.
//!
//! Runs as a single GApplication instance: a second `kairo-ui --utility …`
//! forwards its arguments to the running one, which is what makes a warm
//! trigger fast. After the last window closes the process lingers for
//! `general.ui_keep_warm_secs`, then exits (docs/PLAN.md §2).

mod app_manager;
mod catalog;
mod clipboard_history;
mod color_picker;
mod daemon;
mod draw;
mod emoji_picker;
mod filekit;
mod launcher;
mod notch;
mod pages;
mod paste;
mod power_rename;
mod screen;
mod screen_time;
mod shell;
mod shortcut_editor;
mod shortcuts;
mod text_extractor;
mod voice_typing;
mod volume_booster;
mod widgets;
mod zone_editor;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::Config;
use kairo_core::{APP_ID, UtilityId};

enum Request {
    Hub,
    Utility(UtilityId),
    /// Power Rename with these files, from the file manager.
    Rename(Vec<std::path::PathBuf>),
    /// Just load, so the first shortcut after login opens instantly (kairod).
    Background,
}

thread_local! {
    static ALWAYS_READY: std::cell::RefCell<Option<gio::ApplicationHoldGuard>> = const { std::cell::RefCell::new(None) };
}

/// Keeps the process loaded with no windows open (`general.ui_always_ready`),
/// or lets it exit after `ui_keep_warm_secs` again.
pub fn set_always_ready(app: &adw::Application, on: bool) {
    ALWAYS_READY.with_borrow_mut(|hold| *hold = on.then(|| app.hold()));
}

fn parse_args(args: &[String]) -> Result<Request, String> {
    match args {
        [] => Ok(Request::Hub),
        [flag] if flag == "--background" => Ok(Request::Background),
        [flag, files @ ..] if flag == "--rename" => Ok(Request::Rename(files.iter().map(Into::into).collect())),
        [flag, id] if flag == "--utility" => {
            id.parse().map(Request::Utility).map_err(|e| format!("{e}"))
        }
        _ => Err("usage: kairo-ui [--utility <id> | --rename <file>… | --background]".to_owned()),
    }
}

/// Whether a utility does real work yet. Every V1 utility does; V2 ones will
/// be added to `UtilityId` before they are built.
pub fn implemented(id: UtilityId) -> bool {
    matches!(
        id,
        UtilityId::ColorPicker
            | UtilityId::EmojiPicker
            | UtilityId::Clipboard
            | UtilityId::TextExtractor
            | UtilityId::PasteFeedback
            | UtilityId::Draw
            | UtilityId::AppManager
            | UtilityId::ScreenTime
            | UtilityId::IdleScreen
            | UtilityId::QuickLauncher
            | UtilityId::PowerRename
            | UtilityId::Notch
            | UtilityId::VoiceTyping
            | UtilityId::VolumeBooster
            | UtilityId::ClosingEffect
            | UtilityId::Cat
            | UtilityId::AlwaysOnTop
            | UtilityId::WindowZones
            | UtilityId::MagicLamp
            | UtilityId::DesktopCube
    )
}

/// Runs a utility in this process. Callers have already checked that it is
/// enabled (the command line handler, the hub for its own buttons).
pub fn launch(app: &adw::Application, id: UtilityId) {
    match id {
        UtilityId::ColorPicker => color_picker::start(app),
        UtilityId::EmojiPicker => emoji_picker::present(app),
        UtilityId::Clipboard => clipboard_history::present(app),
        UtilityId::TextExtractor => text_extractor::start(app),
        // Works in the background; "running" it opens its settings.
        UtilityId::PasteFeedback
        | UtilityId::IdleScreen
        | UtilityId::ClosingEffect
        | UtilityId::Cat
        | UtilityId::MagicLamp
        | UtilityId::DesktopCube => shell::present_utility(app, id),
        // Its page is the layout editor.
        UtilityId::WindowZones => shell::present_utility(app, id),
        UtilityId::Draw => draw::start(app),
        UtilityId::AppManager => app_manager::present(app),
        UtilityId::ScreenTime => screen_time::present(app),
        UtilityId::QuickLauncher => launcher::present(app),
        UtilityId::PowerRename => power_rename::present(app, Vec::new()),
        UtilityId::Notch => notch::present(app),
        UtilityId::VoiceTyping => voice_typing::present(app),
        UtilityId::VolumeBooster => volume_booster::present(app),
        UtilityId::AlwaysOnTop => toggle_always_on_top(app),
    }
}

/// Kairo's GNOME extension does the pinning; no window opens here, so the
/// one in use keeps the focus.
fn toggle_always_on_top(app: &adw::Application) {
    let app = app.clone();
    let hold = app.hold();
    glib::spawn_future_local(async move {
        let _hold = hold;
        let toggled = daemon::run_async(async {
            let conn = zbus::Connection::session().await?;
            kairo_platform::gnome_extension::toggle_always_on_top(&conn).await
        })
        .await;
        if !matches!(toggled, Some(Ok(()))) {
            let note = gio::Notification::new("Always On Top couldn't reach Kairo's GNOME extension");
            note.set_body(Some("It may not be running this version yet. Log out and back in, then try again."));
            app.send_notification(Some("always-on-top"), &note);
        }
    });
}

fn main() -> glib::ExitCode {
    // Must happen before startup: GtkApplication loads style.css and the icon
    // theme from the resource path derived from APP_ID.
    gio::resources_register_include!("kairo.gresource").expect("bundled resources are valid");

    let keep_warm_secs = Config::load().unwrap_or_default().general.ui_keep_warm_secs;

    #[allow(unused_mut)]
    let mut flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    // Development aid: run beside an installed Kairo instead of handing the
    // request to it (used for previews and side-by-side testing).
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_NON_UNIQUE").is_some() {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();
    app.set_inactivity_timeout(u32::try_from(keep_warm_secs * 1000).unwrap_or(u32::MAX));
    // The Eclipse palette is dark-only.
    app.connect_startup(|app| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        // A config that doesn't parse mustn't reset the desktop's shortcuts.
        match Config::load() {
            Ok(config) => {
                set_always_ready(app, config.general.ui_always_ready);
                if let Err(e) = shortcuts::sync(&config) {
                    eprintln!("{e}");
                }
                power_rename::sync_file_manager(config.utility(UtilityId::PowerRename).enabled);
            }
            Err(e) => eprintln!("kairo: not syncing shortcuts: {e}"),
        }
    });

    app.connect_command_line(|app, cmdline| {
        let args: Vec<String> = cmdline
            .arguments()
            .into_iter()
            .skip(1)
            .filter_map(|arg| arg.into_string().ok())
            .collect();
        match parse_args(&args) {
            Ok(Request::Hub) => shell::present(app),
            Ok(Request::Background) => {}
            Ok(Request::Utility(id)) => {
                // Shortcuts and the daemon both land here; a utility switched
                // off in the hub stays off.
                if Config::load().unwrap_or_default().utility(id).enabled {
                    launch(app, id);
                }
            }
            Ok(Request::Rename(files)) => {
                if Config::load().unwrap_or_default().utility(UtilityId::PowerRename).enabled {
                    // Relative paths are relative to the caller's folder.
                    let cwd = cmdline.cwd().unwrap_or_default();
                    power_rename::present(app, files.into_iter().map(|f| cwd.join(f)).collect());
                }
            }
            Err(message) => {
                eprintln!("{message}");
                return 1;
            }
        }
        0
    });

    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_requests() {
        assert!(matches!(parse_args(&args(&[])), Ok(Request::Hub)));
        assert!(matches!(
            parse_args(&args(&["--utility", "clipboard"])),
            Ok(Request::Utility(UtilityId::Clipboard))
        ));
        assert!(parse_args(&args(&["--utility", "nope"])).is_err());
        assert!(parse_args(&args(&["--bogus"])).is_err());
        assert!(matches!(parse_args(&args(&["--background"])), Ok(Request::Background)));
        assert!(matches!(
            parse_args(&args(&["--rename", "a b.txt", "c"])),
            Ok(Request::Rename(files)) if files.len() == 2
        ));
    }
}
