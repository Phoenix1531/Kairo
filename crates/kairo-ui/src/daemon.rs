//! Calls from the UI to kairod and the desktop portals.

use std::future::Future;
use std::sync::OnceLock;

use kairo_ipc::DaemonProxy;
use kairo_platform::Portals;

/// Runs async zbus code off the GTK main thread and awaits the result there.
///
/// Everything shares one tokio runtime that lives as long as the process.
/// ashpd keeps a single D-Bus connection in a global; its background task
/// runs on the runtime that first opened it, so a runtime per call would
/// leave every later portal request on a dead connection, waiting forever.
pub async fn run_async<F>(future: F) -> Option<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    // A JoinHandle can be awaited from any executor, here GLib's.
    runtime()?.spawn(future).await.ok()
}

fn runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("kairo-dbus")
                .enable_all()
                .build()
                .inspect_err(|e| eprintln!("kairo: could not start the D-Bus runtime: {e}"))
                .ok()
        })
        .as_ref()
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

/// The Notch's Pomodoro timer, as kairod's `Pomodoro` property has it.
pub type Pomodoro = (String, bool, i64, i64, u32, u32, bool);

pub async fn pomodoro() -> Option<Pomodoro> {
    run_async(async {
        let conn = zbus::Connection::session().await.ok()?;
        DaemonProxy::new(&conn).await.ok()?.pomodoro().await.ok()
    })
    .await
    .flatten()
}

#[derive(Clone, Copy)]
pub enum PomodoroAction {
    Toggle,
    Reset,
    Skip,
}

pub async fn pomodoro_do(action: PomodoroAction) {
    run_async(async move {
        let conn = zbus::Connection::session().await?;
        let proxy = DaemonProxy::new(&conn).await?;
        match action {
            PomodoroAction::Toggle => proxy.pomodoro_toggle().await,
            PomodoroAction::Reset => proxy.pomodoro_reset().await,
            PomodoroAction::Skip => proxy.pomodoro_skip().await,
        }
    })
    .await;
}
