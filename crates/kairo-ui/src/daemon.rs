//! Calls from the UI to kairod and the desktop portals.

use std::future::Future;

use gtk::gio;
use kairo_core::UtilityId;
use kairo_ipc::DaemonProxy;
use kairo_platform::Portals;

/// Runs async zbus code off the GTK main thread and awaits the result there.
/// zbus is built on tokio, so each call gets a small current-thread runtime.
pub async fn run_async<F>(future: F) -> Option<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    gio::spawn_blocking(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map(|rt| rt.block_on(future))
            .ok()
    })
    .await
    .ok()
    .flatten()
}

const NOT_RUNNING: &str = "Kairo's background service isn't running. Start it from Settings.";

fn describe(error: zbus::Error) -> String {
    match error {
        // Show the daemon's own message, not the D-Bus error name.
        zbus::Error::MethodError(_, Some(message), _) => message,
        other => other.to_string(),
    }
}

pub async fn trigger(id: UtilityId) -> Result<(), String> {
    run_async(async move {
        let conn = zbus::Connection::session().await.map_err(describe)?;
        let proxy = DaemonProxy::new(&conn).await.map_err(describe)?;
        if proxy.version().await.is_err() {
            return Err(NOT_RUNNING.to_owned());
        }
        proxy.trigger(id.as_str()).await.map_err(describe)
    })
    .await
    .unwrap_or_else(|| Err("could not reach D-Bus".to_owned()))
}

/// Best effort: if the daemon is not running it reads the file on start.
pub async fn reload_config() {
    run_async(async {
        let conn = zbus::Connection::session().await?;
        DaemonProxy::new(&conn).await?.reload_config().await
    })
    .await;
}

pub async fn version() -> Option<String> {
    run_async(async {
        let conn = zbus::Connection::session().await.ok()?;
        DaemonProxy::new(&conn).await.ok()?.version().await.ok()
    })
    .await
    .flatten()
}

pub async fn portals() -> Portals {
    run_async(async {
        match zbus::Connection::session().await {
            Ok(conn) => Portals::probe(&conn).await,
            Err(_) => Portals::default(),
        }
    })
    .await
    .unwrap_or_default()
}

/// Starts kairod from next to this binary, falling back to `$PATH`.
pub fn start() -> std::io::Result<()> {
    let binary = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("kairod")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| "kairod".into());
    std::process::Command::new(binary).spawn().map(drop)
}
