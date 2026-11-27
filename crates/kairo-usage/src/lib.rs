//! Screen Time (docs/PLAN.md §4): which app had focus and for how long.
//!
//! The GNOME Shell extension reports focus changes, idleness and the lock
//! screen to kairod; [`Tracker`] turns those reports into spans of use and
//! [`Store`] keeps them, summed per app in 15-minute slots, in
//! `$XDG_DATA_HOME/kairo/screen-time.db`. Only app ids are kept: no window
//! titles, nothing leaves the computer.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no data directory")]
    NoDataDir,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
}

/// How often kairod calls [`Tracker::tick`], in seconds.
pub const TICK_SECS: i64 = 60;
/// The newest part of a span stays unwritten this long, so an idle report
/// (which arrives after the idle delay) can still take it back. Longer than
/// the extension's idle delay.
pub const HOLD_SECS: i64 = 10 * 60;
/// Storage granularity. Every real time zone is a multiple of 15 minutes
/// from UTC, so local days start on a slot boundary.
pub const SLOT_SECS: i64 = 15 * 60;

/// Time an app had focus, in Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub app: String,
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Default)]
pub struct Tracker {
    /// The app being counted, since when.
    current: Option<(String, i64)>,
    last_seen: i64,
}

impl Tracker {
    /// Focus moved to `app` (`None`: nothing counts, as when idle, locked or
    /// on the desktop). `idle_for` seconds without input before this report
    /// are taken back from the previous app. Returns the span to store.
    pub fn focus(&mut self, app: Option<&str>, idle_for: i64, now: i64) -> Option<Span> {
        let span = self.close(now - idle_for.max(0), now);
        self.current = app.filter(|a| !a.is_empty()).map(|a| (a.to_owned(), now));
        self.last_seen = now;
        span
    }

    /// Called every [`TICK_SECS`]. Hands over all but the last [`HOLD_SECS`]
    /// of a long span. A jump of the clock (the computer was suspended, or
    /// the clock was set) ends the span where the jump began: that time
    /// wasn't use.
    pub fn tick(&mut self, now: i64) -> Option<Span> {
        let before = std::mem::replace(&mut self.last_seen, now);
        let gap = now - before;
        if !(0..=3 * TICK_SECS).contains(&gap) {
            // Counting resumes for the same app now.
            let app = self.current.as_ref().map(|(app, _)| app.clone());
            let span = self.close(before, before);
            self.current = app.map(|app| (app, now));
            return span;
        }
        let (app, start) = self.current.as_mut()?;
        let until = now - HOLD_SECS;
        if until - *start < TICK_SECS {
            return None;
        }
        let span = Span { app: app.clone(), start: *start, end: until };
        *start = until;
        Some(span)
    }

    /// What's being counted and not yet handed over, up to `now`.
    pub fn pending(&self, now: i64) -> Option<Span> {
        let (app, start) = self.current.as_ref()?;
        (now > *start).then(|| Span { app: app.clone(), start: *start, end: now })
    }

    /// Ends the current span at `end` (within the span and not after `now`).
    fn close(&mut self, end: i64, now: i64) -> Option<Span> {
        let (app, start) = self.current.take()?;
        let end = end.min(now).max(start);
        (end > start).then_some(Span { app, start, end })
    }
}

