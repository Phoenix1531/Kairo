//! The Notch's own music player: plays songs from the Music folder through
//! GTK's media support (GStreamer), keeps playing with the panel closed,
//! and announces itself over MPRIS, so the Notch, GNOME's media controls
//! and the keyboard's media keys all work with it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use adw::prelude::*;
use gtk::{gio, glib};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const AUDIO: [&str; 8] = ["mp3", "flac", "ogg", "opus", "m4a", "aac", "wav", "wma"];
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

/// The player's MPRIS bus name. A second, debug instance (a preview)
/// takes its own, so it never collides with the one in use.
pub fn mpris_name() -> &'static str {
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_NON_UNIQUE").is_some() {
        return "org.mpris.MediaPlayer2.kairo.preview";
    }
    "org.mpris.MediaPlayer2.kairo"
}

/// A song: its file, and the title and artist from its tags; without
/// tags, its file name and folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    /// From the file's headers; 0 if they don't say.
    pub length_us: i64,
}

impl Song {
    fn from_path(path: PathBuf) -> Song {
        use lofty::file::{AudioFile, TaggedFileExt};
        use lofty::tag::Accessor;
        let tags = lofty::read_from_path(&path).ok();
        let tag = tags.as_ref().and_then(|t| t.primary_tag().or_else(|| t.first_tag()));
        let tagged = |f: fn(&lofty::tag::Tag) -> Option<std::borrow::Cow<'_, str>>| {
            tag.and_then(f).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        };
        // "Artist - Title" or "Title - Artist"? Names can't tell, so
        // untagged files keep their whole name.
        let title = tagged(|t| t.title())
            .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        let artist = tagged(|t| t.artist()).unwrap_or_else(|| {
            path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        });
        // GTK's player can't tell some MP3s' length; the headers can.
        let length_us = tags.as_ref().map_or(0, |t| t.properties().duration().as_micros() as i64);
        Song { path, title, artist, length_us }
    }
}

/// Every song under `dir`, by artist then title.
pub fn library(dir: &Path) -> Vec<Song> {
    let mut songs = Vec::new();
    let mut stack = vec![(dir.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            match entry.file_type() {
                Ok(t) if t.is_dir() && !hidden && depth < 6 => stack.push((path, depth + 1)),
                Ok(t) if t.is_file() && path.extension().is_some_and(|e| AUDIO.contains(&e.to_string_lossy().to_lowercase().as_str())) => {
                    songs.push(Song::from_path(path));
                }
                _ => {}
            }
        }
    }
    songs.sort_by_key(|s| (s.artist.to_lowercase(), s.title.to_lowercase()));
    songs
}

/// The music folder: the configured one, else XDG Music.
pub fn music_dir() -> PathBuf {
    let configured = kairo_config::Config::load().unwrap_or_default().notch.music_dir;
    if !configured.is_empty() {
        return PathBuf::from(configured);
    }
    glib::user_special_dir(glib::UserDirectory::Music).unwrap_or_else(|| glib::home_dir().join("Music"))
}

pub struct Player {
    /// A new stream per song: GTK's MediaFile, handed a second file, can
    /// keep the first one's state and never start.
    media: RefCell<gtk::MediaFile>,
    queue: RefCell<Vec<Song>>,
    index: Cell<usize>,
    repeat: Cell<bool>,
    shuffle: Cell<bool>,
    /// Songs played before, for Previous while shuffling.
    history: RefCell<Vec<usize>>,
    /// Keeps the process running while music plays.
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    app: adw::Application,
    /// Panels showing the player, to redraw on changes.
    listeners: RefCell<Vec<Box<dyn Fn()>>>,
}

thread_local! {
    static PLAYER: RefCell<Option<std::rc::Rc<Player>>> = const { RefCell::new(None) };
}

/// What MPRIS reads, kept apart from GTK (it's read on the D-Bus thread).
#[derive(Default, Clone)]
struct Now {
    playing: bool,
    has_song: bool,
    title: String,
    artist: String,
    length_us: i64,
    position_us: i64,
    track: u64,
    repeat: bool,
    shuffle: bool,
}

