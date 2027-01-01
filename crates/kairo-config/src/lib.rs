//! User configuration, stored as TOML at `$XDG_CONFIG_HOME/kairo/config.toml`.
//!
//! Every field has a default, so a missing or partial file is always valid.

pub mod zones;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub use kairo_color::Format as ColorFormat;
use kairo_core::UtilityId;
use serde::{Deserialize, Serialize};
use zones::WindowZonesConfig;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("could not determine the user's config directory")]
    NoConfigDir,
    #[error("failed to read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("failed to write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Serialize(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    #[serde(deserialize_with = "deserialize_utilities")]
    pub utilities: BTreeMap<UtilityId, UtilityConfig>,
    #[serde(rename = "text-extractor")]
    pub text_extractor: TextExtractorConfig,
    #[serde(rename = "color-picker")]
    pub color_picker: ColorPickerConfig,
    #[serde(rename = "emoji-picker")]
    pub emoji_picker: EmojiPickerConfig,
    pub clipboard: ClipboardConfig,
    #[serde(rename = "paste-feedback")]
    pub paste_feedback: PasteFeedbackConfig,
    pub draw: DrawConfig,
    #[serde(rename = "screen-time")]
    pub screen_time: ScreenTimeConfig,
    #[serde(rename = "idle-screen")]
    pub idle_screen: IdleScreenConfig,
    pub notch: NotchConfig,
    #[serde(rename = "voice-typing")]
    pub voice_typing: VoiceTypingConfig,
    #[serde(rename = "closing-effect")]
    pub closing_effect: ClosingEffectConfig,
    pub cat: CatConfig,
    #[serde(rename = "always-on-top")]
    pub always_on_top: AlwaysOnTopConfig,
    #[serde(rename = "window-zones")]
    pub window_zones: WindowZonesConfig,
    #[serde(rename = "magic-lamp")]
    pub magic_lamp: MagicLampConfig,
    #[serde(rename = "desktop-cube")]
    pub desktop_cube: DesktopCubeConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatConfig {
    /// Which of the cats lives on the desktop: one of `CatConfig::CHARACTERS`' ids.
    pub character: String,
    /// `small`, `medium` or `large`.
    pub size: String,
    /// Purrs when petted and meows hello.
    pub sounds: bool,
    /// Walks on window tops as well as the floor.
    pub roam_windows: bool,
    /// Greets you the first time it sees you each day.
    pub greeting: bool,
    /// Speech bubbles.
    pub dialogue: bool,
    /// Wanders, naps and plays on its own; off, it only reacts.
    pub random_behaviour: bool,
    /// Stays put and only plays calm animations.
    pub reduced_motion: bool,
    /// Reacts to the battery, CPU load, temperature and the internet.
    pub system_reactions: bool,
    /// Mochi asks for attention after this many minutes without any.
    pub attention_minutes: u32,
}

