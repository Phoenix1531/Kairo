//! UI-side metadata for utilities: icons, categories and
//! shortcut formatting. Behavioural data lives in `kairo_core`.

use kairo_core::{Capability, UtilityId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Productivity,
    Design,
    System,
    Files,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::All,
        Category::Productivity,
        Category::Design,
        Category::System,
        Category::Files,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Category::All => "All Utilities",
            Category::Productivity => "Productivity",
            Category::Design => "Design",
            Category::System => "System",
            Category::Files => "Files",
        }
    }

    /// Short label for the filter chips.
    pub fn chip_label(self) -> &'static str {
        match self {
            Category::All => "All",
            other => other.title(),
        }
    }

    pub fn contains(self, other: Category) -> bool {
        self == Category::All || self == other
    }
}

pub fn icon(id: UtilityId) -> &'static str {
    match id {
        UtilityId::ColorPicker => "kairo-color-picker",
        UtilityId::EmojiPicker => "kairo-emoji",
        UtilityId::Clipboard => "kairo-clipboard",
        UtilityId::TextExtractor => "kairo-text-extractor",
        UtilityId::PasteFeedback => "kairo-paste-feedback",
        UtilityId::Draw => "kairo-draw",
        UtilityId::AppManager => "kairo-app-manager",
        UtilityId::ScreenTime => "kairo-screen-time",
        UtilityId::IdleScreen => "kairo-idle-screen",
        UtilityId::QuickLauncher => "kairo-launcher",
        UtilityId::PowerRename => "kairo-power-rename",
        UtilityId::Notch => "kairo-notch",
        UtilityId::VoiceTyping => "kairo-voice-typing",
        UtilityId::VolumeBooster => "kairo-volume-booster",
        UtilityId::ClosingEffect => "kairo-closing-effect",
        UtilityId::Cat => "kairo-cat",
        UtilityId::AlwaysOnTop => "kairo-always-on-top",
        UtilityId::WindowZones => "kairo-window-zones",
        UtilityId::MagicLamp => "kairo-magic-lamp",
        UtilityId::DesktopCube => "kairo-desktop-cube",
    }
}

pub fn category(id: UtilityId) -> Category {
    match id {
        UtilityId::ColorPicker => Category::Design,
        UtilityId::EmojiPicker
        | UtilityId::Clipboard
        | UtilityId::TextExtractor
        | UtilityId::PasteFeedback
        | UtilityId::AlwaysOnTop
        | UtilityId::WindowZones
        | UtilityId::Draw => Category::Productivity,
        UtilityId::AppManager
        | UtilityId::ScreenTime
        | UtilityId::IdleScreen
        | UtilityId::VolumeBooster
        | UtilityId::ClosingEffect
        | UtilityId::MagicLamp
        | UtilityId::DesktopCube
        | UtilityId::Cat => Category::System,
        UtilityId::QuickLauncher | UtilityId::Notch | UtilityId::VoiceTyping => Category::Productivity,
        UtilityId::PowerRename => Category::Files,
    }
}

/// Capabilities that improve a utility but that it can work without.
pub fn optional_capabilities(id: UtilityId) -> &'static [Capability] {
    match id {
        UtilityId::EmojiPicker | UtilityId::Clipboard | UtilityId::VoiceTyping => &[Capability::InputInjection],
        UtilityId::ColorPicker
        | UtilityId::TextExtractor
        | UtilityId::PasteFeedback
        | UtilityId::Draw
        | UtilityId::AppManager
        | UtilityId::ScreenTime
        | UtilityId::IdleScreen
        | UtilityId::QuickLauncher
        | UtilityId::PowerRename
        | UtilityId::Notch
        | UtilityId::VolumeBooster
        | UtilityId::ClosingEffect
        | UtilityId::Cat
        | UtilityId::AlwaysOnTop
        | UtilityId::WindowZones
        | UtilityId::MagicLamp
        | UtilityId::DesktopCube => &[],
    }
}

/// How the Super key is shown.
pub const SUPER: &str = "⊞ Win";

/// Turns a GTK accelerator such as `<Super><Shift>c` into `Super + Shift + C`.
pub fn format_accel(accel: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = accel;
    while let Some(stripped) = rest.strip_prefix('<') {
        let Some(end) = stripped.find('>') else { break };
        parts.push(match &stripped[..end] {
            "Control" | "Primary" | "Ctrl" => "Ctrl".to_owned(),
            // Keyboards print the Windows logo on it, not "Super".
            "Super" => SUPER.to_owned(),
            other => other.to_owned(),
        });
        rest = &stripped[end + 1..];
    }
    // One order however the accelerator was written (GTK writes <Shift>
    // before <Super>; the defaults are written the other way round).
    const ORDER: [&str; 4] = [SUPER, "Ctrl", "Alt", "Shift"];
    parts.sort_by_key(|p| ORDER.iter().position(|o| o == p).unwrap_or(ORDER.len()));
    let key = match rest {
        "period" => ".".to_owned(),
        "comma" => ",".to_owned(),
        "space" => "Space".to_owned(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => k.to_owned(),
    };
    parts.push(key);
    parts.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_accelerators() {
        assert_eq!(format_accel("<Super><Shift>c"), "⊞ Win + Shift + C");
        assert_eq!(format_accel("<Control>period"), "Ctrl + .");
        assert_eq!(format_accel("<Primary>F5"), "Ctrl + F5");
        assert_eq!(format_accel("<Shift><Super>t"), "⊞ Win + Shift + T");
    }

    #[test]
    fn every_category_but_all_is_used() {
        for cat in Category::ALL.into_iter().skip(1) {
            let used = UtilityId::ALL.into_iter().any(|id| category(id) == cat);
            assert!(used, "{cat:?} has no entries");
        }
    }
}