fn now() -> &'static Arc<Mutex<Now>> {
    static NOW: OnceLock<Arc<Mutex<Now>>> = OnceLock::new();
    NOW.get_or_init(Default::default)
}

pub fn get(app: &adw::Application) -> std::rc::Rc<Player> {
    PLAYER.with_borrow_mut(|p| {
        p.get_or_insert_with(|| {
            let config = kairo_config::Config::load().unwrap_or_default().notch;
            serve_mpris();
            std::rc::Rc::new(Player {
                media: RefCell::new(gtk::MediaFile::new()),
                queue: RefCell::new(Vec::new()),
                index: Cell::new(0),
                repeat: Cell::new(config.repeat && !config.shuffle),
                shuffle: Cell::new(config.shuffle),
                history: RefCell::new(Vec::new()),
                hold: RefCell::new(None),
                app: app.clone(),
                listeners: RefCell::new(Vec::new()),
            })
        })
        .clone()
    })
}

/// Runs `f` with the player if `media` is still its stream: an old
/// song's stream can still send a late signal.
fn for_current(media: &gtk::MediaFile, f: impl FnOnce(&Player)) {
    if let Some(p) = PLAYER.with_borrow(Clone::clone) {
        if *p.media.borrow() == *media {
            f(&p);
        }
    }
}

/// A stream for `path`, wired to the player.
fn stream(path: &Path, repeat: bool) -> gtk::MediaFile {
    let media = gtk::MediaFile::for_file(&gio::File::for_path(path));
    media.set_loop(repeat);
    media.connect_ended_notify(|media| {
        if media.is_ended() {
            for_current(media, |p| p.step(1));
        }
    });
    media.connect_playing_notify(|media| for_current(media, Player::changed));
    media.connect_duration_notify(|media| for_current(media, Player::changed));
    // Position is read on the D-Bus thread: keep its copy current.
    media.connect_timestamp_notify(|media| {
        for_current(media, |_| now().lock().unwrap_or_else(|e| e.into_inner()).position_us = media.timestamp());
    });
    media
}

/// Runs a command from MPRIS (or the media keys) on the GTK thread.
fn command(f: impl FnOnce(&Player) + Send + 'static) {
    glib::MainContext::default().invoke(move || {
        if let Some(p) = PLAYER.with_borrow(Clone::clone) {
            f(&p);
        }
    });
}

impl Player {
    fn media(&self) -> gtk::MediaFile {
        self.media.borrow().clone()
    }

    pub fn current(&self) -> Option<Song> {
        self.queue.borrow().get(self.index.get()).cloned()
    }

    pub fn listen(&self, f: impl Fn() + 'static) {
        self.listeners.borrow_mut().push(Box::new(f));
    }

    /// Plays `queue` from `index`.
    pub fn play_queue(&self, queue: Vec<Song>, index: usize) {
        self.queue.replace(queue);
        self.history.borrow_mut().clear();
        self.play_at(index);
    }

    fn play_at(&self, index: usize) {
        let Some(song) = self.queue.borrow().get(index).cloned() else { return };
        self.index.set(index);
        let old = self.media.replace(stream(&song.path, self.repeat.get()));
        old.pause();
        self.media().play();
        let mut n = now().lock().unwrap_or_else(|e| e.into_inner());
        n.track += 1;
        n.position_us = 0;
        drop(n);
        self.changed();
    }

    pub fn toggle(&self) {
        if self.current().is_none() {
            return;
        }
        let media = self.media();
        if media.is_playing() { media.pause() } else { media.play() }
    }

    pub fn play(&self) {
        if self.current().is_some() {
            self.media().play();
        }
    }

    pub fn pause(&self) {
        self.media().pause();
    }

