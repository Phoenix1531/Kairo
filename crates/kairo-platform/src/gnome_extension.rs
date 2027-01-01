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
        // Running, but GNOME loads newer installed files only at login.
        1 if info
            .get("version")
            .and_then(|v| f64::try_from(v).ok())
            .zip(installed_version())
            .is_some_and(|(running, installed)| running < installed) =>
        {
            ExtensionState::NeedsRelogin
        }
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

/// Kairo Cats: the cat drops in (if it isn't out) and shows a reaction: ""
/// says hi, "pet", or a system event's name (battery-low, charging, ...).
pub async fn preview_cat(conn: &zbus::Connection, what: &str) -> zbus::Result<()> {
    conn.call_method(Some("dev.kairo.Shell"), "/dev/kairo/Shell", Some("dev.kairo.Shell1"), "PreviewCat", &(what,))
        .await
        .map(drop)
}

/// Always On Top: pins the focused window above all others, or unpins it.
pub async fn toggle_always_on_top(conn: &zbus::Connection) -> zbus::Result<()> {
    conn.call_method(Some("dev.kairo.Shell"), "/dev/kairo/Shell", Some("dev.kairo.Shell1"), "ToggleAlwaysOnTop", &())
        .await
        .map(drop)
}

/// Shows the Idle Screen until the next input.
pub async fn preview_idle_screen(conn: &zbus::Connection) -> zbus::Result<()> {
    conn.call_method(
        Some("dev.kairo.Shell"),
        "/dev/kairo/Shell",
        Some("dev.kairo.Shell1"),
        "PreviewIdleScreen",
        &(),
    )
    .await
    .map(drop)
}

/// A Draw on Screen canvas window, by title, and the monitor it covers:
/// `(x, y, width, height)` in logical (layout) pixels.
pub struct Canvas {
    pub title: String,
    pub monitor: (i32, i32, i32, i32),
}

/// Draw on Screen: registers this process's overlay group (canvas windows by
/// title, one per monitor, and the palette window). The extension then keeps
/// each canvas over its monitor's work area, above other windows and on every
/// workspace, keeps the palette above the canvases, and drops the group when
/// its windows go away. `anchor` is where the palette starts (`top`,
/// `bottom`, `top-left`, …). Returns whether all windows appeared.
pub async fn register_overlay(
    conn: &zbus::Connection,
    canvases: &[Canvas],
    palette: &str,
    anchor: &str,
) -> zbus::Result<bool> {
    let groups: Vec<(&str, i32, i32, i32, i32)> = canvases
        .iter()
        .map(|c| (c.title.as_str(), c.monitor.0, c.monitor.1, c.monitor.2, c.monitor.3))
        .collect();
    let (dest, path, iface) = (Some("dev.kairo.Shell"), "/dev/kairo/Shell", Some("dev.kairo.Shell1"));
    let reply = match conn
        .call_method(dest, path, iface, "RegisterOverlayGroup", &(groups, palette, anchor))
        .await
    {
        // GNOME loads an updated extension only at the next login, so the
        // one running may predate monitors being sent: it places canvases
        // on the monitor of the pointer, which is right with one monitor.
        Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == "org.freedesktop.DBus.Error.UnknownMethod" => {
            // With several monitors it would stack every canvas on one of
            // them, and copies would show another screen without the drawing.
            if canvases.len() > 1 {
                return Err(zbus::Error::Failure(
                    "the Kairo extension GNOME is running is an older version that can't place \
                     canvases on several monitors; log out and back in to load the updated one"
                        .into(),
                ));
            }
            let titles: Vec<&str> = canvases.iter().map(|c| c.title.as_str()).collect();
            conn.call_method(dest, path, iface, "RegisterOverlay", &(titles, palette, anchor))
                .await?
        }
        reply => reply?,
    };
    reply.body().deserialize()
}

/// Lets clicks fall through this process's registered canvases to the apps
/// below (`on`), or makes them take input again. Returns whether there is a
/// registered overlay.
pub async fn set_overlay_pass_through(conn: &zbus::Connection, on: bool) -> zbus::Result<bool> {
    conn.call_method(
        Some("dev.kairo.Shell"),
        "/dev/kairo/Shell",
        Some("dev.kairo.Shell1"),
        "SetOverlayPassThrough",
        &(on,),
    )
    .await?
    .body()
    .deserialize()
}

fn installed() -> bool {
    extension_dirs().next().is_some()
}

/// Where the extension's files are installed, the user's copy first (as
/// GNOME looks them up).
fn extension_dirs() -> impl Iterator<Item = PathBuf> {
    let user = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    user.into_iter()
        .chain([
            PathBuf::from("/usr/share"),
            PathBuf::from("/usr/local/share"),
        ])
        .map(|dir| dir.join("gnome-shell/extensions").join(UUID))
        .filter(|dir| dir.is_dir())
}

/// The `version` of the installed files' `metadata.json`.
fn installed_version() -> Option<f64> {
    extension_dirs()
        .find_map(|dir| std::fs::read_to_string(dir.join("metadata.json")).ok())
        .and_then(|text| metadata_version(&text))
}

fn metadata_version(json: &str) -> Option<f64> {
    let rest = json.split("\"version\"").nth(1)?.trim_start().strip_prefix(':')?.trim_start();
    rest.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_metadata_version() {
        let json = "{\n  \"uuid\": \"kairo@kairo.dev\",\n  \"shell-version\": [\"46\"],\n  \"version\": 3\n}\n";
        assert_eq!(super::metadata_version(json), Some(3.0));
        assert_eq!(super::metadata_version("{}"), None);
    }
}