impl CatConfig {
    /// Every character: its id, name and title.
    pub const CHARACTERS: [(&'static str, &'static str, &'static str); 4] = [
        ("madhav", "Madhav", "The Wise Companion"),
        ("chiku", "Chiku", "The Chaos Machine"),
        ("professor", "Professor Whiskers", "The Lazy Intellectual"),
        ("mochi", "Mochi", "The Drama Queen"),
    ];
    /// Every size: its id, name and how many screen pixels each of the
    /// 64-pixel sprite's pixels takes (tools/gen_cat.py's SCALES).
    pub const SIZES: [(&'static str, &'static str, u32); 3] = [("small", "Small", 1), ("medium", "Medium", 2), ("large", "Large", 3)];

    /// Mochi's love meter levels: points needed and name (as in the
    /// extension's characters.js, which unlocks reactions by them).
    pub const LOVE_LEVELS: [(u32, &'static str); 4] =
        [(0, "New Friend"), (25, "Favourite Human"), (75, "Best Friend"), (200, "Absolute Favourite")];

    /// The love meter's level name for `points`.
    pub fn love_level(points: u32) -> &'static str {
        Self::LOVE_LEVELS.iter().rev().find(|(min, _)| points >= *min).map_or("New Friend", |l| l.1)
    }

    /// The character's id, falling back to the first for anything unknown.
    pub fn character_id(&self) -> &'static str {
        Self::CHARACTERS.iter().find(|(id, ..)| *id == self.character).unwrap_or(&Self::CHARACTERS[0]).0
    }

    /// The sprite scale for `size`, Medium for anything unknown.
    pub fn scale(&self) -> u32 {
        Self::SIZES.iter().find(|(id, ..)| *id == self.size).map_or(2, |s| s.2)
    }
}

impl Default for CatConfig {
    fn default() -> Self {
        Self {
            character: "madhav".to_owned(),
            size: "medium".to_owned(),
            sounds: false,
            roam_windows: true,
            greeting: true,
            dialogue: true,
            random_behaviour: true,
            reduced_motion: false,
            system_reactions: true,
            attention_minutes: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosingEffectConfig {
    /// One of `ClosingEffectConfig::EFFECTS`' ids; the extension falls back
    /// to the first for anything else.
    pub effect: String,
    /// How long the effect plays, in milliseconds.
    pub duration_ms: u32,
}

impl ClosingEffectConfig {
    /// Every effect: its id and its name in the hub.
    pub const EFFECTS: [(&'static str, &'static str); 5] = [
        ("fire", "Fire"),
        ("dissolve", "Dissolve"),
        ("pixelate", "Pixelate"),
        ("tv", "Old TV"),
        ("glide", "Glide"),
    ];
    /// The range kairod keeps `duration_ms` in: shorter is a flicker, longer
    /// holds up the next window.
    pub const DURATIONS_MS: std::ops::RangeInclusive<u32> = 300..=2000;
}

impl Default for ClosingEffectConfig {
    fn default() -> Self {
        Self { effect: "fire".to_owned(), duration_ms: 800 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlwaysOnTopConfig {
    /// Draws a border around pinned windows.
    pub border: bool,
    /// The border's color, `#RRGGBB`.
    pub color: String,
    /// The border's thickness in pixels.
    pub thickness: u32,
}

impl AlwaysOnTopConfig {
    pub const THICKNESS: std::ops::RangeInclusive<u32> = 1..=12;

    /// The color, falling back to the default for anything that isn't
    /// `#RRGGBB`: it goes into GNOME Shell's style sheet language.
    pub fn safe_color(&self) -> String {
        let hex = self.color.strip_prefix('#').unwrap_or_default();
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) { self.color.clone() } else { Self::default().color }
    }
}

impl Default for AlwaysOnTopConfig {
    fn default() -> Self {
        Self { border: true, color: "#A78BFA".to_owned(), thickness: 3 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MagicLampConfig {
    /// How long the effect plays, in milliseconds.
    pub duration_ms: u32,
}

impl Default for MagicLampConfig {
    fn default() -> Self {
        Self { duration_ms: 500 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopCubeConfig {
    /// How long a turn takes, in milliseconds.
    pub duration_ms: u32,
    /// The Activities overview shows the cube too.
    pub overview: bool,
    /// Dragging the top bar sideways turns the cube.
    pub drag: bool,
}

impl Default for DesktopCubeConfig {
    fn default() -> Self {
        Self { duration_ms: 700, overview: true, drag: true }
    }
}

/// The range kairod keeps Magic Lamp's and Desktop Cube's `duration_ms` in.
pub const EFFECT_MS: std::ops::RangeInclusive<u32> = 200..=2000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceTypingConfig {
    /// Moonshine's `tiny` or `base`, or `tinyasr`.
    pub model: String,
    /// What you speak to `tinyasr`: a code from kairo-voice's languages.
    pub language: String,
    /// Softens background noise before the model hears it.
    pub noise_suppression: bool,
    /// Stops listening after a pause, instead of waiting for the shortcut.
    pub auto_stop: bool,
    /// Type the text into the app you were in; off just copies it.
    pub paste: bool,
}

impl Default for VoiceTypingConfig {
    fn default() -> Self {
        Self { model: "base".into(), language: "en".into(), noise_suppression: true, auto_stop: true, paste: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotchConfig {
    /// Pomodoro lengths in minutes.
    pub focus_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
    /// Focus rounds before a long break.
    pub rounds: u32,
    /// Where the music player finds songs; empty means Music.
    pub music_dir: String,
    /// Play the same song again and again.
    pub repeat: bool,
    /// Pick the next song at random from the folder.
    pub shuffle: bool,
}

impl Default for NotchConfig {
    fn default() -> Self {
        Self { focus_minutes: 25, short_break_minutes: 5, long_break_minutes: 15, rounds: 4, music_dir: String::new(), repeat: false, shuffle: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdleScreenConfig {
    /// Minutes without input before it shows.
    pub minutes: u32,
    /// `clock`, `text`, `aurora`, `bounce` or `photos`.
    pub style: String,
    /// What the `text` style shows.
    pub text: String,
    /// Where the `photos` style takes pictures from (and its folders);
    /// empty means Pictures.
    pub photos_dir: String,
}

impl Default for IdleScreenConfig {
    fn default() -> Self {
        Self {
            minutes: 5,
            style: "clock".to_owned(),
            text: "Be right back".to_owned(),
            photos_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenTimeConfig {
    /// History older than this is deleted.
    pub keep_days: u32,
    /// App ids (`org.gnome.Nautilus.desktop`) that aren't counted.
    pub ignore_apps: Vec<String>,
    /// Daily time limits: a notification once an app has had this much
    /// focus today.
    pub timers: Vec<AppTimer>,
}

impl Default for ScreenTimeConfig {
    fn default() -> Self {
        Self { keep_days: 90, ignore_apps: Vec::new(), timers: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppTimer {
    /// The app id, as Screen Time records it.
    pub app: String,
    /// Its name, for the notification (kairod can't look it up).
    pub name: String,
    pub minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawConfig {
    /// Last pen color, `#RRGGBB`; kept between uses.
    pub color: String,
    /// Last pen size: 0 thin, 1 medium, 2 thick.
    pub size: u8,
    /// Where Save puts annotated screenshots; empty means
    /// `~/Pictures/Kairo`.
    pub save_dir: String,
    /// Where the palette sits: `top`, `bottom`, `top-left`, `top-right`,
    /// `bottom-left` or `bottom-right`.
    pub palette: String,
}

impl Default for DrawConfig {
    fn default() -> Self {
        Self {
            color: "#F0506E".to_owned(),
            size: 1,
            save_dir: String::new(),
            palette: "top".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteFeedbackConfig {
    /// Animate copies at the selection.
    pub copy: bool,
    /// Animate pastes at the insertion point.
    pub paste: bool,
    pub intensity: Intensity,
    /// No feedback while one of these apps has focus. Matched
    /// case-insensitively against the app id, e.g. `org.gnome.Terminal`.
    pub ignore_apps: Vec<String>,
}

impl Default for PasteFeedbackConfig {
    fn default() -> Self {
        Self {
            copy: true,
            paste: true,
            intensity: Intensity::Subtle,
            ignore_apps: Vec::new(),
        }
    }
}

/// How visible an effect is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Intensity {
    #[default]
    Subtle,
    Normal,
    Strong,
}

impl Intensity {
    pub const ALL: [Intensity; 3] = [Intensity::Subtle, Intensity::Normal, Intensity::Strong];

    /// Opacity multiplier for the effect.
    pub fn strength(self) -> f64 {
        match self {
            Intensity::Subtle => 1.0,
            Intensity::Normal => 1.5,
            Intensity::Strong => 2.2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Intensity::Subtle => "Subtle",
            Intensity::Normal => "Normal",
            Intensity::Strong => "Strong",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Unpinned entries kept; older ones are deleted.
    pub max_entries: u32,
    /// Copies larger than this are not kept (mostly huge images).
    pub max_item_mb: u32,
    /// Paste into the focused app after picking, not just copy.
    pub paste: bool,
    /// Copies made while one of these apps has focus are not kept. Matched
    /// case-insensitively against the app id, e.g. `org.keepassxc.KeePassXC`.
    pub ignore_apps: Vec<String>,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            max_entries: 500,
            max_item_mb: 16,
            paste: true,
            // Password managers that don't mark their copies as secret.
            ignore_apps: ["keepassxc", "bitwarden", "1password", "seahorse"]
                .map(str::to_owned)
                .to_vec(),
        }
    }
}

impl ClipboardConfig {
    /// Whether copies from `app_id` should be skipped.
    pub fn ignores(&self, app_id: &str) -> bool {
        let app_id = app_id.to_lowercase();
        !app_id.is_empty()
            && self
                .ignore_apps
                .iter()
                .any(|ignored| !ignored.is_empty() && app_id.contains(&ignored.to_lowercase()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmojiPickerConfig {
    /// 0 = default yellow, 1–5 = light to dark.
    pub skin_tone: u8,
    /// Paste into the focused app after picking, not just copy.
    pub paste: bool,
}

impl Default for EmojiPickerConfig {
    fn default() -> Self {
        Self {
            skin_tone: 0,
            paste: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorPickerConfig {
    /// Format copied to the clipboard as soon as a color is picked.
    pub copy_format: ColorFormat,
    /// Show the editor (all formats, history) after picking.
    pub open_editor: bool,
}

impl Default for ColorPickerConfig {
    fn default() -> Self {
        Self {
            copy_format: ColorFormat::Hex,
            open_editor: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextExtractorConfig {
    pub copy_to_clipboard: bool,
    /// Show the recognised text for review instead of copying silently.
    pub show_result_window: bool,
    pub play_sound: bool,
}

impl Default for TextExtractorConfig {
    fn default() -> Self {
        Self {
            copy_to_clipboard: true,
            show_result_window: false,
            play_sound: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// How long the UI process stays alive after its last window closes, so the
    /// next trigger opens instantly.
    pub ui_keep_warm_secs: u64,
    /// Keeps the UI process loaded all the time (and starts it at login),
    /// so shortcuts open their tool instantly instead of starting GTK first.
    /// Idle, it costs a few MB and no CPU. `ui_keep_warm_secs` applies when off.
    pub ui_always_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UtilityConfig {
    pub enabled: bool,
    /// Accelerator in GTK syntax, e.g. `<Super><Shift>c`.
    pub shortcut: Option<String>,
}

/// Ignores unknown utility ids in `[utilities.*]` (removed/renamed
/// utilities, or ones from a newer Kairo), instead of failing the whole
/// config load.
fn deserialize_utilities<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<BTreeMap<UtilityId, UtilityConfig>, D::Error> {
    let raw: BTreeMap<String, UtilityConfig> = serde::Deserialize::deserialize(de)?;
    Ok(raw.into_iter().filter_map(|(k, v)| k.parse::<UtilityId>().ok().map(|id| (id, v))).collect())
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: General::default(),
            utilities: UtilityId::ALL
                .into_iter()
                .map(|id| (id, UtilityConfig::default_for(id)))
                .collect(),
            text_extractor: TextExtractorConfig::default(),
            color_picker: ColorPickerConfig::default(),
            emoji_picker: EmojiPickerConfig::default(),
            clipboard: ClipboardConfig::default(),
            paste_feedback: PasteFeedbackConfig::default(),
            draw: DrawConfig::default(),
            screen_time: ScreenTimeConfig::default(),
            idle_screen: IdleScreenConfig::default(),
            notch: NotchConfig::default(),
            voice_typing: VoiceTypingConfig::default(),
            closing_effect: ClosingEffectConfig::default(),
            cat: CatConfig::default(),
            always_on_top: AlwaysOnTopConfig::default(),
            window_zones: WindowZonesConfig::default(),
            magic_lamp: MagicLampConfig::default(),
            desktop_cube: DesktopCubeConfig::default(),
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            ui_keep_warm_secs: 600,
            ui_always_ready: true,
        }
    }
}

impl Default for UtilityConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            shortcut: None,
        }
    }
}

impl UtilityConfig {
    fn default_for(id: UtilityId) -> Self {
        Self {
            // A fresh install turns on only the tools you summon and dismiss:
            // the pickers, the launcher, OCR, Draw, Always On Top, Power Rename,
            // the Volume Booster and the App Manager. Everything that reaches past its
            // own window — Clipboard history, Voice Typing, the Notch, the
            // Idle Screen, the window effects, Window Zones, Screen Time — waits
            // to be asked, so nothing background or global runs uninvited. The
            // hub's "All utilities" switch turns everything on at once.
            // Shelved utilities are off.
            enabled: Self::on_by_default(id),
            shortcut: Self::default_shortcut(id).map(str::to_owned),
        }
    }

    /// The utilities a fresh install leaves on: the on-demand tools.
    fn on_by_default(id: UtilityId) -> bool {
        matches!(
            id,
            UtilityId::ColorPicker
                | UtilityId::EmojiPicker
                | UtilityId::TextExtractor
                | UtilityId::Draw
                | UtilityId::AlwaysOnTop
                | UtilityId::QuickLauncher
                | UtilityId::PowerRename
                | UtilityId::VolumeBooster
                | UtilityId::AppManager
        )
    }

    /// The shortcut a utility has until the user changes it. Background
    /// utilities have none.
    pub fn default_shortcut(id: UtilityId) -> Option<&'static str> {
        match id {
            UtilityId::ColorPicker => Some("<Super><Shift>c"),
            UtilityId::EmojiPicker => Some("<Control>period"),
            UtilityId::Clipboard => Some("<Super>v"),
            UtilityId::TextExtractor => Some("<Super><Shift>t"),
            UtilityId::PasteFeedback => None,
            UtilityId::Draw => Some("<Super><Shift>d"),
            // As in PowerToys.
            UtilityId::AlwaysOnTop => Some("<Super><Control>t"),
            // PowerToys' Super+Shift+` is GNOME's "previous window of the app".
            UtilityId::WindowZones => Some("<Super><Shift>z"),
            // Like Windows' Win+R "Run"; GNOME leaves it free.
            UtilityId::QuickLauncher => Some("<Super>r"),
            // Taken from GNOME's layout switching, which keeps its
            // Keyboard key (see kairo-ui's shortcuts::TAKEN_OVER).
            UtilityId::VoiceTyping => Some("<Super>space"),
            UtilityId::AppManager
            | UtilityId::ScreenTime
            | UtilityId::IdleScreen
            | UtilityId::ClosingEffect
            | UtilityId::Cat
            | UtilityId::MagicLamp
            | UtilityId::DesktopCube
            | UtilityId::PowerRename
            | UtilityId::Notch
            | UtilityId::VolumeBooster => None,
        }
    }
}

impl Config {
    /// Settings for `id`, falling back to defaults when the file omits it.
    /// Saved files list every utility, so a missing one was added since the
    /// file was written: it keeps the on-unless-intrusive rule existing users
    /// had, rather than the fresh-install default that turns it off.
    pub fn utility(&self, id: UtilityId) -> UtilityConfig {
        self.utilities.get(&id).cloned().unwrap_or_else(|| UtilityConfig {
            enabled: !matches!(
                id,
                UtilityId::ScreenTime
                    | UtilityId::IdleScreen
                    | UtilityId::Notch
                    | UtilityId::ClosingEffect
                    | UtilityId::Cat
                    | UtilityId::WindowZones
                    | UtilityId::MagicLamp
                    | UtilityId::DesktopCube
            ) && !id.is_shelved(),
            ..UtilityConfig::default_for(id)
        })
    }

    pub fn set_enabled(&mut self, id: UtilityId, enabled: bool) {
        self.utilities
            .entry(id)
            .or_insert_with(|| UtilityConfig::default_for(id))
            .enabled = enabled;
    }

    /// The utilities the "All utilities" switch covers: every utility the hub
    /// shows, i.e. everything but the shelved ones.
    pub fn switchable() -> impl Iterator<Item = UtilityId> {
        UtilityId::ALL.into_iter().filter(|id| !id.is_shelved())
    }

    /// Turns every switchable utility on or off at once, and reports how many
    /// are now on. One write, so the caller saves and reloads the daemon once.
    pub fn set_all_enabled(&mut self, enabled: bool) -> usize {
        let mut on = 0;
        for id in Self::switchable() {
            self.set_enabled(id, enabled);
            on += usize::from(enabled);
        }
        on
    }

    /// How many switchable utilities are on, and how many there are in total.
    pub fn enabled_count(&self) -> (usize, usize) {
        let ids: Vec<UtilityId> = Self::switchable().collect();
        let on = ids.iter().filter(|id| self.utility(**id).enabled).count();
        (on, ids.len())
    }

    /// Whether every switchable utility is on: the "All utilities" switch's
    /// position.
    pub fn all_enabled(&self) -> bool {
        let (on, total) = self.enabled_count();
        total > 0 && on == total
    }

    /// Sets the accelerator (GTK syntax) that runs `id`; `None` removes it.
    pub fn set_shortcut(&mut self, id: UtilityId, shortcut: Option<String>) {
        self.utilities
            .entry(id)
            .or_insert_with(|| UtilityConfig::default_for(id))
            .shortcut = shortcut;
    }

    pub fn default_path() -> Result<PathBuf, ConfigError> {
        directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|dirs| dirs.config_dir().join("config.toml"))
            .ok_or(ConfigError::NoConfigDir)
    }

    pub fn load() -> Result<Self, ConfigError> {
        Self::load_from(&Self::default_path()?)
    }

    /// Loads `path`, returning defaults if it does not exist.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|source| ConfigError::Parse {
                path: path.to_owned(),
                source,
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: path.to_owned(),
                source,
            }),
        }
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&Self::default_path()?)
    }

    /// Reads the file, applies `change` and writes it back. A file that
    /// doesn't parse is left alone: writing defaults over it would lose
    /// every setting (and a newer Kairo's file is valid to that Kairo).
    pub fn update(change: impl FnOnce(&mut Config)) -> Result<(), ConfigError> {
        Self::update_at(&Self::default_path()?, change)
    }

    pub fn update_at(path: &Path, change: impl FnOnce(&mut Config)) -> Result<(), ConfigError> {
        let mut config = Self::load_from(path)?;
        change(&mut config);
        config.save_to(path)
    }

    /// Writes atomically (temp file + rename) so a crash never leaves a
    /// half-written config that the daemon would fail to parse.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        write_atomic(path, &toml::to_string_pretty(self)?)
    }
}

/// Writes via temp file + rename so a crash never leaves a half-written file
/// that the daemon or UI would fail to parse.
fn write_atomic(path: &Path, text: &str) -> Result<(), ConfigError> {
    let write_err = |source| ConfigError::Write {
        path: path.to_owned(),
        source,
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(write_err)?;
    let tmp = path.with_extension("toml.tmp");
    let mut file = fs::File::create(&tmp).map_err(write_err)?;
    file.write_all(text.as_bytes()).map_err(write_err)?;
    file.sync_all().map_err(write_err)?;
    fs::rename(&tmp, path).map_err(write_err)
}

/// Recently picked colors, newest first. Stored as state in
/// `$XDG_DATA_HOME/kairo/color-history.toml`, separate from settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorHistory {
    /// `#RRGGBB` strings.
    pub colors: Vec<String>,
}

impl ColorHistory {
    pub const MAX: usize = 24;

    pub fn default_path() -> Result<PathBuf, ConfigError> {
        data_path("color-history.toml")
    }

    /// Loads history; a missing or unreadable file is just an empty history.
    pub fn load() -> Self {
        Self::default_path()
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&Self::default_path()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        write_atomic(path, &toml::to_string_pretty(self)?)
    }

    /// Moves `hex` to the front, dropping duplicates and the oldest overflow.
    pub fn push(&mut self, hex: &str) {
        self.colors.retain(|c| !c.eq_ignore_ascii_case(hex));
        self.colors.insert(0, hex.to_owned());
        self.colors.truncate(Self::MAX);
    }
}

/// Emoji and symbols the user has picked, most recent first, with how often
/// each was used (for ranking search results).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmojiHistory {
    pub recent: Vec<EmojiUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmojiUse {
    /// The base entry's text (without skin tone).
    pub text: String,
    pub uses: u32,
}

impl EmojiHistory {
    pub const MAX: usize = 48;

    pub fn default_path() -> Result<PathBuf, ConfigError> {
        data_path("emoji-history.toml")
    }

    /// Loads history; a missing or unreadable file is just an empty history.
    pub fn load() -> Self {
        Self::default_path()
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&Self::default_path()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        write_atomic(path, &toml::to_string_pretty(self)?)
    }

    /// Counts a use of `text` and moves it to the front.
    pub fn push(&mut self, text: &str) {
        let uses = self
            .recent
            .iter()
            .position(|u| u.text == text)
            .map_or(0, |at| self.recent.remove(at).uses);
        self.recent.insert(
            0,
            EmojiUse {
                text: text.to_owned(),
                uses: uses.saturating_add(1),
            },
        );
        self.recent.truncate(Self::MAX);
    }

    pub fn uses(&self, text: &str) -> u32 {
        self.recent
            .iter()
            .find(|u| u.text == text)
            .map_or(0, |u| u.uses)
    }
}

/// A small piece of state kept in `$XDG_DATA_HOME/kairo/<name>`, such as a
/// portal restore token. Missing or unreadable means `None`.
pub fn load_state(name: &str) -> Option<String> {
    let text = fs::read_to_string(data_path(name).ok()?).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn save_state(name: &str, value: &str) -> Result<(), ConfigError> {
    write_atomic(&data_path(name)?, value)
}

fn data_path(name: &str) -> Result<PathBuf, ConfigError> {
    directories::ProjectDirs::from("dev", "kairo", "kairo")
        .map(|dirs| dirs.data_dir().join(name))
        .ok_or(ConfigError::NoConfigDir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_configs_load_with_voice_typing_defaults() {
        // Written before Voice Typing, with Copy & Paste Feedback on.
        let old = "[utilities.paste-feedback]\nenabled = true\n\n[paste-feedback]\ncopy = true\n";
        let config: Config = toml::from_str(old).unwrap();
        assert!(config.utility(UtilityId::PasteFeedback).enabled);
        let voice = config.utility(UtilityId::VoiceTyping);
        // A file that predates Voice Typing keeps it on, as it was before
        // the fresh-install defaults changed.
        assert!(voice.enabled);
        assert_eq!(voice.shortcut.as_deref(), Some("<Super>space"));
        assert_eq!(config.voice_typing, VoiceTypingConfig::default());
        // New installs start with the shelved utility off.
        assert!(!Config::default().utility(UtilityId::PasteFeedback).enabled);
    }

    #[test]
    fn fresh_install_enables_only_the_on_demand_tools() {
        let config = Config::default();
        let on: Vec<UtilityId> = Config::switchable()
            .filter(|id| config.utility(*id).enabled)
            .collect();
        // In `UtilityId::ALL` order.
        assert_eq!(
            on,
            [
                UtilityId::TextExtractor,
                UtilityId::QuickLauncher,
                UtilityId::AppManager,
                UtilityId::ColorPicker,
                UtilityId::EmojiPicker,
                UtilityId::AlwaysOnTop,
                UtilityId::Draw,
                UtilityId::PowerRename,
                UtilityId::VolumeBooster,
            ]
        );
        // The background and global tools wait to be asked.
        for id in [
            UtilityId::Clipboard,
            UtilityId::VoiceTyping,
            UtilityId::Notch,
            UtilityId::IdleScreen,
            UtilityId::ClosingEffect,
            UtilityId::ScreenTime,
            UtilityId::Cat,
            UtilityId::WindowZones,
            UtilityId::MagicLamp,
            UtilityId::DesktopCube,
        ] {
            assert!(!config.utility(id).enabled, "{id} should start off");
        }
        // Nor do they come on with an update.
        let old: Config = toml::from_str("[utilities.clipboard]\nenabled = true\n").unwrap();
        for id in [UtilityId::WindowZones, UtilityId::MagicLamp, UtilityId::DesktopCube] {
            assert!(!old.utility(id).enabled, "{id} should start off after an update");
        }
    }

    #[test]
    fn all_enabled_switch_covers_every_switchable_utility() {
        let mut config = Config::default();
        let total = Config::switchable().count();
        assert!(!config.all_enabled());
        let (on, count) = config.enabled_count();
        assert_eq!(count, total);
        assert_eq!(on, 9);
        assert_eq!(config.set_all_enabled(true), total);
        assert!(config.all_enabled());
        assert_eq!(config.enabled_count(), (total, total));
        // Still never touches the shelved utility.
        assert!(!config.utility(UtilityId::PasteFeedback).enabled);
        assert_eq!(config.set_all_enabled(false), 0);
        assert!(!config.all_enabled());
        assert_eq!(config.enabled_count(), (0, total));
    }

    #[test]
    fn a_choice_survives_the_new_defaults() {
        // A user who turned Clipboard on keeps it on; the default change
        // doesn't reach into a file that says so.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::default();
        config.set_enabled(UtilityId::Clipboard, true);
        config.save_to(&path).unwrap();
        assert!(Config::load_from(&path).unwrap().utility(UtilityId::Clipboard).enabled);
    }

    #[test]
    fn cat_settings_fall_back_safely() {
        let cat = CatConfig::default();
        assert_eq!((cat.character_id(), cat.scale()), ("madhav", 2));
        // An unknown character or size, or the old numeric `scale`, never breaks loading.
        let config: Config = toml::from_str("[cat]\ncharacter = \"garfield\"\nsize = \"huge\"\nscale = 4\n").unwrap();
        assert_eq!((config.cat.character_id(), config.cat.scale()), ("madhav", 2));
        let config: Config = toml::from_str("[cat]\ncharacter = \"mochi\"\nsize = \"large\"\n").unwrap();
        assert_eq!((config.cat.character_id(), config.cat.scale()), ("mochi", 3));
        assert_eq!(CatConfig::love_level(0), "New Friend");
        assert_eq!(CatConfig::love_level(80), "Best Friend");
        assert_eq!(CatConfig::love_level(5000), "Absolute Favourite");
    }

    #[test]
    fn zone_layouts_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::default();
        let custom = zones::ZoneLayout {
            kind: "custom".into(),
            count: 2,
            custom: vec![[0, 0, 3000, 10_000], [3000, 0, 7000, 10_000]],
        };
        config.window_zones.monitors.insert("eDP-1".into(), custom.clone());
        config.save_to(&path).unwrap();
        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(loaded, config);
        assert_eq!(loaded.window_zones.layout("eDP-1").zones(), custom.custom);
        assert_eq!(loaded.window_zones.layout("HDMI-1"), zones::ZoneLayout::default());
    }

    #[test]
    fn always_on_top_settings_fall_back_safely() {
        let config: Config = toml::from_str("[always-on-top]\ncolor = \"#42C7B7\"\n").unwrap();
        assert!(config.utility(UtilityId::AlwaysOnTop).enabled);
        assert!(config.always_on_top.border);
        assert_eq!(config.always_on_top.safe_color(), "#42C7B7");
        for bad in ["", "42C7B7", "#42C7B", "#42C7B7; width: 9px", "#é42C7"] {
            let cfg = AlwaysOnTopConfig { color: bad.into(), ..Default::default() };
            assert_eq!(cfg.safe_color(), "#A78BFA", "{bad:?}");
        }
    }

    #[test]
    fn update_leaves_an_unreadable_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // Syntactically broken TOML, not just unknown keys.
        let text = "[utilities.clipboard\nenabled = true\n";
        fs::write(&path, text).unwrap();
        assert!(Config::update_at(&path, |c| c.draw.size = 9).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        // A missing file is created from defaults.
        let fresh = dir.path().join("fresh.toml");
        Config::update_at(&fresh, |c| c.draw.size = 9).unwrap();
        assert_eq!(Config::load_from(&fresh).unwrap().draw.size, 9);
    }

    #[test]
    fn unknown_utility_keys_are_ignored() {
        // A removed utility (like blue-filter) or one from a newer Kairo.
        let text = "[utilities.not-yet-invented]\nenabled = true\n\n[utilities.clipboard]\nenabled = false\n";
        let cfg: Config = toml::from_str(text).unwrap();
        assert!(!cfg.utility(UtilityId::Clipboard).enabled);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::load_from(&dir.path().join("config.toml")).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.toml");
        let mut config = Config::default();
        config.set_enabled(UtilityId::Clipboard, false);
        config.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path).unwrap(), config);
    }

    #[test]
    fn partial_file_fills_in_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[utilities.color-picker]\nenabled = false\n").unwrap();
        let config = Config::load_from(&path).unwrap();
        assert!(!config.utility(UtilityId::ColorPicker).enabled);
        assert!(config.utility(UtilityId::EmojiPicker).enabled);
        assert_eq!(config.general, General::default());
    }

    #[test]
    fn color_picker_format_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[color-picker]\ncopy_format = \"oklch\"\n").unwrap();
        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.color_picker.copy_format, ColorFormat::Oklch);
        assert!(config.color_picker.open_editor);
        config.save_to(&path).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("copy_format = \"oklch\"")
        );
    }

    #[test]
    fn history_dedupes_and_caps() {
        let mut history = ColorHistory::default();
        for i in 0..30 {
            history.push(&format!("#0000{i:02X}"));
        }
        history.push("#00001d");
        assert_eq!(history.colors.len(), ColorHistory::MAX);
        assert_eq!(history.colors[0], "#00001d");
        assert_eq!(
            history
                .colors
                .iter()
                .filter(|c| c.eq_ignore_ascii_case("#00001D"))
                .count(),
            1
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.toml");
        history.save_to(&path).unwrap();
        let loaded: ColorHistory = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded, history);
    }

    #[test]
    fn shortcuts_can_be_changed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::default();
        config.set_shortcut(UtilityId::Clipboard, Some("<Super><Alt>v".into()));
        config.set_shortcut(UtilityId::TextExtractor, None);
        config.save_to(&path).unwrap();
        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(
            loaded.utility(UtilityId::Clipboard).shortcut.as_deref(),
            Some("<Super><Alt>v")
        );
        assert_eq!(loaded.utility(UtilityId::TextExtractor).shortcut, None);
        assert_eq!(
            loaded.utility(UtilityId::ColorPicker).shortcut.as_deref(),
            UtilityConfig::default_shortcut(UtilityId::ColorPicker)
        );
    }

    #[test]
    fn clipboard_ignores_listed_apps() {
        let config = ClipboardConfig::default();
        assert!(config.ignores("org.keepassxc.KeePassXC.desktop"));
        assert!(!config.ignores("org.gnome.TextEditor.desktop"));
        assert!(!config.ignores(""));
    }

    #[test]
    fn invalid_file_reports_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "general = 3").unwrap();
        let err = Config::load_from(&path).unwrap_err();
        assert!(err.to_string().contains("config.toml"));
    }

    #[test]
    fn emoji_history_counts_uses_and_keeps_recent_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("emoji-history.toml");
        let mut history = EmojiHistory::default();
        history.push("😀");
        history.push("→");
        history.push("😀");
        assert_eq!(history.recent[0].text, "😀");
        assert_eq!(history.uses("😀"), 2);
        assert_eq!(history.uses("→"), 1);
        assert_eq!(history.uses("x"), 0);
        for i in 0..60 {
            history.push(&i.to_string());
        }
        assert_eq!(history.recent.len(), EmojiHistory::MAX);
        history.save_to(&path).unwrap();
        let loaded: EmojiHistory = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded, history);
    }
}