    /// Next (1) or previous (-1) song, going round; shuffled, a random
    /// next one, and back through the ones played.
    pub fn step(&self, by: isize) {
        let len = self.queue.borrow().len();
        if len == 0 {
            return;
        }
        let current = self.index.get();
        if by < 0 {
            // Previous restarts the song if it's been playing a while.
            if self.media().timestamp() > 3_000_000 {
                self.media().seek(0);
                return;
            }
            let back = if self.shuffle.get() { self.history.borrow_mut().pop() } else { None };
            self.play_at(back.unwrap_or_else(|| (current + len - 1) % len));
            return;
        }
        let next = if self.shuffle.get() && len > 1 {
            // Any other song, equally likely.
            let pick = glib::random_int_range(0, len as i32 - 1) as usize;
            if pick >= current { pick + 1 } else { pick }
        } else {
            (current + 1) % len
        };
        self.history.borrow_mut().push(current);
        self.play_at(next);
    }

    pub fn repeat(&self) -> bool {
        self.repeat.get()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle.get()
    }

    /// Repeat plays the song over and over. It and shuffle pull opposite
    /// ways, so turning one on turns the other off. Saved for next time.
    pub fn set_repeat(&self, on: bool) {
        self.repeat.set(on);
        self.media().set_loop(on);
        if on {
            self.shuffle.set(false);
        }
        self.save_modes();
    }

    pub fn set_shuffle(&self, on: bool) {
        self.shuffle.set(on);
        self.history.borrow_mut().clear();
        if on {
            self.repeat.set(false);
            self.media().set_loop(false);
        }
        self.save_modes();
    }

    fn save_modes(&self) {
        let (repeat, shuffle) = (self.repeat.get(), self.shuffle.get());
        crate::shell::change_config(|c| {
            c.notch.repeat = repeat;
            c.notch.shuffle = shuffle;
        });
        self.changed();
    }

    /// Jumps to `position_us` in the song.
    fn seek_to(&self, position_us: i64) {
        let media = self.media();
        if self.current().is_none() || !media.is_seekable() {
            return;
        }
        media.seek(position_us.clamp(0, self.length()));
    }

    /// The song's length: GTK's, else the file's headers'.
    fn length(&self) -> i64 {
        let gtk = self.media().duration();
        if gtk > 0 { gtk } else { self.current().map_or(0, |s| s.length_us) }
    }

    fn position(&self) -> i64 {
        self.media().timestamp()
    }

    pub fn stop(&self) {
        let media = self.media();
        media.pause();
        media.seek(0);
    }

    fn changed(&self) {
        let media = self.media();
        let playing = media.is_playing();
        if playing && self.hold.borrow().is_none() {
            self.hold.replace(Some(self.app.hold()));
        } else if !playing {
            self.hold.take();
        }
        {
            let song = self.current();
            let mut n = now().lock().unwrap_or_else(|e| e.into_inner());
            n.playing = playing;
            n.has_song = song.is_some();
            n.title = song.as_ref().map(|s| s.title.clone()).unwrap_or_default();
            n.artist = song.map(|s| s.artist).unwrap_or_default();
            n.length_us = self.length();
            n.position_us = media.timestamp();
            n.repeat = self.repeat.get();
            n.shuffle = self.shuffle.get();
        }
        announce();
        for f in self.listeners.borrow().iter() {
            f();
        }
    }
}

// ----- MPRIS -----

