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
use kairo_notch::pomodoro::{self, Lengths, Timer};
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
    screen_time: Arc<Mutex<ScreenTime>>,
    pomodoro: Arc<Mutex<Timer>>,
    /// Wakes the Pomodoro task when the timer changes.
    pomodoro_changed: Arc<tokio::sync::Notify>,
}

/// Screen Time's tracker and its store, opened on first use.
#[derive(Default)]
struct ScreenTime {
    tracker: kairo_usage::Tracker,
    store: Option<kairo_usage::Store>,
}

impl ScreenTime {
    fn save(&mut self, span: Option<kairo_usage::Span>) {
        let Some(span) = span else { return };
        if self.store.is_none() {
            match kairo_usage::Store::open_default() {
                Ok(store) => self.store = Some(store),
                Err(e) => return warn!("screen time: {e}"),
            }
        }
        if let Some(Err(e)) = self.store.as_mut().map(|s| s.add(&span)) {
            warn!("screen time: {e}");
        }
    }
}

fn lengths(config: &Config) -> Lengths {
    let n = &config.notch;
    Lengths {
        focus: n.focus_minutes,
        short_break: n.short_break_minutes,
        long_break: n.long_break_minutes,
        rounds: n.rounds,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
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
        if !fresh.utility(UtilityId::ScreenTime).enabled {
            let mut st = self.screen_time.lock().unwrap_or_else(|e| e.into_inner());
            let span = st.tracker.focus(None, 0, unix_now());
            st.save(span);
        }
        *self.config.write().await = fresh;
        info!("config reloaded");
        // The Shell extension follows this property.
        if let Err(e) = self.feedback_changed(&emitter).await {
            warn!("could not announce new feedback settings: {e}");
        }
        if let Err(e) = self.idle_screen_changed(&emitter).await {
            warn!("could not announce new idle screen settings: {e}");
        }
        if let Err(e) = self.notch_changed(&emitter).await {
            warn!("could not announce new notch settings: {e}");
        }
        // New lengths apply to a timer that hasn't started.
        {
            let lengths = lengths(&*self.config.read().await);
            let mut timer = self.pomodoro.lock().unwrap_or_else(|e| e.into_inner());
            if !timer.started {
                timer.reset(&lengths);
            }
        }
        self.pomodoro_changed(&emitter).await.ok();
        Ok(())
    }

    /// Starts or pauses the Pomodoro timer.
    async fn pomodoro_toggle(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        self.pomodoro.lock().unwrap_or_else(|e| e.into_inner()).toggle(now_ms());
        self.pomodoro_changed.notify_one();
        self.pomodoro_changed(&emitter).await.ok();
    }

    async fn pomodoro_reset(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let lengths = lengths(&*self.config.read().await);
        self.pomodoro.lock().unwrap_or_else(|e| e.into_inner()).reset(&lengths);
        self.pomodoro_changed.notify_one();
        self.pomodoro_changed(&emitter).await.ok();
    }

    /// Ends the current phase now.
    async fn pomodoro_skip(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let lengths = lengths(&*self.config.read().await);
        self.pomodoro.lock().unwrap_or_else(|e| e.into_inner()).skip(&lengths, now_ms());
        self.pomodoro_changed.notify_one();
        self.pomodoro_changed(&emitter).await.ok();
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

    /// Called by the GNOME Shell extension when the focused app changes
    /// (`app` is its id, or "" for nothing to count: idle, locked, the
    /// desktop). `idle_secs`: how long there had been no input before this
    /// report; that time isn't counted.
    async fn screen_time_focus(&self, app: &str, idle_secs: u32) {
        let app = {
            let config = self.config.read().await;
            let counted = config.utility(UtilityId::ScreenTime).enabled
                && !config.screen_time.ignore_apps.iter().any(|ignored| ignored == app);
            counted.then_some(app)
        };
        let mut st = self.screen_time.lock().unwrap_or_else(|e| e.into_inner());
        let span = st.tracker.focus(app, i64::from(idle_secs), unix_now());
        st.save(span);
    }

    /// The app being counted and since when (Unix seconds): time Screen
    /// Time hasn't written yet. ("", 0) when nothing is.
    async fn screen_time_pending(&self) -> (String, i64) {
        let st = self.screen_time.lock().unwrap_or_else(|e| e.into_inner());
        st.tracker.pending(unix_now()).map_or((String::new(), 0), |s| (s.app, s.start))
    }

    /// Copy & Paste Feedback settings for the GNOME Shell extension:
    /// (animate copies, animate pastes, strength, app ids to skip). Both
    /// flags are off while the utility is turned off, or shelved.
    #[zbus(property)]
    async fn feedback(&self) -> (bool, bool, f64, Vec<String>) {
        let config = self.config.read().await;
        let on = config.utility(UtilityId::PasteFeedback).enabled && !UtilityId::PasteFeedback.is_shelved();
        let feedback = &config.paste_feedback;
        (
            on && feedback.copy,
            on && feedback.paste,
            feedback.intensity.strength(),
            feedback.ignore_apps.clone(),
        )
    }

    /// Idle Screen settings for the GNOME Shell extension: (on, minutes
    /// without input before it shows, style, the text style's text, the
    /// photos style's folder or "" for Pictures).
    #[zbus(property)]
    async fn idle_screen(&self) -> (bool, u32, String, String, String) {
        let config = self.config.read().await;
        let idle = &config.idle_screen;
        let on = config.utility(UtilityId::IdleScreen).enabled;
        (on, idle.minutes, idle.style.clone(), idle.text.clone(), idle.photos_dir.clone())
    }

    /// Whether the Notch replaces the clock (for the Shell extension).
    #[zbus(property)]
    async fn notch(&self) -> bool {
        self.config.read().await.utility(UtilityId::Notch).enabled
    }

    /// The Pomodoro timer: (phase, running, when it ends in Unix ms while
    /// running, ms left while paused, focus rounds done, rounds before a
    /// long break, started since the last reset).
    #[zbus(property)]
    async fn pomodoro(&self) -> (String, bool, i64, i64, u32, u32, bool) {
        let rounds = self.config.read().await.notch.rounds;
        let t = self.pomodoro.lock().unwrap_or_else(|e| e.into_inner());
        (t.phase.as_str().to_owned(), t.running(), t.ends_at.unwrap_or(0), t.left, t.done, rounds, t.started)
    }

    #[zbus(property)]
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
}

/// Moves the Pomodoro timer on when a phase runs out, and says so.
async fn run_pomodoro(
    conn: zbus::Connection,
    config: Arc<RwLock<Config>>,
    timer: Arc<Mutex<Timer>>,
    changed: Arc<tokio::sync::Notify>,
) {
    loop {
        let ends_at = timer.lock().unwrap_or_else(|e| e.into_inner()).ends_at;
        match ends_at {
            Some(end) => {
                let wait = std::time::Duration::from_millis((end - now_ms()).max(0) as u64);
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = changed.notified() => continue,
                }
            }
            None => {
                changed.notified().await;
                continue;
            }
        }
        let lengths = lengths(&*config.read().await);
        let finished = timer.lock().unwrap_or_else(|e| e.into_inner()).tick(&lengths, now_ms());
        let Some(finished) = finished else { continue };
        if let Ok(iface) = conn.object_server().interface::<_, Daemon>(OBJECT_PATH).await {
            iface.get().await.pomodoro_changed(iface.signal_emitter()).await.ok();
        }
        let (summary, body) = match finished.next {
            pomodoro::Phase::Focus => ("Break's over", "Start the next focus round when you're ready."),
            pomodoro::Phase::ShortBreak => ("Time for a short break", "Stand up, look away from the screen."),
            pomodoro::Phase::LongBreak => ("Time for a long break", "Nice work: that's a full set of rounds."),
        };
        notify(&conn, summary, body).await;
    }
}