/// Seconds `app` has had focus since `from`: its stored total over that
/// time (`totals`, from [`Store::totals`]) plus what's being counted now.
pub fn used_since(totals: &[(String, i64)], pending: Option<&Span>, app: &str, from: i64) -> i64 {
    let stored = totals.iter().find(|(a, _)| a == app).map_or(0, |(_, secs)| *secs);
    let live = pending.filter(|s| s.app == app).map_or(0, |s| (s.end - s.start.max(from)).max(0));
    stored + live
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// `$XDG_DATA_HOME/kairo`.
    pub fn default_dir() -> Result<PathBuf, Error> {
        directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|dirs| dirs.data_dir().to_owned())
            .ok_or(Error::NoDataDir)
    }

    pub fn open_default() -> Result<Self, Error> {
        Self::open(&Self::default_dir()?)
    }

    /// Opens `dir/screen-time.db`.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        std::fs::create_dir_all(dir)?;
        let conn = Connection::open(dir.join("screen-time.db"))?;
        // kairod writes while the UI reads.
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS usage (
                 slot    INTEGER NOT NULL,
                 app     TEXT NOT NULL,
                 seconds INTEGER NOT NULL,
                 PRIMARY KEY (slot, app)
             ) WITHOUT ROWID;",
        )?;
        Ok(Self { conn })
    }

    /// Adds a span, split across the slots it covers.
    pub fn add(&mut self, span: &Span) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        let mut at = span.start;
        while at < span.end {
            let slot = at.div_euclid(SLOT_SECS);
            let until = ((slot + 1) * SLOT_SECS).min(span.end);
            tx.execute(
                "INSERT INTO usage (slot, app, seconds) VALUES (?1, ?2, ?3)
                 ON CONFLICT (slot, app) DO UPDATE SET seconds = seconds + excluded.seconds",
                params![slot, span.app, until - at],
            )?;
            at = until;
        }
        tx.commit()?;
        Ok(())
    }

    /// Seconds per app from `from` to `to` (Unix seconds, slot-aligned),
    /// most used first.
    pub fn totals(&self, from: i64, to: i64) -> Result<Vec<(String, i64)>, Error> {
        let mut statement = self.conn.prepare(
            "SELECT app, SUM(seconds) AS total FROM usage
             WHERE slot >= ?1 AND slot < ?2
             GROUP BY app ORDER BY total DESC, app",
        )?;
        let rows = statement.query_map(
            params![from.div_euclid(SLOT_SECS), to.div_euclid(SLOT_SECS)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Seconds of use per slot from `from` to `to`, all apps together, as
    /// (slot start in Unix seconds, seconds); empty slots are left out.
    pub fn slots(&self, from: i64, to: i64) -> Result<Vec<(i64, i64)>, Error> {
        let mut statement = self.conn.prepare(
            "SELECT slot, SUM(seconds) FROM usage WHERE slot >= ?1 AND slot < ?2 GROUP BY slot ORDER BY slot",
        )?;
        let rows = statement.query_map(
            params![from.div_euclid(SLOT_SECS), to.div_euclid(SLOT_SECS)],
            |row| Ok((row.get::<_, i64>(0)? * SLOT_SECS, row.get(1)?)),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Deletes what's older than `before` (Unix seconds).
    pub fn prune(&self, before: i64) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM usage WHERE slot < ?1", params![before.div_euclid(SLOT_SECS)])?;
        Ok(())
    }

    /// Deletes one app's history.
    pub fn forget(&self, app: &str) -> Result<(), Error> {
        self.conn.execute("DELETE FROM usage WHERE app = ?1", params![app])?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), Error> {
        self.conn.execute("DELETE FROM usage", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn used_since_adds_whats_being_counted() {
        let totals = vec![("a".to_owned(), 600), ("b".to_owned(), 60)];
        // Counting "a" since before midnight (100): only after it counts.
        let live = Span { app: "a".into(), start: 40, end: 400 };
        assert_eq!(used_since(&totals, Some(&live), "a", 100), 900);
        assert_eq!(used_since(&totals, Some(&live), "b", 100), 60);
        assert_eq!(used_since(&totals, None, "c", 100), 0);
    }

    use super::*;

    const T: i64 = 1_800_000_000; // a slot boundary

    fn span(app: &str, start: i64, end: i64) -> Option<Span> {
        Some(Span { app: app.to_owned(), start, end })
    }

    #[test]
    fn focus_changes_close_spans() {
        let mut t = Tracker::default();
        assert_eq!(t.focus(Some("a"), 0, T), None);
        assert_eq!(t.focus(Some("b"), 0, T + 30), span("a", T, T + 30));
        assert_eq!(t.pending(T + 40), span("b", T + 30, T + 40));
        assert_eq!(t.focus(None, 0, T + 50), span("b", T + 30, T + 50));
        assert_eq!(t.pending(T + 60), None);
        assert_eq!(t.focus(Some("a"), 0, T + 100), None);
    }

    #[test]
    fn idle_time_is_taken_back() {
        let mut t = Tracker::default();
        t.focus(Some("a"), 0, T);
        // Idle reported 5 minutes after the last input at T + 100.
        assert_eq!(t.focus(None, 300, T + 400), span("a", T, T + 100));
        // Idle longer than the whole span: nothing counts.
        t.focus(Some("b"), 0, T + 500);
        assert_eq!(t.focus(None, 300, T + 600), None);
    }

    #[test]
    fn ticks_write_long_spans_but_hold_the_tail() {
        let mut t = Tracker::default();
        t.focus(Some("a"), 0, T);
        let mut written = Vec::new();
        for minute in 1..=20 {
            written.extend(t.tick(T + minute * 60));
        }
        let end = T + 20 * 60;
        assert_eq!(written.last().map(|s| s.end), Some(end - HOLD_SECS));
        assert_eq!(written.first().map(|s| s.start), Some(T));
        // Idle 5 minutes still comes off the held tail.
        assert_eq!(t.focus(None, 300, end), span("a", end - HOLD_SECS, end - 300));
    }

    #[test]
    fn suspend_is_not_use() {
        let mut t = Tracker::default();
        t.focus(Some("a"), 0, T);
        assert_eq!(t.tick(T + 60), None);
        // Suspended for an hour after the tick at T + 60.
        assert_eq!(t.tick(T + 3660), span("a", T, T + 60));
        // Counting resumes for the same app.
        assert_eq!(t.focus(Some("b"), 0, T + 3700), span("a", T + 3660, T + 3700));
    }

    #[test]
    fn store_splits_slots_and_sums() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        // 10 minutes across a slot boundary, then more of the same app.
        store.add(&span("a", T + SLOT_SECS - 300, T + SLOT_SECS + 300).unwrap()).unwrap();
        store.add(&span("a", T + SLOT_SECS + 300, T + SLOT_SECS + 400).unwrap()).unwrap();
        store.add(&span("b", T, T + 60).unwrap()).unwrap();
        assert_eq!(
            store.totals(T, T + 2 * SLOT_SECS).unwrap(),
            [("a".to_owned(), 700), ("b".to_owned(), 60)]
        );
        // Only the first slot.
        assert_eq!(
            store.totals(T, T + SLOT_SECS).unwrap(),
            [("a".to_owned(), 300), ("b".to_owned(), 60)]
        );
        assert_eq!(
            store.slots(T, T + 2 * SLOT_SECS).unwrap(),
            [(T, 360), (T + SLOT_SECS, 400)]
        );
        store.forget("b").unwrap();
        store.prune(T + SLOT_SECS).unwrap();
        assert_eq!(store.totals(T, T + 2 * SLOT_SECS).unwrap(), [("a".to_owned(), 400)]);
        store.clear().unwrap();
        assert!(store.totals(T, T + 2 * SLOT_SECS).unwrap().is_empty());
    }
}