struct Root;

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> String {
        "Kairo".to_owned()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        kairo_core::APP_ID.to_owned()
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["file".to_owned()]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct MprisPlayer;

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl MprisPlayer {
    fn play(&self) {
        command(Player::play);
    }
    fn pause(&self) {
        command(Player::pause);
    }
    fn play_pause(&self) {
        command(Player::toggle);
    }
    fn stop(&self) {
        command(Player::stop);
    }
    fn next(&self) {
        command(|p| p.step(1));
    }
    fn previous(&self) {
        command(|p| p.step(-1));
    }
    fn seek(&self, offset: i64) {
        command(move |p| p.seek_to(p.position() + offset));
    }
    /// Ignored unless `track` is the song playing, as MPRIS asks.
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        let current = format!("/dev/kairo/Kairo/track/{}", now().lock().unwrap_or_else(|e| e.into_inner()).track);
        if track.as_str() == current {
            command(move |p| p.seek_to(position));
        }
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        let n = now().lock().unwrap_or_else(|e| e.into_inner());
        match (n.has_song, n.playing) {
            (false, _) => "Stopped",
            (true, true) => "Playing",
            (true, false) => "Paused",
        }
        .to_owned()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let n = now().lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut meta = HashMap::new();
        if !n.has_song {
            return meta;
        }
        let track = format!("/dev/kairo/Kairo/track/{}", n.track);
        let entries: [(&str, Value); 4] = [
            ("mpris:trackid", ObjectPath::try_from(track).map(Value::from).unwrap_or_else(|_| Value::from(""))),
            ("xesam:title", Value::from(n.title)),
            ("xesam:artist", Value::from(vec![n.artist])),
            ("mpris:length", Value::from(n.length_us)),
        ];
        for (key, value) in entries {
            if let Ok(owned) = value.try_to_owned() {
                meta.insert(key.to_owned(), owned);
            }
        }
        meta
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        now().lock().unwrap_or_else(|e| e.into_inner()).position_us
    }
    #[zbus(property)]
    fn loop_status(&self) -> String {
        if now().lock().unwrap_or_else(|e| e.into_inner()).repeat { "Track" } else { "None" }.to_owned()
    }
    #[zbus(property)]
    fn set_loop_status(&self, status: String) {
        command(move |p| p.set_repeat(status == "Track"));
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        now().lock().unwrap_or_else(|e| e.into_inner()).shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, on: bool) {
        command(move |p| p.set_shuffle(on));
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

fn connection() -> &'static OnceLock<zbus::Connection> {
    static CONN: OnceLock<zbus::Connection> = OnceLock::new();
    &CONN
}

fn serve_mpris() {
    glib::spawn_future_local(async {
        let conn = crate::daemon::run_async(async {
            zbus::connection::Builder::session()?
                .name(mpris_name())?
                .serve_at(MPRIS_PATH, Root)?
                .serve_at(MPRIS_PATH, MprisPlayer)?
                .build()
                .await
        })
        .await;
        match conn {
            Some(Ok(conn)) => {
                let _ = connection().set(conn);
                announce();
            }
            Some(Err(e)) => eprintln!("kairo: music controls (MPRIS): {e}"),
            None => {}
        }
    });
}

/// Tells MPRIS listeners (the Notch, GNOME) what changed.
fn announce() {
    let Some(conn) = connection().get().cloned() else { return };
    glib::spawn_future_local(async move {
        crate::daemon::run_async(async move {
            let iface = conn.object_server().interface::<_, MprisPlayer>(MPRIS_PATH).await?;
            let emitter = iface.signal_emitter();
            let player = iface.get().await;
            player.playback_status_changed(emitter).await?;
            player.metadata_changed(emitter).await?;
            player.loop_status_changed(emitter).await?;
            player.shuffle_changed(emitter).await?;
            zbus::Result::Ok(())
        })
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_songs_and_names_them() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Queen/.cache")).unwrap();
        for f in ["Queen/Bohemian Rhapsody.mp3", "Live Mix - DJ.flac", "notes.txt", "Queen/.cache/x.mp3"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        // Untagged: the name is the title, the folder the artist.
        let songs = library(dir.path());
        let root = dir.path().file_name().unwrap().to_string_lossy().into_owned();
        let names: Vec<(&str, &str)> = songs.iter().map(|s| (s.artist.as_str(), s.title.as_str())).collect();
        let mut want = vec![(root.as_str(), "Live Mix - DJ"), ("Queen", "Bohemian Rhapsody")];
        want.sort_by_key(|(a, t)| (a.to_lowercase(), t.to_lowercase()));
        assert_eq!(names, want);
    }
}
