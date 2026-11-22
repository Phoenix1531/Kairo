//! kairo-ui — the GTK4 process.
//!
//! Runs as a single GApplication instance: a second `kairo-ui --utility …`
//! forwards its arguments to the running one, which is what makes a warm
//! trigger fast. After the last window closes the process lingers for
//! `general.ui_keep_warm_secs`, then exits (docs/PLAN.md §2).

mod catalog;
mod daemon;
mod pages;
mod placeholder;
mod shell;
mod widgets;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::Config;
use kairo_core::{APP_ID, UtilityId};

enum Request {
    Hub,
    Utility(UtilityId),
}

fn parse_args(args: &[String]) -> Result<Request, String> {
    match args {
        [] => Ok(Request::Hub),
        [flag, id] if flag == "--utility" => {
            id.parse().map(Request::Utility).map_err(|e| format!("{e}"))
        }
        _ => Err("usage: kairo-ui [--utility <id>]".to_owned()),
    }
}

fn main() -> glib::ExitCode {
    // Must happen before startup: GtkApplication loads style.css and the icon
    // theme from the resource path derived from APP_ID.
    gio::resources_register_include!("kairo.gresource").expect("bundled resources are valid");

    let keep_warm_secs = Config::load().unwrap_or_default().general.ui_keep_warm_secs;

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.set_inactivity_timeout(u32::try_from(keep_warm_secs * 1000).unwrap_or(u32::MAX));
    // The Eclipse palette is dark-only.
    app.connect_startup(|_| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark)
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
            Ok(Request::Utility(id)) => placeholder::present(app, id),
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
    }
}
