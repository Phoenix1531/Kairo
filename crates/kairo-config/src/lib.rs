//! User configuration, stored as TOML at `$XDG_CONFIG_HOME/kairo/config.toml`.
//!
//! Every field has a default, so a missing or partial file is always valid.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

pub use kairo_color::Format as ColorFormat;
use kairo_core::UtilityId;
use serde::{Deserialize, Serialize};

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
    pub utilities: BTreeMap<UtilityId, UtilityConfig>,
    #[serde(rename = "text-extractor")]
    pub text_extractor: TextExtractorConfig,
    #[serde(rename = "color-picker")]
    pub color_picker: ColorPickerConfig,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UtilityConfig {
    pub enabled: bool,
    /// Accelerator in GTK syntax, e.g. `<Super><Shift>c`.
    pub shortcut: Option<String>,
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
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            ui_keep_warm_secs: 600,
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
        let shortcut = match id {
            UtilityId::ColorPicker => "<Super><Shift>c",
            UtilityId::EmojiPicker => "<Super>period",
            UtilityId::Clipboard => "<Super>v",
            UtilityId::TextExtractor => "<Super><Shift>t",
        };
        Self {
            enabled: true,
            shortcut: Some(shortcut.to_owned()),
        }
    }
}

impl Config {
    /// Settings for `id`, falling back to defaults when the file omits it.
    pub fn utility(&self, id: UtilityId) -> UtilityConfig {
        self.utilities
            .get(&id)
            .cloned()
            .unwrap_or_else(|| UtilityConfig::default_for(id))
    }

    pub fn set_enabled(&mut self, id: UtilityId, enabled: bool) {
        self.utilities
            .entry(id)
            .or_insert_with(|| UtilityConfig::default_for(id))
            .enabled = enabled;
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
        directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|dirs| dirs.data_dir().join("color-history.toml"))
            .ok_or(ConfigError::NoConfigDir)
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn invalid_file_reports_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "general = 3").unwrap();
        let err = Config::load_from(&path).unwrap_err();
        assert!(err.to_string().contains("config.toml"));
    }
}
