//! Closing a picker and pasting what it put on the clipboard into the app
//! that regains focus.

use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use crate::daemon;

/// Portal restore token, so pasting asks for keyboard access only once.
const TOKEN: &str = "remote-desktop-token";

/// Closes `window` and, if `paste` is set, presses Ctrl+V once focus has
/// gone back to the previous app. Set the clipboard before calling: Wayland
/// ignores clipboard writes from unfocused surfaces.
pub fn close_then_paste(window: &impl IsA<gtk::Window>, paste: bool) {
    let window = window.upcast_ref::<gtk::Window>().clone();
    let Some(app) = window.application() else {
        return;
    };
    let hold = app.hold();
    // Close after the current event: tearing down the window that is
    // handling a click leaves GTK's pointer state stuck.
    glib::idle_add_local_once(move || window.close());
    if !paste {
        return;
    }
    glib::spawn_future_local(async move {
        let _hold = hold;
        // The GNOME Shell extension waits for focus to leave Kairo itself.
        let shell = daemon::run_async(async {
            let conn = zbus::Connection::session().await?;
            kairo_platform::paste::paste_via_shell(&conn).await
        })
        .await;
        match shell {
            Some(Ok(())) => return,
            Some(Err(zbus::Error::MethodError(name, _, _)))
                if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" => {}
            Some(Err(e)) => {
                eprintln!("kairo: paste through GNOME Shell failed, it is on the clipboard: {e}");
                return;
            }
            None => {}
        }
        // Give the compositor time to hand focus back to the previous app.
        glib::timeout_future(Duration::from_millis(180)).await;
        let token = kairo_config::load_state(TOKEN);
        match daemon::run_async(async move { kairo_platform::paste::paste(token.as_deref()).await })
            .await
        {
            Some(Ok(Some(token))) => {
                let _ = kairo_config::save_state(TOKEN, &token);
            }
            Some(Ok(None)) => eprintln!("kairo: the desktop gave no token; it will ask again"),
            Some(Err(e)) => eprintln!("kairo: paste failed, it is on the clipboard: {e}"),
            None => eprintln!("kairo: paste task failed"),
        }
    });
}
