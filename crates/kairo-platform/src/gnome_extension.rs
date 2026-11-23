//! Kairo's GNOME Shell extension (`extensions/gnome-shell/`): whether GNOME
//! has it running, and turning it on. Clipboard history needs it on GNOME.

use std::collections::HashMap;
use std::path::PathBuf;

use zbus::zvariant::OwnedValue;

pub const UUID: &str = "kairo@kairo.dev";

#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionState {
    Active,
    /// Installed and loaded, but switched off.
    Disabled,
    Error(String),
    /// Files are installed but GNOME hasn't loaded them: on Wayland that
    /// takes logging out and back in.
    NeedsRelogin,
    NotInstalled,
    /// GNOME Shell didn't answer (not GNOME, or no session bus).
    Unknown,
}

pub async fn state(conn: &zbus::Connection) -> ExtensionState {
    let info: HashMap<String, OwnedValue> = match conn
        .call_method(
            Some("org.gnome.Shell"),
            "/org/gnome/Shell",
            Some("org.gnome.Shell.Extensions"),
            "GetExtensionInfo",
            &(UUID,),
        )
        .await
        .and_then(|reply| reply.body().deserialize())
    {
        Ok(info) => info,
        Err(_) => return ExtensionState::Unknown,
    };
    let Some(state) = info.get("state").and_then(|v| f64::try_from(v).ok()) else {
        // Unknown to the running shell.
        return if installed() {
            ExtensionState::NeedsRelogin
        } else {
            ExtensionState::NotInstalled
        };
    };
    // GNOME Shell's ExtensionState: ENABLED/ACTIVE = 1, DISABLED = 2,
    // ERROR = 3, OUT_OF_DATE = 4, INITIALIZED = 6, UNINSTALLED = 99.
    match state as i64 {
        1 => ExtensionState::Active,
        2 | 6 => ExtensionState::Disabled,
        4 => ExtensionState::Error("not marked compatible with this GNOME version".into()),
        99 => ExtensionState::NotInstalled,
        _ => ExtensionState::Error(
            info.get("error")
                .and_then(|v| String::try_from(v.clone()).ok())
                .filter(|e| !e.is_empty())
                .unwrap_or_else(|| "failed to load".into()),
        ),
    }
}

/// Asks GNOME Shell to turn the extension on (it must already be loaded).
pub async fn enable(conn: &zbus::Connection) -> zbus::Result<bool> {
    conn.call_method(
        Some("org.gnome.Shell"),
        "/org/gnome/Shell",
        Some("org.gnome.Shell.Extensions"),
        "EnableExtension",
        &(UUID,),
    )
    .await?
    .body()
    .deserialize()
}

/// Plays the Copy & Paste Feedback animations under the pointer, so the
/// hub can show what the intensity setting looks like.
pub async fn preview_feedback(conn: &zbus::Connection) -> zbus::Result<()> {
    conn.call_method(
        Some("dev.kairo.Shell"),
        "/dev/kairo/Shell",
        Some("dev.kairo.Shell1"),
        "PreviewFeedback",
        &(),
    )
    .await
    .map(drop)
}

fn installed() -> bool {
    let user = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    user.into_iter()
        .chain([
            PathBuf::from("/usr/share"),
            PathBuf::from("/usr/local/share"),
        ])
        .any(|dir| dir.join("gnome-shell/extensions").join(UUID).is_dir())
}
