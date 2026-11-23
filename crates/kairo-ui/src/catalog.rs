//! UI-side metadata for utilities: icons, categories, planned entries and
//! shortcut formatting. Behavioural data lives in `kairo_core`.

use kairo_core::{Capability, UtilityId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Productivity,
    Design,
    System,
    Windows,
    Files,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::All,
        Category::Productivity,
        Category::Design,
        Category::System,
        Category::Windows,
        Category::Files,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Category::All => "All Utilities",
            Category::Productivity => "Productivity",
            Category::Design => "Design",
            Category::System => "System",
            Category::Windows => "Window Management",
            Category::Files => "Files",
        }
    }

    /// Short label for the filter chips.
    pub fn chip_label(self) -> &'static str {
        match self {
            Category::All => "All",
            Category::Windows => "Windows",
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
    }
}

pub fn category(id: UtilityId) -> Category {
    match id {
        UtilityId::ColorPicker => Category::Design,
        UtilityId::EmojiPicker | UtilityId::Clipboard | UtilityId::TextExtractor => {
            Category::Productivity
        }
    }
}

/// Capabilities that improve a utility but that it can work without.
pub fn optional_capabilities(id: UtilityId) -> &'static [Capability] {
    match id {
        UtilityId::EmojiPicker | UtilityId::Clipboard => &[Capability::InputInjection],
        UtilityId::ColorPicker | UtilityId::TextExtractor => &[],
    }
}

/// A V2 utility shown in the catalog so users can see what is coming.
pub struct Planned {
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub category: Category,
}

/// V2 (PowerToys favourites), then Kairo originals (docs/PLAN.md §4), in the
/// order they are planned.
pub const PLANNED: [Planned; 11] = [
    Planned {
        name: "Quick Launcher",
        description: "Launch apps, files and commands",
        icon: "kairo-launcher",
        category: Category::Productivity,
    },
    Planned {
        name: "Awake",
        description: "Keep the system from sleeping for a while",
        icon: "kairo-awake",
        category: Category::System,
    },
    Planned {
        name: "Screen Ruler",
        description: "Measure distances and bounds on screen",
        icon: "kairo-screen-ruler",
        category: Category::Design,
    },
    Planned {
        name: "Always on Top",
        description: "Pin any window above the others",
        icon: "kairo-always-on-top",
        category: Category::Windows,
    },
    Planned {
        name: "Power Rename",
        description: "Bulk rename files with search, replace and regex",
        icon: "kairo-power-rename",
        category: Category::Files,
    },
    Planned {
        name: "Unified App Manager",
        description: "Every app from apt, snap, Flatpak and AppImage, with true sizes and leftover data",
        icon: "kairo-app-manager",
        category: Category::System,
    },
    Planned {
        name: "Cursor Identifier",
        description: "Find the pointer after screen jumps and inspect what's under it",
        icon: "kairo-cursor",
        category: Category::Design,
    },
    Planned {
        name: "Copy & Paste Feedback",
        description: "A subtle animation when you copy and where you paste",
        icon: "kairo-paste-feedback",
        category: Category::Productivity,
    },
    Planned {
        name: "Draw on Screen",
        description: "Annotate over the screen for demos and calls, with stylus support",
        icon: "kairo-draw",
        category: Category::Productivity,
    },
    Planned {
        name: "Animated Idle Screen",
        description: "A modern screensaver that steps aside for videos, games and the lock screen",
        icon: "kairo-idle-screen",
        category: Category::System,
    },
    Planned {
        name: "Screen Time",
        description: "Private, local statistics of which apps you use and for how long",
        icon: "kairo-screen-time",
        category: Category::System,
    },
];

/// Turns a GTK accelerator such as `<Super><Shift>c` into `Super + Shift + C`.
pub fn format_accel(accel: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = accel;
    while let Some(stripped) = rest.strip_prefix('<') {
        let Some(end) = stripped.find('>') else { break };
        parts.push(match &stripped[..end] {
            "Control" | "Primary" | "Ctrl" => "Ctrl".to_owned(),
            other => other.to_owned(),
        });
        rest = &stripped[end + 1..];
    }
    // One order however the accelerator was written (GTK writes <Shift>
    // before <Super>; the defaults are written the other way round).
    const ORDER: [&str; 4] = ["Super", "Ctrl", "Alt", "Shift"];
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
        assert_eq!(format_accel("<Super><Shift>c"), "Super + Shift + C");
        assert_eq!(format_accel("<Control>period"), "Ctrl + .");
        assert_eq!(format_accel("<Primary>F5"), "Ctrl + F5");
        assert_eq!(format_accel("<Shift><Super>t"), "Super + Shift + T");
    }

    #[test]
    fn every_category_but_all_is_used() {
        for cat in Category::ALL.into_iter().skip(1) {
            let used = UtilityId::ALL.into_iter().any(|id| category(id) == cat)
                || PLANNED.iter().any(|p| p.category == cat);
            assert!(used, "{cat:?} has no entries");
        }
    }
}