/// A desktop notification from Kairo.
async fn notify(conn: &zbus::Connection, summary: &str, body: &str) {
    let hints: std::collections::HashMap<&str, zbus::zvariant::Value> =
        [("sound-name", zbus::zvariant::Value::from("complete")), ("desktop-entry", "dev.kairo.Kairo".into())].into();
    let result = conn
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &("Kairo", 0u32, "dev.kairo.Kairo", summary, body, Vec::<&str>::new(), hints, -1i32),
        )
        .await;
    if let Err(e) = result {
        warn!("notification: {e}");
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
    let config = Arc::new(RwLock::new(config));
    let screen_time = Arc::new(Mutex::new(ScreenTime::default()));
    let timer = Arc::new(Mutex::new(Timer::new(&lengths(&*config.read().await))));
    let timer_changed = Arc::new(tokio::sync::Notify::new());
    let pomodoro_config = config.clone();
    let daemon = Daemon {
        pomodoro: timer.clone(),
        pomodoro_changed: timer_changed.clone(),
        config: config.clone(),
        ui_binary: find_ui_binary(),
        clipboard: Mutex::new(None),
        screen_time: screen_time.clone(),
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

    // Screen Time: write long spans as they grow, notice suspends, and
    // drop history past its retention every few hours.
    let ticking = screen_time.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(kairo_usage::TICK_SECS as u64));
        let mut n = 0u64;
        loop {
            tick.tick().await;
            n += 1;
            let now = unix_now();
            let keep_days = config.read().await.screen_time.keep_days;
            let mut st = ticking.lock().unwrap_or_else(|e| e.into_inner());
            let span = st.tracker.tick(now);
            st.save(span);
            if n % 360 == 1 {
                if let Some(Err(e)) = st.store.as_ref().map(|s| s.prune(now - i64::from(keep_days) * 86_400)) {
                    warn!("screen time: {e}");
                }
            }
        }
    });

    tokio::spawn(run_pomodoro(conn.clone(), pomodoro_config, timer, timer_changed));

    let mut term = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    info!("shutting down");
    let mut st = screen_time.lock().unwrap_or_else(|e| e.into_inner());
    let span = st.tracker.focus(None, 0, unix_now());
    st.save(span);
    Ok(())
}
