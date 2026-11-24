//! Matching data folders to apps by name.
//!
//! Apps don't record which folders they write, so ownership is inferred
//! from names, at two strengths:
//!
//! - **Attribution** (a folder counts toward an app's size) needs the
//!   folder's whole name to be one of the app's own names (`~/.config/vlc`
//!   for `vlc`, `~/.var/app/<id>` for a Flatpak).
//! - **Recognition** (a folder is *not* reported as a leftover) only needs
//!   a name prefix shared with anything installed: a package, a program on
//!   the PATH, a snap, an editor extension. `~/.cache/google-chrome-headless`
//!   is recognised (by `google-chrome`) though it isn't attributed.
//!
//! Recognition is deliberately generous: a missed leftover costs some disk
//! space, a wrongly flagged folder could cost someone their data.

use std::collections::HashSet;

/// Lowercase letters and digits only: `Google-Chrome` → `googlechrome`.
pub fn norm(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// Words of a name, dropping a trailing version or architecture:
/// `GitHub-Copilot-linux-x64` → `[github, copilot]`,
/// `copilot-desktop-gh-2.103.3` → `[copilot, desktop, gh]`.
pub fn words(s: &str) -> Vec<String> {
    let mut words: Vec<String> = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    while words.len() > 1 && words.last().is_some_and(|w| is_noise(w)) {
        words.pop();
    }
    words
}

pub(crate) fn is_noise(word: &str) -> bool {
    word.chars().next().is_some_and(|c| c.is_ascii_digit())
        || word.starts_with('v') && word[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
        || matches!(
            word,
            "linux" | "x64" | "x86" | "amd64" | "arm64" | "aarch64" | "appimage" | "bin" | "stable" | "beta"
                | "nightly" | "latest" | "release"
        )
}

/// Reverse-DNS ids (`org.gnome.TextEditor`, `com.srikanthnani.pluely`).
pub fn is_reverse_dns(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|p| !p.is_empty() && !p.contains(' '))
        && matches!(
            parts[0].to_ascii_lowercase().as_str(),
            "org" | "com" | "io" | "net" | "dev" | "me" | "app" | "de" | "fr" | "uk" | "eu" | "ch" | "at" | "nl"
                | "it" | "es" | "se" | "page" | "xyz" | "info" | "in" | "co" | "github" | "gitlab" | "sh"
        )
}

/// Names an app is known by, normalised, for attribution: its id, package,
/// program, window class, display name, and the last part of reverse-DNS ids.
pub fn identity_keys<'a>(names: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    let mut keys = HashSet::new();
    for name in names {
        let base = name.rsplit('/').next().unwrap_or(name);
        let key = norm(base);
        if key.len() >= 2 {
            keys.insert(key);
        }
        let trimmed = norm(&words(base).concat());
        if trimmed.len() >= 3 {
            keys.insert(trimmed);
        }
        if is_reverse_dns(base) {
            if let Some(last) = base.rsplit('.').next() {
                let last = norm(last);
                if last.len() >= 3 {
                    keys.insert(last);
                }
            }
        }
    }
    keys
}

/// Whether a folder (by its file name) is one of an app's own.
pub fn attributes(folder: &str, keys: &HashSet<String>) -> bool {
    let name = folder.trim_start_matches('.');
    if keys.contains(&norm(name)) || keys.contains(&norm(&words(name).concat())) {
        return true;
    }
    is_reverse_dns(name) && name.rsplit('.').next().is_some_and(|last| keys.contains(&norm(last)))
}

/// Everything installed, for recognition: see the module docs.
#[derive(Default)]
pub struct Known {
    prefixes: HashSet<String>,
}

impl Known {
    /// Adds a name and its word prefixes (`google-chrome-stable` adds
    /// `google`, `googlechrome`, `googlechromestable`).
    pub fn add(&mut self, name: &str) {
        let base = name.rsplit('/').next().unwrap_or(name).trim_start_matches('.');
        if is_reverse_dns(base) {
            for part in base.split('.').skip(1) {
                self.add_words(part);
            }
        }
        self.add_words(base);
    }

    fn add_words(&mut self, name: &str) {
        let mut prefix = String::new();
        for word in words(name) {
            prefix.push_str(&word);
            if prefix.len() >= 3 {
                self.prefixes.insert(prefix.clone());
            }
        }
        let whole = norm(name);
        if whole.len() >= 2 {
            self.prefixes.insert(whole);
        }
    }

    /// Whether some prefix of the folder's name is something installed.
    pub fn recognises(&self, folder: &str) -> bool {
        let name = folder.trim_start_matches('.');
        if self.prefixes.contains(&norm(name)) {
            return true;
        }
        let parts: Vec<&str> = if is_reverse_dns(name) { name.split('.').skip(1).collect() } else { vec![name] };
        parts.iter().any(|part| {
            let mut prefix = String::new();
            words(part).iter().any(|word| {
                prefix.push_str(word);
                prefix.len() >= 3 && self.prefixes.contains(&prefix)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_drop_versions_and_arches() {
        assert_eq!(words("GitHub-Copilot-linux-x64"), ["github", "copilot"]);
        assert_eq!(words("Prism_1.2.5_amd64"), ["prism"]);
        assert_eq!(words("copilot-desktop-gh-2.103.3"), ["copilot", "desktop", "gh"]);
        assert_eq!(words("core22"), ["core22"]);
        assert_eq!(words("1password"), ["1password"]);
    }

    #[test]
    fn attribution_needs_the_whole_name() {
        let chrome = identity_keys(["google-chrome", "google-chrome-stable", "Google Chrome"]);
        assert!(attributes("google-chrome", &chrome));
        assert!(!attributes("google-chrome-headless", &chrome));
        assert!(!attributes("google", &chrome));
        let pluely = identity_keys(["com.srikanthnani.pluely", "Pluely"]);
        assert!(attributes("pluely", &pluely));
        assert!(attributes("com.srikanthnani.pluely", &pluely));
        let obs = identity_keys(["com.obsproject.Studio", "obs-studio", "obs"]);
        assert!(attributes("obs-studio", &obs));
        let copilot = identity_keys(["GitHub-Copilot-linux-x64.AppImage"]);
        assert!(attributes("github-copilot", &copilot));
        assert!(attributes(".vlc", &identity_keys(["vlc"])));
    }

    #[test]
    fn recognition_shares_a_prefix() {
        let mut known = Known::default();
        for name in ["google-chrome-stable", "mongodb-compass", "org.gnome.TextEditor", "claude", "gh"] {
            known.add(name);
        }
        for folder in [
            "google",
            "google-chrome-headless",
            "MongoDB Compass",
            "Claude Code",
            "claude-cli-nodejs",
            "gh",
            "org.gnome.TextEditor",
            "gnome-calculator",
        ] {
            assert!(known.recognises(folder), "{folder}");
        }
        for folder in ["cheating-daddy", "Proton", "com.pais.handy", "ghost"] {
            assert!(!known.recognises(folder), "{folder}");
        }
    }
}
