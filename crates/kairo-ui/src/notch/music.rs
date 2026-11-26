//! Music: controls for whatever is playing (any MPRIS player: Spotify,
//! browsers, Rhythmbox, Kairo's own), and Kairo's player for the songs in
//! the Music folder.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use super::player::{self, Song};

const PREFIX: &str = "org.mpris.MediaPlayer2.";

thread_local! {
    /// The player last picked, kept for when the panel opens again.
    static CHOSEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct NowPlaying {
    card: gtk::Box,
    empty: gtk::Box,
    art: gtk::Image,
    title: gtk::Label,
    artist: gtk::Label,
    source: gtk::Label,
    toggle: gtk::Button,
    progress: gtk::Scale,
    /// The shown song's length and id, for seeking.
    length: Cell<i64>,
    track: RefCell<Option<String>>,
    /// Until when a seek of the user's holds the bar still.
    seeking: Cell<Option<std::time::Instant>>,
    elapsed: gtk::Label,
    remaining: gtk::Label,
    times: gtk::Box,
    switch: gtk::Button,
    players: RefCell<Vec<gio::DBusProxy>>,
    /// Which player is shown, by bus name, if the user picked one.
    chosen: RefCell<Option<String>>,
    art_url: RefCell<String>,
}

pub fn page(app: &adw::Application) -> gtk::Widget {
    let (page, left, right) = super::columns(300);
    let now = now_playing();
    left.append(&now.empty);
    left.append(&now.card);
    // A song picked here is what the card should show and control, even
    // with another app playing too.
    let n = now.clone();
    right.append(&my_music(app, Rc::new(move || {
        n.choose(Some(player::mpris_name().to_owned()));
        // Its controls may have only just appeared on the bus.
        let n = n.clone();
        glib::spawn_future_local(async move { n.find_players().await });
    })));

    let n = now.clone();
    super::every(&page, Duration::from_secs(1), move || n.refresh());
    let n = now.clone();
    super::every(&page, Duration::from_secs(3), move || {
        let n = n.clone();
        glib::spawn_future_local(async move { n.find_players().await });
    });
    page.upcast()
}

fn time(micros: i64) -> String {
    let secs = micros.max(0) / 1_000_000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn now_playing() -> Rc<NowPlaying> {
    let art = gtk::Image::builder().icon_name("kairo-music").pixel_size(76).css_classes(["notch-art"]).build();
    let title = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-heading"]).build();
    let artist = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-muted"]).build();
    let source = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "notch-muted"]).build();
    let switch = gtk::Button::builder()
        .icon_name("view-more-horizontal-symbolic")
        .tooltip_text("Show another player")
        .halign(gtk::Align::Start)
        .css_classes(["notch-icon-button", "small"])
        .build();
    let from = gtk::Box::builder().spacing(4).build();
    from.append(&source);
    from.append(&switch);
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
    text.append(&title);
    text.append(&artist);
    text.append(&from);
    let top = gtk::Box::builder().spacing(14).build();
    top.append(&art);
    top.append(&text);

    let progress = gtk::Scale::builder()
        .adjustment(&gtk::Adjustment::new(0.0, 0.0, 1.0, 0.01, 0.05, 0.0))
        .draw_value(false)
        .css_classes(["notch-progress"])
        .build();
    let elapsed = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["caption", "notch-muted", "numeric"]).build();
    let remaining = gtk::Label::builder().xalign(1.0).css_classes(["caption", "notch-muted", "numeric"]).build();
    let times = gtk::Box::builder().build();
    times.append(&elapsed);
    times.append(&remaining);

    let previous = super::round("media-skip-backward-symbolic", "Previous", false);
    let toggle = super::round("media-playback-start-symbolic", "Play", true);
    let next = super::round("media-skip-forward-symbolic", "Next", false);
    let controls = gtk::Box::builder().spacing(16).halign(gtk::Align::Center).margin_top(4).build();
    for b in [&previous, &toggle, &next] {
        controls.append(b);
    }
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).valign(gtk::Align::Center).vexpand(true).visible(false).build();
    card.append(&top);
    card.append(&progress);
    card.append(&times);
    card.append(&controls);
    let empty = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).valign(gtk::Align::Center).vexpand(true).build();
    empty.append(&gtk::Image::builder().icon_name("kairo-music-muted").pixel_size(40).build());
    empty.append(&gtk::Label::builder().label("Nothing playing").css_classes(["notch-heading"]).build());
    empty.append(
        &gtk::Label::builder()
            .label("Play music in any app, or pick a song from your library.")
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["notch-muted"])
            .build(),
    );

    let now = Rc::new(NowPlaying {
        card,
        empty,
        art,
        title,
        artist,
        source,
        toggle: toggle.clone(),
        progress: progress.clone(),
        length: Cell::new(0),
        track: RefCell::new(None),
        seeking: Cell::new(None),
        elapsed,
        remaining,
        times,
        switch: switch.clone(),
        players: RefCell::new(Vec::new()),
        chosen: RefCell::new(CHOSEN.with_borrow(Clone::clone)),
        art_url: RefCell::new(String::new()),
    });
    for (button, method) in [(&previous, "Previous"), (&toggle, "PlayPause"), (&next, "Next")] {
        let n = now.clone();
        button.connect_clicked(move |_| {
            if let Some(p) = n.shown() {
                p.call(method, None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, |_| {});
            }
        });
    }
    let n = now.clone();
    progress.connect_change_value(move |_, _, value| {
        n.seek(value.clamp(0.0, 1.0));
        glib::Propagation::Proceed
    });
    let n = now.clone();
    switch.connect_clicked(move |_| {
        let players = n.players.borrow();
        let current = n.shown().and_then(|p| p.name());
        let i = players.iter().position(|p| p.name() == current).map_or(0, |i| (i + 1) % players.len().max(1));
        let next = players.get(i).and_then(|p| p.name()).map(String::from);
        drop(players);
        n.choose(next);
    });
    let n = now.clone();
    glib::spawn_future_local(async move { n.find_players().await });
    now
}

