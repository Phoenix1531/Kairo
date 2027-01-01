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
    PasteFeedback,
    Draw,
    AppManager,
    ScreenTime,
    IdleScreen,
    QuickLauncher,
    PowerRename,
    Notch,
    VoiceTyping,
    VolumeBooster,
    ClosingEffect,
    Cat,
    AlwaysOnTop,
    WindowZones,
    MagicLamp,
    DesktopCube,
}

impl UtilityId {
    /// In order of importance: the hub lists them this way, everyday tools first.
    pub const ALL: [UtilityId; 20] = [
        UtilityId::VoiceTyping,
        UtilityId::TextExtractor,
        UtilityId::Clipboard,
        UtilityId::QuickLauncher,
        UtilityId::Notch,
        UtilityId::AppManager,
        UtilityId::ColorPicker,
        UtilityId::EmojiPicker,
        UtilityId::WindowZones,
        UtilityId::AlwaysOnTop,
        UtilityId::Draw,
        UtilityId::ScreenTime,
        UtilityId::PowerRename,
        UtilityId::Cat,
        UtilityId::VolumeBooster,
        UtilityId::DesktopCube,
        UtilityId::MagicLamp,
        UtilityId::ClosingEffect,
        UtilityId::IdleScreen,
        UtilityId::PasteFeedback,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            UtilityId::ColorPicker => "color-picker",
            UtilityId::EmojiPicker => "emoji-picker",
            UtilityId::Clipboard => "clipboard",
            UtilityId::TextExtractor => "text-extractor",
            UtilityId::PasteFeedback => "paste-feedback",
            UtilityId::Draw => "draw",
            UtilityId::AppManager => "app-manager",
            UtilityId::ScreenTime => "screen-time",
            UtilityId::IdleScreen => "idle-screen",
            UtilityId::QuickLauncher => "quick-launcher",
            UtilityId::PowerRename => "power-rename",
            UtilityId::Notch => "notch",
            UtilityId::VoiceTyping => "voice-typing",
            UtilityId::VolumeBooster => "volume-booster",
            UtilityId::ClosingEffect => "closing-effect",
            UtilityId::Cat => "cat",
            UtilityId::AlwaysOnTop => "always-on-top",
            UtilityId::WindowZones => "window-zones",
            UtilityId::MagicLamp => "magic-lamp",
            UtilityId::DesktopCube => "desktop-cube",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            UtilityId::ColorPicker => "Color Picker",
            UtilityId::EmojiPicker => "Emoji & Symbols",
            UtilityId::Clipboard => "Clipboard Manager",
            UtilityId::TextExtractor => "Text Extractor",
            UtilityId::PasteFeedback => "Copy & Paste Feedback",
            UtilityId::Draw => "Draw on Screen",
            UtilityId::AppManager => "App Manager",
            UtilityId::ScreenTime => "Screen Time",
            UtilityId::IdleScreen => "Idle Screen",
            UtilityId::QuickLauncher => "Quick Launcher",
            UtilityId::PowerRename => "Power Rename",
            UtilityId::Notch => "Notch",
            UtilityId::VoiceTyping => "Voice Typing",
            UtilityId::VolumeBooster => "Volume Booster",
            UtilityId::ClosingEffect => "Closing Window Effect",
            UtilityId::Cat => "Kairo Cats",
            UtilityId::AlwaysOnTop => "Always On Top",
            UtilityId::WindowZones => "Window Zones",
            UtilityId::MagicLamp => "Magic Lamp Effect",
            UtilityId::DesktopCube => "Desktop Cube",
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
            UtilityId::PasteFeedback => "A subtle animation when you copy and where you paste",
            UtilityId::Draw => "Annotate over the screen for demos, calls and bug reports",
            UtilityId::AppManager => {
                "Every app however it was installed, its true size and the data removed apps left behind"
            }
            UtilityId::ScreenTime => "Which apps you use and for how long, kept only on this computer",
            UtilityId::IdleScreen => "A calm animated screen when you step away; never over videos, music or games",
            UtilityId::QuickLauncher => "Open apps, files and folders, do sums and run commands from one box",
            UtilityId::PowerRename => "Rename many files at once with search and replace, patterns and numbering",
            UtilityId::Notch => {
                "The clock becomes a notch: notes, Pomodoro, music, system, speed test and file converter a click away"
            }
            UtilityId::VoiceTyping => "Speak into any text box; it's turned into text right on this computer",
            UtilityId::VolumeBooster => "Turn your speakers up past 100% when full volume isn't loud enough",
            UtilityId::ClosingEffect => "Windows burn, dissolve, pixelate, switch off like an old TV or glide away as they close",
            UtilityId::Cat => "A desktop companion: wise Madhav, chaotic Chiku, lazy Professor Whiskers or clingy Mochi",
            UtilityId::AlwaysOnTop => "Pin a window above all others, with a border so you can tell which",
            UtilityId::WindowZones => "Divide each screen into zones and snap windows into them with Shift and a drag",
            UtilityId::MagicLamp => "Minimized windows pour into their dock icon, and back out when you restore them",
            UtilityId::DesktopCube => "Workspaces become the sides of a 3D cube that turns as you switch",
        }
    }

    /// Platform capabilities the utility cannot work without.
    pub fn required_capabilities(self) -> &'static [Capability] {
        match self {
            UtilityId::ColorPicker => &[Capability::ScreenCapture],
            UtilityId::EmojiPicker => &[],
            UtilityId::Clipboard => &[Capability::ClipboardWatch],
            UtilityId::TextExtractor => &[Capability::ScreenCapture],
            UtilityId::PasteFeedback => &[Capability::ScreenEffects],
            UtilityId::Draw => &[Capability::ScreenCapture],
            UtilityId::AppManager => &[],
            UtilityId::ScreenTime => &[Capability::FocusTracking],
            UtilityId::IdleScreen => &[Capability::ScreenEffects],
            UtilityId::QuickLauncher | UtilityId::PowerRename | UtilityId::VoiceTyping | UtilityId::VolumeBooster => &[],
            UtilityId::Notch
            | UtilityId::ClosingEffect
            | UtilityId::Cat
            | UtilityId::AlwaysOnTop
            | UtilityId::WindowZones
            | UtilityId::MagicLamp
            | UtilityId::DesktopCube => {
                &[Capability::ScreenEffects]
            },
        }
    }

    /// Whether the utility is something you open (and so has a shortcut),
    /// rather than something that works in the background.
    pub fn is_launchable(self) -> bool {
        !matches!(
            self,
            UtilityId::PasteFeedback
                | UtilityId::IdleScreen
                | UtilityId::ClosingEffect
                | UtilityId::Cat
                | UtilityId::MagicLamp
                | UtilityId::DesktopCube
        )
    }

    /// Set aside: kept so existing config files still load, but hidden from
    /// the hub and switched off.
    pub fn is_shelved(self) -> bool {
        matches!(self, UtilityId::PasteFeedback)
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
    /// Drawing over every window, e.g. Copy & Paste Feedback.
    ScreenEffects,
    /// Knowing which app has focus, and when the user is idle.
    FocusTracking,
}

impl Capability {
    pub const ALL: [Capability; 6] = [
        Capability::GlobalShortcuts,
        Capability::ScreenCapture,
        Capability::ClipboardWatch,
        Capability::InputInjection,
        Capability::ScreenEffects,
        Capability::FocusTracking,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Capability::GlobalShortcuts => "Global shortcuts",
            Capability::ScreenCapture => "Screen capture",
            Capability::ClipboardWatch => "Clipboard history",
            Capability::InputInjection => "Paste into apps",
            Capability::ScreenEffects => "Screen effects",
            Capability::FocusTracking => "Focused app",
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
