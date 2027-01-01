//! kairod — headless background service.
//!
//! Owns the D-Bus API and launches the UI process on demand. It deliberately
//! links no GTK so it stays small while running all day (docs/PLAN.md §2).

mod cat_events;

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
    /// Kairo Cat's love meter, per character, and when it was last saved.
    love: Mutex<(std::collections::HashMap<String, u32>, i64)>,
}

/// Screen Time's tracker and its store, opened on first use.
#[derive(Default)]
struct ScreenTime {
    tracker: kairo_usage::Tracker,
    store: Option<kairo_usage::Store>,
    /// App timers already announced: the day (its midnight) and limit.
    announced: Announced,
    /// The first check since kairod started has run.
    primed: bool,
}

impl ScreenTime {
    /// App timers that ran out since the last check: (name, minutes).
    fn timers_up(&mut self, timers: &[kairo_config::AppTimer], now: i64) -> Vec<(String, u32)> {
        let Some(midnight) = local_midnight() else { return Vec::new() };
        let store = match &self.store {
            Some(store) => store,
            None => match kairo_usage::Store::open_default() {
                Ok(store) => self.store.insert(store),
                Err(e) => {
                    warn!("screen time: {e}");
                    return Vec::new();
                }
            },
        };
        // Totals go by 15-minute slot; up to the end of the current one.
        let until = (now / kairo_usage::SLOT_SECS + 1) * kairo_usage::SLOT_SECS;
        let totals = match store.totals(midnight, until) {
            Ok(totals) => totals,
            Err(e) => {
                warn!("screen time: {e}");
                return Vec::new();
            }
        };
        let pending = self.tracker.pending(now);
        let used = |app: &str| kairo_usage::used_since(&totals, pending.as_ref(), app, midnight);
        let up = timers_due(&mut self.announced, timers, used, midnight, self.primed);
        self.primed = true;
        up
    }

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

type Announced = std::collections::HashMap<String, (i64, u32)>;

/// Timers whose app has reached its limit today and weren't announced for
/// that day and limit: (name, minutes). A limit changed after it ran out
/// counts as new. Not `primed` (kairod just started, say after logging back
/// in), timers already up are noted without announcing them again.
fn timers_due(
    announced: &mut Announced,
    timers: &[kairo_config::AppTimer],
    used: impl Fn(&str) -> i64,
    midnight: i64,
    primed: bool,
) -> Vec<(String, u32)> {
    let mut up = Vec::new();
    // A 0-minute limit (hand-edited) would fire the moment the day starts.
    for timer in timers.iter().filter(|t| t.minutes > 0) {
        let key = (midnight, timer.minutes);
        if used(&timer.app) >= i64::from(timer.minutes) * 60 && announced.get(&timer.app) != Some(&key) {
            announced.insert(timer.app.clone(), key);
            if primed {
                up.push((timer.name.clone(), timer.minutes));
            }
        }
    }
    up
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

/// Today's local midnight, in Unix seconds.
/// Where the date of the cat's last greeting is kept.
const GREETED: &str = "cat-greeted";

/// Whether the day's greeting is due: `last` (the saved date) isn't today.
fn greet_due(today: &str, last: Option<&str>) -> bool {
    last.map(str::trim) != Some(today)
}

/// A character's love meter, as saved.
fn load_love(character: &str) -> u32 {
    kairo_config::load_state(&format!("cat-love-{character}")).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

fn save_love(meters: &std::collections::HashMap<String, u32>) {
    for (character, points) in meters {
        if let Err(e) = kairo_config::save_state(&format!("cat-love-{character}"), &points.to_string()) {
            warn!("could not save the cat's love meter: {e}");
        }
    }
}

/// Kairo Cat's system awareness: every 30 s while the cat is out and
/// reacting, reads the battery, CPU, temperature and connectivity, and
/// announces what changed (cat_events::Watch decides).
async fn watch_for_cat(conn: zbus::Connection, config: Arc<RwLock<Config>>) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    let mut watch = cat_events::Watch::default();
    let mut cpu = kairo_notch::system::CpuTimes::read();
    loop {
        tick.tick().await;
        let on = {
            let config = config.read().await;
            config.utility(UtilityId::Cat).enabled && config.cat.system_reactions
        };
        if !on {
            // Starts fresh next time, rather than reacting to old changes.
            watch = cat_events::Watch::default();
            continue;
        }
        let now_cpu = kairo_notch::system::CpuTimes::read();
        let sample = cat_events::Sample {
            battery: kairo_notch::system::battery().map(|b| (b.percent, b.charging)),
            cpu: now_cpu.as_ref().zip(cpu.as_ref()).map(|(now, before)| now.usage_since(before)),
            temperature: kairo_notch::system::temperature(),
            online: connectivity(&conn).await,
        };
        cpu = now_cpu;
        let events = watch.observe(sample, unix_now());
        if events.is_empty() {
            continue;
        }
        let Ok(iface) = conn.object_server().interface::<_, Daemon>(OBJECT_PATH).await else { continue };
        for event in events {
            info!("cat event: {event}");
            Daemon::cat_event(iface.signal_emitter(), event).await.ok();
        }
    }
}

/// Whether NetworkManager says the internet is reachable; None without it
/// or while it doesn't know.
async fn connectivity(conn: &zbus::Connection) -> Option<bool> {
    let proxy = zbus::fdo::PropertiesProxy::builder(conn)
        .destination("org.freedesktop.NetworkManager")
        .ok()?
        .path("/org/freedesktop/NetworkManager")
        .ok()?
        .build()
        .await
        .ok()?;
    let name = zbus::names::InterfaceName::try_from("org.freedesktop.NetworkManager").ok()?;
    let value = proxy.get(name, "Connectivity").await.ok()?;
    // NM_CONNECTIVITY_*: 0 unknown, 1 none, 2 portal, 3 limited, 4 full.
    match u32::try_from(value).ok()? {
        0 => None,
        c => Some(c == 4),
    }
}

fn local_midnight() -> Option<i64> {
    let now = glib::DateTime::now_local().ok()?;
    glib::DateTime::from_local(now.year(), now.month(), now.day_of_month(), 0, 0, 0.0).ok().map(|d| d.to_unix())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A Window Zones zone as D-Bus sends it.
type Zone = (u32, u32, u32, u32);

fn effect_ms(ms: u32) -> u32 {
    ms.clamp(*kairo_config::EFFECT_MS.start(), *kairo_config::EFFECT_MS.end())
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
        if let Err(e) = self.closing_effect_changed(&emitter).await {
            warn!("could not announce new closing effect settings: {e}");
        }
        if let Err(e) = self.always_on_top_changed(&emitter).await {
            warn!("could not announce new always on top settings: {e}");
        }
        if let Err(e) = self.window_zones_changed(&emitter).await {
            warn!("could not announce new window zones: {e}");
        }
        if let Err(e) = self.magic_lamp_changed(&emitter).await {
            warn!("could not announce new magic lamp settings: {e}");
        }
        if let Err(e) = self.desktop_cube_changed(&emitter).await {
            warn!("could not announce new desktop cube settings: {e}");
        }
        if let Err(e) = self.cat_changed(&emitter).await {
            warn!("could not announce new cat settings: {e}");
        }
        if let Err(e) = self.enabled_changed(&emitter).await {
            warn!("could not announce the enabled state: {e}");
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

    /// Whether any Kairo utility is on at all (for the Shell extension). When
    /// false — the hub's "All utilities" switch is off — the extension stops
    /// watching the clipboard and reporting focus, so "off" means the
    /// extension genuinely does nothing rather than kairod discarding it.
    #[zbus(property)]
    async fn enabled(&self) -> bool {
        let config = self.config.read().await;
        Config::switchable().any(|id| config.utility(id).enabled)
    }

    /// Kairo Cat settings for the GNOME Shell extension: (on, character,
    /// sprite scale, sounds, walks on windows, speech bubbles, random
    /// behaviour, reduced motion, minutes before Mochi asks for attention).
    #[zbus(property)]
    async fn cat(&self) -> (bool, String, u32, bool, bool, bool, bool, bool, u32) {
        let config = self.config.read().await;
        let cat = &config.cat;
        (
            config.utility(UtilityId::Cat).enabled,
            cat.character_id().to_owned(),
            cat.scale(),
            cat.sounds,
            cat.roam_windows,
            cat.dialogue,
            cat.random_behaviour,
            cat.reduced_motion,
            cat.attention_minutes.max(1),
        )
    }

    /// Whether the cat should greet you: true for the first call each local
    /// day, false after that and when the greeting is off.
    async fn greet_today(&self) -> bool {
        if !self.config.read().await.cat.greeting {
            return false;
        }
        let Ok(now) = glib::DateTime::now_local() else { return false };
        let today = format!("{}-{:02}-{:02}", now.year(), now.month(), now.day_of_month());
        let due = greet_due(&today, kairo_config::load_state(GREETED).as_deref());
        if due && let Err(e) = kairo_config::save_state(GREETED, &today) {
            warn!("could not save the greeting date: {e}");
        }
        due
    }

    /// Adds `points` to a character's love meter (0 just reads it) and
    /// returns the total. Saved at most once a minute, and at exit.
    async fn love(&self, character: &str, points: u32) -> u32 {
        let mut love = self.love.lock().unwrap_or_else(|e| e.into_inner());
        let (meters, saved_at) = &mut *love;
        let total = meters.entry(character.to_owned()).or_insert_with(|| load_love(character));
        *total = total.saturating_add(points);
        let total = *total;
        if points > 0 && unix_now() - *saved_at >= 60 {
            *saved_at = unix_now();
            save_love(meters);
        }
        total
    }

    /// Something happened the cat may react to: battery-low,
    /// battery-critical, charging, cpu-high, temperature-high, offline or online.
    #[zbus(signal)]
    async fn cat_event(emitter: &SignalEmitter<'_>, event: &str) -> zbus::Result<()>;

    /// Closing Window Effect settings for the GNOME Shell extension: (on,
    /// effect id, duration in ms, kept to a sane range).
    #[zbus(property)]
    async fn closing_effect(&self) -> (bool, String, u32) {
        let config = self.config.read().await;
        let effect = &config.closing_effect;
        let range = kairo_config::ClosingEffectConfig::DURATIONS_MS;
        let duration = effect.duration_ms.clamp(*range.start(), *range.end());
        (config.utility(UtilityId::ClosingEffect).enabled, effect.effect.clone(), duration)
    }

    /// Always On Top settings for the GNOME Shell extension: (on, show a
    /// border, its color as #RRGGBB, its thickness in pixels).
    #[zbus(property)]
    async fn always_on_top(&self) -> (bool, bool, String, u32) {
        let config = self.config.read().await;
        let pin = &config.always_on_top;
        let range = kairo_config::AlwaysOnTopConfig::THICKNESS;
        let thickness = pin.thickness.clamp(*range.start(), *range.end());
        (config.utility(UtilityId::AlwaysOnTop).enabled, pin.border, pin.safe_color(), thickness)
    }

    /// Window Zones for the GNOME Shell extension: (on, gap in pixels, arrow
    /// keys move windows, each monitor's zones by connector, the zones of
    /// every other monitor). Zones are (x, y, width, height) in 10,000ths.
    #[zbus(property)]
    async fn window_zones(&self) -> (bool, u32, bool, std::collections::HashMap<String, Vec<Zone>>, Vec<Zone>) {
        let config = self.config.read().await;
        let settings = &config.window_zones;
        let range = kairo_config::zones::WindowZonesConfig::GAPS;
        let zones = |layout: &kairo_config::zones::ZoneLayout| layout.zones().into_iter().map(|[x, y, w, h]| (x, y, w, h)).collect();
        (
            config.utility(UtilityId::WindowZones).enabled,
            settings.gap.clamp(*range.start(), *range.end()),
            settings.keyboard,
            settings.monitors.iter().map(|(connector, layout)| (connector.clone(), zones(layout))).collect(),
            zones(&kairo_config::zones::ZoneLayout::default()),
        )
    }

    /// Magic Lamp settings for the GNOME Shell extension: (on, duration in ms).
    #[zbus(property)]
    async fn magic_lamp(&self) -> (bool, u32) {
        let config = self.config.read().await;
        (config.utility(UtilityId::MagicLamp).enabled, effect_ms(config.magic_lamp.duration_ms))
    }

    /// Desktop Cube settings for the GNOME Shell extension: (on, a turn's
    /// duration in ms, in the overview too, dragging the top bar turns it).
    #[zbus(property)]
    async fn desktop_cube(&self) -> (bool, u32, bool, bool) {
        let config = self.config.read().await;
        let cube = &config.desktop_cube;
        (config.utility(UtilityId::DesktopCube).enabled, effect_ms(cube.duration_ms), cube.overview, cube.drag)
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
    let cat_config = config.clone();
    let daemon = Daemon {
        pomodoro: timer.clone(),
        pomodoro_changed: timer_changed.clone(),
        config: config.clone(),
        ui_binary: find_ui_binary(),
        clipboard: Mutex::new(None),
        screen_time: screen_time.clone(),
        love: Mutex::new((std::collections::HashMap::new(), 0)),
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

    // Always ready: load the UI shortly after login, so the first shortcut
    // opens its tool instantly instead of waiting for GTK to start.
    if config.read().await.general.ui_always_ready {
        let ui = find_ui_binary();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            if let Err(e) = tokio::process::Command::new(&ui).arg("--background").spawn() {
                warn!("could not preload {}: {e}", ui.display());
            }
        });
    }

    // Screen Time: write long spans as they grow, notice suspends, and
    // drop history past its retention every few hours.
    let ticking = screen_time.clone();
    let tick_conn = conn.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(kairo_usage::TICK_SECS as u64));
        let mut n = 0u64;
        loop {
            tick.tick().await;
            n += 1;
            let now = unix_now();
            let (keep_days, timers, on) = {
                let config = config.read().await;
                (config.screen_time.keep_days, config.screen_time.timers.clone(), config.utility(UtilityId::ScreenTime).enabled)
            };
            let up = {
                let mut st = ticking.lock().unwrap_or_else(|e| e.into_inner());
                let span = st.tracker.tick(now);
                st.save(span);
                if n % 360 == 1 {
                    if let Some(Err(e)) = st.store.as_ref().map(|s| s.prune(now - i64::from(keep_days) * 86_400)) {
                        warn!("screen time: {e}");
                    }
                }
                if on && !timers.is_empty() { st.timers_up(&timers, now) } else { Vec::new() }
            };
            for (name, minutes) in up {
                let spent = if minutes >= 60 && minutes % 60 == 0 {
                    format!("{} h", minutes / 60)
                } else if minutes >= 60 {
                    format!("{} h {} min", minutes / 60, minutes % 60)
                } else {
                    format!("{minutes} min")
                };
                notify(&tick_conn, &format!("Time's up for {name}"), &format!("You've used it for {spent} today, your limit.")).await;
            }
        }
    });

    tokio::spawn(run_pomodoro(conn.clone(), pomodoro_config, timer, timer_changed));
    tokio::spawn(watch_for_cat(conn.clone(), cat_config));

    let mut term = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    info!("shutting down");
    if let Ok(iface) = conn.object_server().interface::<_, Daemon>(OBJECT_PATH).await {
        save_love(&iface.get().await.love.lock().unwrap_or_else(|e| e.into_inner()).0);
    }
    let mut st = screen_time.lock().unwrap_or_else(|e| e.into_inner());
    let span = st.tracker.focus(None, 0, unix_now());
    st.save(span);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cat_greets_once_a_day() {
        assert!(greet_due("2026-12-12", None));
        // Saved today (as kairod writes it, maybe with a newline): no repeat.
        assert!(!greet_due("2026-12-12", Some("2026-12-12\n")));
        assert!(greet_due("2026-12-13", Some("2026-12-12")));
    }

    fn timer(app: &str, minutes: u32) -> kairo_config::AppTimer {
        kairo_config::AppTimer { app: app.into(), name: app.into(), minutes }
    }

    #[test]
    fn timers_announce_once_per_day_and_limit() {
        let mut announced = Announced::new();
        let used = |app: &str| if app == "a" { 50 * 60 } else { 10 * 60 };
        let timers = [timer("a", 45), timer("b", 30), timer("z", 0)];
        // Started after "a" ran out: noted, not announced again.
        assert!(timers_due(&mut announced, &timers, used, 0, false).is_empty());
        assert!(timers_due(&mut announced, &timers, used, 0, true).is_empty());
        // Lowered after it ran out: a new limit, announced.
        let lowered = [timer("a", 40)];
        assert_eq!(timers_due(&mut announced, &lowered, used, 0, true), [("a".to_owned(), 40)]);
        assert!(timers_due(&mut announced, &lowered, used, 0, true).is_empty());
        // Raised past what's used: nothing until it's reached.
        assert!(timers_due(&mut announced, &[timer("a", 60)], used, 0, true).is_empty());
        // A new day starts over.
        assert_eq!(timers_due(&mut announced, &lowered, used, 86_400, true), [("a".to_owned(), 40)]);
    }
}
