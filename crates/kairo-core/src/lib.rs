//! Types shared by every Kairo process.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// GApplication id for the UI process. Placeholder until the project domain is
/// decided (docs/PLAN.md §9).
pub const APP_ID: &str = "dev.kairo.Kairo";

/// A utility Kairo can run. The string form (`as_str`) is the stable id used
/// in config files, the CLI and over D-Bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UtilityId {
    ColorPicker,
    EmojiPicker,
    Clipboard,
    TextExtractor,
}

impl UtilityId {
    pub const ALL: [UtilityId; 4] = [
        UtilityId::ColorPicker,
        UtilityId::EmojiPicker,
        UtilityId::Clipboard,
        UtilityId::TextExtractor,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            UtilityId::ColorPicker => "color-picker",
            UtilityId::EmojiPicker => "emoji-picker",
            UtilityId::Clipboard => "clipboard",
            UtilityId::TextExtractor => "text-extractor",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            UtilityId::ColorPicker => "Color Picker",
            UtilityId::EmojiPicker => "Emoji & Symbols",
            UtilityId::Clipboard => "Clipboard Manager",
            UtilityId::TextExtractor => "Text Extractor",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            UtilityId::ColorPicker => {
                "Pick any color on screen and copy it as HEX, RGB, HSL and more"
            }
            UtilityId::EmojiPicker => "Search and insert emoji, symbols and special characters",
            UtilityId::Clipboard => "Search, pin and reuse your clipboard history",
            UtilityId::TextExtractor => "Select a screen region and copy its text",
        }
    }

    /// Platform capabilities the utility cannot work without.
    pub fn required_capabilities(self) -> &'static [Capability] {
        match self {
            UtilityId::ColorPicker => &[Capability::ScreenCapture],
            UtilityId::EmojiPicker => &[],
            UtilityId::Clipboard => &[Capability::ClipboardWatch],
            UtilityId::TextExtractor => &[Capability::ScreenCapture],
        }
    }
}

impl fmt::Display for UtilityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unknown utility `{0}`")]
pub struct UnknownUtility(pub String);

impl FromStr for UtilityId {
    type Err = UnknownUtility;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        UtilityId::ALL
            .into_iter()
            .find(|id| id.as_str() == s)
            .ok_or_else(|| UnknownUtility(s.to_owned()))
    }
}

/// Desktop capabilities that differ across X11, GNOME, KDE and wlroots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    GlobalShortcuts,
    ScreenCapture,
    ClipboardWatch,
    InputInjection,
    WindowControl,
    InhibitSleep,
}

impl Capability {
    pub const ALL: [Capability; 6] = [
        Capability::GlobalShortcuts,
        Capability::ScreenCapture,
        Capability::ClipboardWatch,
        Capability::InputInjection,
        Capability::WindowControl,
        Capability::InhibitSleep,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Capability::GlobalShortcuts => "Global shortcuts",
            Capability::ScreenCapture => "Screen capture",
            Capability::ClipboardWatch => "Clipboard history",
            Capability::InputInjection => "Paste into apps",
            Capability::WindowControl => "Window control",
            Capability::InhibitSleep => "Inhibit sleep",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utility_ids_round_trip() {
        for id in UtilityId::ALL {
            assert_eq!(id.as_str().parse::<UtilityId>().unwrap(), id);
        }
    }

    #[test]
    fn unknown_utility_is_rejected() {
        assert!("powerrename".parse::<UtilityId>().is_err());
    }
}