fn status(proxy: &gio::DBusProxy) -> String {
    proxy.cached_property("PlaybackStatus").and_then(|v| v.get::<String>()).unwrap_or_default()
}

/// A metadata entry, unwrapped from its variant.
fn meta(proxy: &gio::DBusProxy, key: &str) -> Option<glib::Variant> {
    let metadata = proxy.cached_property("Metadata")?;
    glib::VariantDict::new(Some(&metadata)).lookup_value(key, None).map(|v| if v.is::<glib::Variant>() { v.as_variant().unwrap_or(v) } else { v })
}

impl NowPlaying {
    async fn find_players(self: &Rc<Self>) {
        let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return };
        let Ok(reply) = bus
            .call_future(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "ListNames",
                None,
                None,
                gio::DBusCallFlags::NONE,
                2000,
            )
            .await
        else {
            return;
        };
        let names: Vec<String> = reply.child_value(0).get().unwrap_or_default();
        let names: Vec<String> = names.into_iter().filter(|n| n.starts_with(PREFIX)).collect();
        let known: Vec<String> = self.players.borrow().iter().filter_map(|p| p.name().map(String::from)).collect();
        if names == known {
            return;
        }
        let mut players = Vec::new();
        for name in names {
            let proxy = gio::DBusProxy::for_bus_future(
                gio::BusType::Session,
                gio::DBusProxyFlags::GET_INVALIDATED_PROPERTIES,
                None,
                &name,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            )
            .await;
            if let Ok(proxy) = proxy {
                let weak = Rc::downgrade(self);
                proxy.connect_local("g-properties-changed", false, move |_| {
                    if let Some(n) = weak.upgrade() {
                        n.refresh();
                    }
                    None
                });
                players.push(proxy);
            }
        }
        self.players.replace(players);
        self.refresh();
    }

    /// The player to show: the chosen one, else one that's playing, else
    /// the first.
    fn shown(&self) -> Option<gio::DBusProxy> {
        let players = self.players.borrow();
        let chosen = self.chosen.borrow();
        players
            .iter()
            .find(|p| p.name().as_deref() == chosen.as_deref())
            .or_else(|| players.iter().find(|p| status(p) == "Playing"))
            .or_else(|| players.iter().find(|p| meta(p, "xesam:title").is_some()))
            .cloned()
    }

    fn refresh(self: &Rc<Self>) {
        let shown = self.shown();
        self.card.set_visible(shown.is_some());
        self.empty.set_visible(shown.is_none());
        self.switch.set_visible(self.players.borrow().len() > 1);
        let Some(p) = shown else { return };
        // Without a title, the file's name beats "Unknown".
        let title = meta(&p, "xesam:title")
            .and_then(|v| v.get::<String>())
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                let url = meta(&p, "xesam:url").and_then(|v| v.get::<String>())?;
                let name = gio::File::for_uri(&url).basename()?;
                Some(name.file_stem().unwrap_or(name.as_os_str()).to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Unknown".to_owned());
        let artists: Vec<String> = meta(&p, "xesam:artist").and_then(|v| v.get()).unwrap_or_default();
        self.title.set_label(&title);
        self.artist.set_label(&artists.join(", "));
        let app = p.name().map(|n| n.trim_start_matches(PREFIX).split('.').next().unwrap_or("").to_owned()).unwrap_or_default();
        let app = if app == "kairo" { "Kairo".to_owned() } else { capitalise(&app) };
        self.source.set_label(&app);
        let playing = status(&p) == "Playing";
        self.toggle.set_icon_name(if playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
        self.toggle.set_tooltip_text(Some(if playing { "Pause" } else { "Play" }));

        let url = meta(&p, "mpris:artUrl").and_then(|v| v.get::<String>()).unwrap_or_default();
        if *self.art_url.borrow() != url {
            self.art_url.replace(url.clone());
            self.art.set_icon_name(Some("kairo-music"));
            if !url.is_empty() {
                let art = self.art.clone();
                glib::spawn_future_local(async move {
                    if let Ok((bytes, _)) = gio::File::for_uri(&url).load_bytes_future().await {
                        if let Ok(texture) = gdk::Texture::from_bytes(&bytes) {
                            art.set_paintable(Some(&texture));
                        }
                    }
                });
            }
        }

        // Position isn't announced as it changes; ask.
        let length = meta(&p, "mpris:length").and_then(|v| v.get::<i64>().or_else(|| v.get::<u64>().map(|u| u as i64))).unwrap_or(0);
        self.length.set(length);
        self.track.replace(meta(&p, "mpris:trackid").and_then(|v| v.str().map(String::from).or_else(|| v.get::<glib::variant::ObjectPath>().map(|o| o.as_str().to_owned()))));
        let (progress, elapsed, remaining) = (self.progress.clone(), self.elapsed.clone(), self.remaining.clone());
        progress.set_visible(length > 0);
        self.times.set_visible(length > 0);
        // While a drag's seek lands, the old position would yank the bar back.
        if self.seeking.get().is_some_and(|until| std::time::Instant::now() < until) {
            return;
        }
        if length > 0 {
            if let Some(name) = p.name() {
                let conn = p.connection();
                glib::spawn_future_local(async move {
                    let reply = conn
                        .call_future(
                            Some(&name),
                            "/org/mpris/MediaPlayer2",
                            "org.freedesktop.DBus.Properties",
                            "Get",
                            Some(&("org.mpris.MediaPlayer2.Player", "Position").to_variant()),
                            None,
                            gio::DBusCallFlags::NONE,
                            1000,
                        )
                        .await;
                    let position = reply.ok().and_then(|r| r.child_value(0).as_variant()).and_then(|v| v.get::<i64>()).unwrap_or(0);
                    progress.set_value((position as f64 / length as f64).clamp(0.0, 1.0));
                    elapsed.set_label(&time(position));
                    remaining.set_label(&format!("-{}", time(length - position)));
                });
            }
        }
    }
}

impl NowPlaying {
    fn choose(self: &Rc<Self>, name: Option<String>) {
        CHOSEN.set(name.clone());
        self.chosen.replace(name);
        self.refresh();
    }

    /// Moves the shown player to `fraction` of the song: SetPosition when
    /// it names its track, else a relative Seek.
    fn seek(&self, fraction: f64) {
        let (Some(p), length) = (self.shown(), self.length.get()) else { return };
        if length <= 0 {
            return;
        }
        let target = (fraction * length as f64) as i64;
        self.seeking.set(Some(std::time::Instant::now() + Duration::from_millis(1200)));
        self.elapsed.set_label(&time(target));
        self.remaining.set_label(&format!("-{}", time(length - target)));
        let track = self.track.borrow().clone().and_then(|t| glib::variant::ObjectPath::try_from(t).ok());
        let Some(name) = p.name() else { return };
        let conn = p.connection();
        glib::spawn_future_local(async move {
            let (method, args) = match track {
                Some(track) => ("SetPosition", (track, target).to_variant()),
                None => {
                    // Seek is relative: ask where it is now.
                    let reply = conn
                        .call_future(
                            Some(&name),
                            "/org/mpris/MediaPlayer2",
                            "org.freedesktop.DBus.Properties",
                            "Get",
                            Some(&("org.mpris.MediaPlayer2.Player", "Position").to_variant()),
                            None,
                            gio::DBusCallFlags::NONE,
                            1000,
                        )
                        .await;
                    let position = reply.ok().and_then(|r| r.child_value(0).as_variant()).and_then(|v| v.get::<i64>()).unwrap_or(0);
                    ("Seek", (target - position,).to_variant())
                }
            };
            let result = conn
                .call_future(Some(&name), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player", method, Some(&args), None, gio::DBusCallFlags::NONE, 2000)
                .await;
            if let Err(e) = result {
                eprintln!("kairo: seeking {name}: {e}");
            }
        });
    }
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The songs in the Music folder, searchable; a click plays from there on.
/// Read in the background: tags take a moment in a big library.
fn my_music(app: &adw::Application, on_play: Rc<dyn Fn()>) -> gtk::Box {
    let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).vexpand(true).build();
    load_music(&section, app, on_play);
    section
}

/// Fills `section` with the songs in the music folder (again, after the
/// folder changes).
fn load_music(section: &gtk::Box, app: &adw::Application, on_play: Rc<dyn Fn()>) {
    while let Some(child) = section.first_child() {
        section.remove(&child);
    }
    section.append(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Center).valign(gtk::Align::Center).vexpand(true).build());
    let (s, app) = (section.clone(), app.clone());
    glib::spawn_future_local(async move {
        let dir = player::music_dir();
        let d = dir.clone();
        let songs = gio::spawn_blocking(move || player::library(&d)).await.unwrap_or_default();
        while let Some(child) = s.first_child() {
            s.remove(&child);
        }
        fill_music(&s, &app, dir, songs, on_play);
    });
}

/// The library's header: the folder (a click picks another), how many
/// songs, shuffle and repeat.
fn music_header(section: &gtk::Box, app: &adw::Application, dir: &std::path::Path, count: usize, on_play: &Rc<dyn Fn()>) -> gtk::Box {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string());
    let folder = gtk::Button::builder().tooltip_text(format!("Playing from {}. Choose another folder", dir.display())).css_classes(["notch-folder"]).build();
    let label = gtk::Box::builder().spacing(6).build();
    label.append(&gtk::Image::builder().icon_name("kairo-folder-open").pixel_size(16).build());
    label.append(&gtk::Label::builder().label(&name).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(14).css_classes(["notch-row-title"]).build());
    folder.set_child(Some(&label));
    let count = gtk::Label::builder()
        .label(format!("{count} song{}", if count == 1 { "" } else { "s" }))
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["notch-muted", "caption"])
        .build();

    let player = player::get(app);
    let shuffle = gtk::ToggleButton::builder()
        .icon_name("media-playlist-shuffle-symbolic")
        .tooltip_text("Shuffle: play this folder's songs in random order")
        .active(player.shuffle())
        .css_classes(["notch-icon-button"])
        .build();
    let repeat = gtk::ToggleButton::builder()
        .icon_name("media-playlist-repeat-song-symbolic")
        .tooltip_text("Repeat: play the same song again and again")
        .active(player.repeat())
        .css_classes(["notch-icon-button"])
        .build();
    let p = player.clone();
    shuffle.connect_toggled(move |b| {
        if b.is_active() != p.shuffle() {
            p.set_shuffle(b.is_active());
        }
    });
    let p = player.clone();
    repeat.connect_toggled(move |b| {
        if b.is_active() != p.repeat() {
            p.set_repeat(b.is_active());
        }
    });
    // Kept in step when changed elsewhere (GNOME's controls, MPRIS).
    let (s, r, p) = (shuffle.downgrade(), repeat.downgrade(), player.clone());
    player.listen(move || {
        if let (Some(s), Some(r)) = (s.upgrade(), r.upgrade()) {
            s.set_active(p.shuffle());
            r.set_active(p.repeat());
        }
    });

    let (section, app, on_play) = (section.clone(), app.clone(), on_play.clone());
    folder.connect_clicked(move |button| {
        let dialog = gtk::FileDialog::builder().title("Choose a Music Folder").modal(true).build();
        dialog.set_initial_folder(Some(&gio::File::for_path(player::music_dir())));
        let window = button.root().and_downcast::<gtk::Window>();
        super::set_choosing(true);
        let (section, app, on_play, parent) = (section.clone(), app.clone(), on_play.clone(), window.clone());
        dialog.select_folder(parent.as_ref(), gio::Cancellable::NONE, move |result| {
            super::set_choosing(false);
            if let Some(w) = &window {
                w.present();
            }
            if let Some(path) = result.ok().and_then(|f| f.path()) {
                crate::shell::change_config(|c| c.notch.music_dir = path.display().to_string());
                load_music(&section, &app, on_play.clone());
            }
        });
    });

    let header = gtk::Box::builder().spacing(4).build();
    header.append(&folder);
    header.append(&count);
    header.append(&shuffle);
    header.append(&repeat);
    header
}

