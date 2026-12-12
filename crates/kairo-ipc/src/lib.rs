//! The `dev.kairo.Daemon1` D-Bus interface.
//!
//! The daemon serves it; the CLI, the UI, the GNOME Shell extension and the
//! KWin script all talk to it. Bump the trailing number on breaking changes.

pub const BUS_NAME: &str = "dev.kairo.Daemon";
pub const OBJECT_PATH: &str = "/dev/kairo/Daemon";
pub const INTERFACE: &str = "dev.kairo.Daemon1";

/// One row of `ListUtilities`: (id, display name, enabled).
pub type UtilityRow = (String, String, bool);

#[zbus::proxy(
    interface = "dev.kairo.Daemon1",
    default_service = "dev.kairo.Daemon",
    default_path = "/dev/kairo/Daemon"
)]
pub trait Daemon {
    /// Runs a utility, e.g. `color-picker`. Fails if it is unknown or disabled.
    ///
    /// `activation_token` is the caller's `XDG_ACTIVATION_TOKEN` (or X11
    /// startup id), or empty. Passing it on lets the compositor give the
    /// utility's window focus instead of treating it as focus stealing.
    fn trigger(&self, utility: &str, activation_token: &str) -> zbus::Result<()>;

    fn list_utilities(&self) -> zbus::Result<Vec<UtilityRow>>;

    /// Re-reads the config file. Called by the hub after it saves.
    fn reload_config(&self) -> zbus::Result<()>;

    /// Clipboard history on GNOME: the Shell extension reports a copy's MIME
    /// types and focused app, and gets back the type to send ("" = skip).
    fn clipboard_offer(&self, mimes: &[&str], source: &str) -> zbus::Result<String>;

    fn clipboard_add(&self, mime: &str, source: &str, data: &[u8]) -> zbus::Result<()>;

    /// Screen Time: the app being counted and since when (Unix seconds),
    /// not yet in the database; ("", 0) when nothing is.
    fn screen_time_pending(&self) -> zbus::Result<(String, i64)>;

    /// The Notch's Pomodoro timer: start or pause, back to the start, end
    /// the current phase.
    fn pomodoro_toggle(&self) -> zbus::Result<()>;
    fn pomodoro_reset(&self) -> zbus::Result<()>;
    fn pomodoro_skip(&self) -> zbus::Result<()>;

    /// (phase, running, ends at in Unix ms while running, ms left while
    /// paused, focus rounds done, rounds before a long break, started).
    #[zbus(property)]
    fn pomodoro(&self) -> zbus::Result<(String, bool, i64, i64, u32, u32, bool)>;

    #[zbus(property)]
    fn version(&self) -> zbus::Result<String>;

    /// Whether any Kairo utility is on at all (the hub's "All utilities"
    /// switch). False means the GNOME Shell extension should do nothing.
    #[zbus(property)]
    fn enabled(&self) -> zbus::Result<bool>;
}
