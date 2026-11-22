//! Calls from the UI to kairod and the desktop portals.

use std::future::Future;

use gtk::gio;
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