fn fill_music(section: &gtk::Box, app: &adw::Application, dir: std::path::PathBuf, songs: Vec<Song>, on_play: Rc<dyn Fn()>) {
    let songs = Rc::new(songs);
    section.append(&music_header(section, app, &dir, songs.len(), &on_play));
    if songs.is_empty() {
        section.append(
            &gtk::Label::builder()
                .label(format!("No songs in {}. Pick another folder above, or add MP3, FLAC, OGG, Opus, M4A or WAV files here.", dir.display()))
                .wrap(true)
                .xalign(0.0)
                .css_classes(["notch-muted"])
                .build(),
        );
        return;
    }
    let search = gtk::SearchEntry::builder().placeholder_text("Search songs or artists").css_classes(["notch-search"]).build();
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["notch-list"]).build();
    section.append(&search);
    section.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());

    let player = player::get(app);
    let shown: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let playing_marks: Rc<RefCell<Vec<(gtk::Image, std::path::PathBuf)>>> = Rc::new(RefCell::new(Vec::new()));
    let fill = {
        let (songs, list, shown, marks, player) = (songs.clone(), list.clone(), shown.clone(), playing_marks.clone(), player.clone());
        move |query: &str| {
            list.remove_all();
            marks.borrow_mut().clear();
            let query = query.to_lowercase();
            let matches: Vec<usize> = songs
                .iter()
                .enumerate()
                .filter(|(_, s)| query.is_empty() || s.title.to_lowercase().contains(&query) || s.artist.to_lowercase().contains(&query))
                .map(|(i, _)| i)
                .take(200)
                .collect();
            let current = player.current().map(|s| s.path);
            for &i in &matches {
                list.append(&song_row(&songs[i], current.as_ref() == Some(&songs[i].path), &marks));
            }
            shown.replace(matches);
        }
    };
    fill("");
    let f = fill.clone();
    search.connect_search_changed(move |s| f(&s.text()));
    let (s, sh, p) = (songs.clone(), shown.clone(), player.clone());
    list.connect_row_activated(move |_, row| {
        let shown = sh.borrow();
        let Some(&first) = shown.get(row.index().max(0) as usize) else { return };
        // The queue is the visible list, from the song clicked.
        let queue: Vec<Song> = shown.iter().map(|&i| s[i].clone()).collect();
        let start = shown.iter().position(|&i| i == first).unwrap_or(0);
        p.play_queue(queue, start);
        on_play();
    });
    // Mark the song playing as it changes.
    let marks = playing_marks.clone();
    let alive = Rc::new(Cell::new(true));
    let a = alive.clone();
    list.connect_destroy(move |_| a.set(false));
    let p = player.clone();
    player.listen(move || {
        if !alive.get() {
            return;
        }
        let current = p.current().map(|s| s.path);
        for (icon, path) in marks.borrow().iter() {
            icon.set_opacity(if current.as_ref() == Some(path) { 1.0 } else { 0.0 });
        }
    });
}

fn song_row(song: &Song, current: bool, marks: &Rc<RefCell<Vec<(gtk::Image, std::path::PathBuf)>>>) -> gtk::ListBoxRow {
    let mark = gtk::Image::builder().icon_name("kairo-music").pixel_size(16).opacity(if current { 1.0 } else { 0.0 }).build();
    marks.borrow_mut().push((mark.clone(), song.path.clone()));
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    text.append(&gtk::Label::builder().label(&song.title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build());
    text.append(&gtk::Label::builder().label(&song.artist).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "notch-muted"]).build());
    let row = gtk::Box::builder().spacing(10).build();
    row.append(&mark);
    row.append(&text);
    gtk::ListBoxRow::builder().child(&row).activatable(true).build()
}
