//! Pasting into whichever app has focus.
//!
//! Wayland apps can't send input to each other. On GNOME, Kairo's Shell
//! extension presses the keys ([`paste_via_shell`]): no permission dialog,
//! and it waits for focus to leave Kairo first. Elsewhere Kairo asks the
//! xdg-desktop-portal RemoteDesktop interface for a keyboard ([`paste`]); the
//! first use shows the desktop's permission dialog, and the returned restore
//! token lets later pastes skip it.

use std::time::Duration;

use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop};
use ashpd::desktop::{PersistMode, ResponseError};

/// App ids (matched as case-insensitive substrings) that paste with
/// Ctrl+Shift+V because Ctrl+V means something else in a terminal.
pub const TERMINALS: &[&str] = &[
    "org.gnome.terminal",
    "org.gnome.console",
    "org.gnome.ptyxis",
    "kgx",
    "konsole",
    "kitty",
    "alacritty",
    "wezterm",
    "tilix",
    "terminator",
    "xterm",
    "foot",
    "ghostty",
    "blackbox",
];

const KEY_CONTROL_L: i32 = 0xffe3;
const KEY_V: i32 = 0x76;

/// Asks the GNOME Shell extension to paste, with Ctrl+Shift+V in terminals.
/// Fails with `ServiceUnknown` when the extension isn't running.
pub async fn paste_via_shell(conn: &zbus::Connection) -> zbus::Result<()> {
    conn.call_method(
        Some("dev.kairo.Shell"),
        "/dev/kairo/Shell",
        Some("dev.kairo.Shell1"),
        "Paste",
        &(TERMINALS,),
    )
    .await
    .map(drop)
}

#[derive(Debug, thiserror::Error)]
pub enum PasteError {
    #[error("keyboard access was declined")]
    Declined,
    #[error("remote desktop portal failed: {0}")]
    Portal(#[from] ashpd::Error),
}

/// Presses Ctrl+V in the focused window. Returns the restore token to pass
/// next time (it changes on every use).
pub async fn paste(restore_token: Option<&str>) -> Result<Option<String>, PasteError> {
    let declined = |e| match e {
        ashpd::Error::Response(ResponseError::Cancelled) => PasteError::Declined,
        other => PasteError::Portal(other),
    };
    let portal = RemoteDesktop::new().await?;
    let session = portal.create_session().await?;
    portal
        .select_devices(
            &session,
            DeviceType::Keyboard.into(),
            restore_token,
            PersistMode::ExplicitlyRevoked,
        )
        .await?
        .response()
        .map_err(declined)?;
    let devices = portal
        .start(&session, None)
        .await?
        .response()
        .map_err(declined)?;
    if restore_token.is_none() {
        // The permission dialog just closed; let focus return to the app.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    let result = async {
        for (key, state) in [
            (KEY_CONTROL_L, KeyState::Pressed),
            (KEY_V, KeyState::Pressed),
            (KEY_V, KeyState::Released),
            (KEY_CONTROL_L, KeyState::Released),
        ] {
            portal.notify_keyboard_keysym(&session, key, state).await?;
        }
        Ok::<_, ashpd::Error>(())
    }
    .await;
    let _ = session.close().await;
    result?;
    Ok(devices.restore_token().map(ToOwned::to_owned))
}
