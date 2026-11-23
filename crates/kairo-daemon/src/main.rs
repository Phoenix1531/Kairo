//! kairod — headless background service.
//!
//! Owns the D-Bus API and launches the UI process on demand. It deliberately
//! links no GTK so it stays small while running all day (docs/PLAN.md §2).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use kairo_clipboard::{Item, Store};
use kairo_config::Config;
use kairo_core::UtilityId;
use kairo_ipc::{BUS_NAME, OBJECT_PATH, UtilityRow};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::RwLock;
use tracing::{debug, info, warn};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

struct Daemon {
    config: Arc<RwLock<Config>>,
    ui_binary: PathBuf,
    /// Clipboard history, opened on the first copy.
    clipboard: Mutex<Option<Store>>,
}

#[zbus::interface(name = "dev.kairo.Daemon1")]
impl Daemon {
    async fn trigger(&self, utility: &str, activation_token: &str) -> fdo::Result<()> {
        let id: UtilityId = utility
            .parse()
            .map_err(|e: kairo_core::UnknownUtility| fdo::Error::InvalidArgs(e.to_string()))?;
        if !self.config.read().await.utility(id).enabled {
            return Err(fdo::Error::Failed(format!("{id} is disabled in settings")));
        }
        info!(%id, "trigger");
        // The UI is a single GApplication instance: if one is already running
        // this hands the request to it, otherwise it starts a new one.
        let mut command = tokio::process::Command::new(&self.ui_binary);
        command.args(["--utility", id.as_str()]);
        // GTK reads the token from the environment, both when starting fresh
        // and when forwarding to an already-running instance.
        for var in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
            command.env_remove(var);
        }
        if !activation_token.is_empty() {
            command.env("XDG_ACTIVATION_TOKEN", activation_token);
            command.env("DESKTOP_STARTUP_ID", activation_token);
        }
        command
            .spawn()
            .map_err(|e| fdo::Error::SpawnFailed(format!("{}: {e}", self.ui_binary.display())))?;
        Ok(())
    }

    async fn list_utilities(&self) -> Vec<UtilityRow> {
        let config = self.config.read().await;
        UtilityId::ALL
            .into_iter()
            .map(|id| {
                (
                    id.as_str().to_owned(),
                    id.display_name().to_owned(),
                    config.utility(id).enabled,
                )
            })
            .collect()
    }

    async fn reload_config(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let fresh = Config::load().map_err(|e| fdo::Error::Failed(e.to_string()))?;
        *self.config.write().await = fresh;
        info!("config reloaded");
        // The Shell extension follows this property.
        if let Err(e) = self.feedback_changed(&emitter).await {
            warn!("could not announce new feedback settings: {e}");
        }
        Ok(())
    }

    /// Called by the GNOME Shell extension when the clipboard changes, with
    /// the offered MIME types and the focused app's id. Returns the type to
    /// send to `ClipboardAdd`, or "" to skip this copy.
    async fn clipboard_offer(&self, mimes: Vec<String>, source: &str) -> String {
        let config = self.config.read().await;
        if !config.utility(UtilityId::Clipboard).enabled || config.clipboard.ignores(source) {
            return String::new();
        }
        kairo_clipboard::choose(&mimes)
            .unwrap_or_default()
            .to_owned()
    }

    async fn clipboard_add(&self, mime: &str, source: &str, data: Vec<u8>) -> fdo::Result<()> {
        let settings = {
            let config = self.config.read().await;
            if !config.utility(UtilityId::Clipboard).enabled || config.clipboard.ignores(source) {
                return Ok(());
            }
            config.clipboard.clone()
        };
        if data.len() > settings.max_item_mb as usize * 1024 * 1024 {
            debug!(bytes = data.len(), "clipboard: copy too large, skipped");
            return Ok(());
        }
        let Some(item) = Item::from_mime(mime, &data) else {
            return Ok(());
        };
        let failed = |e: kairo_clipboard::Error| fdo::Error::Failed(e.to_string());
        let mut store = self.clipboard.lock().unwrap_or_else(|e| e.into_inner());
        if store.is_none() {
            *store = Some(Store::open_default().map_err(failed)?);
        }
        let store = store.as_ref().expect("opened above");
        store.add(&item, source).map_err(failed)?;
        store.prune(settings.max_entries as usize).map_err(failed)?;
        // Never log the content itself.
        debug!(mime, source, bytes = data.len(), "clipboard: kept");
        Ok(())
    }

    /// Copy & Paste Feedback settings for the GNOME Shell extension:
    /// (animate copies, animate pastes, strength, app ids to skip). Both
    /// flags are off while the utility is turned off.
    #[zbus(property)]
    async fn feedback(&self) -> (bool, bool, f64, Vec<String>) {
        let config = self.config.read().await;
        let on = config.utility(UtilityId::PasteFeedback).enabled;
        let feedback = &config.paste_feedback;
        (
            on && feedback.copy,
            on && feedback.paste,
            feedback.intensity.strength(),
            feedback.ignore_apps.clone(),
        )
    }

    #[zbus(property)]
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
}

/// `kairo-ui` is installed next to `kairod`; fall back to `$PATH`.
fn find_ui_binary() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("kairo-ui")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from("kairo-ui"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("KAIRO_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config = Config::load().unwrap_or_else(|e| {
        warn!("{e}; using defaults");
        Config::default()
    });
    let daemon = Daemon {
        config: Arc::new(RwLock::new(config)),
        ui_binary: find_ui_binary(),
        clipboard: Mutex::new(None),
    };

    let conn = zbus::connection::Builder::session()?
        .serve_at(OBJECT_PATH, daemon)?
        .build()
        .await
        .context("could not connect to the D-Bus session bus")?;
    // Claim the name exclusively: no queueing and no replacement, so a second
    // kairod exits instead of silently taking over the running one.
    let reply = conn
        .request_name_with_flags(BUS_NAME, fdo::RequestNameFlags::DoNotQueue.into())
        .await
        .map_err(|e| match e {
            zbus::Error::NameTaken => anyhow::anyhow!("kairod is already running"),
            other => anyhow::Error::new(other).context("could not claim the D-Bus name"),
        })?;
    if !matches!(reply, fdo::RequestNameReply::PrimaryOwner) {
        anyhow::bail!("kairod is already running");
    }
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "kairod ready on {BUS_NAME}"
    );

    let mut term = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    info!("shutting down");
    Ok(())
}
