//! Desktop entries (`.desktop` files): the apps a user sees in their menu.

use std::fs;
use std::path::{Path, PathBuf};

/// A launchable app's desktop entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// File name without `.desktop`, e.g. `org.gnome.TextEditor`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub icon: Option<String>,
    /// The program the entry runs (first word of `Exec`, quotes removed).
    pub exec: Option<String>,
    pub wm_class: Option<String>,
    /// `OnlyShowIn` and `NotShowIn`: desktops (`GNOME`, `XFCE`).
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
}

impl Entry {
    /// Whether menus of a session running `desktops` (`XDG_CURRENT_DESKTOP`)
    /// show the entry. With no desktop known, every entry counts as shown.
    pub fn shown_in(&self, desktops: &[String]) -> bool {
        if desktops.is_empty() {
            return true;
        }
        let ours = |list: &[String]| list.iter().any(|d| desktops.iter().any(|c| c.eq_ignore_ascii_case(d)));
        (self.only_show_in.is_empty() || ours(&self.only_show_in)) && !ours(&self.not_show_in)
    }
}

/// Where desktop entries live: user, system, snap and Flatpak exports.
pub fn dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".local/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ]
}

/// Every visible app entry in `dirs` (hidden and `NoDisplay` ones skipped).
/// An id found in an earlier directory shadows later ones, as in menus.
pub fn scan(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for dir in dirs {
        let Ok(read) = fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(entry) = fs::read_to_string(&path)
                .ok()
                .and_then(|text| parse(&id, &path, &text))
            {
                entries.push(entry);
            }
        }
    }
    entries
}

/// Parses the `[Desktop Entry]` group; `None` for entries that aren't
/// visible applications.
pub fn parse(id: &str, path: &Path, text: &str) -> Option<Entry> {
    let mut in_main = false;
    let (mut name, mut icon, mut exec, mut wm_class) = (None, None, None, None);
    let mut kind = None;
    let mut hidden = false;
    let (mut only_show_in, mut not_show_in) = (Vec::new(), Vec::new());
    let list = |v: &str| v.split(';').filter(|d| !d.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = Some(value.to_owned()),
            "Icon" => icon = Some(value.to_owned()),
            "Exec" => exec = program(value),
            "StartupWMClass" => wm_class = Some(value.to_owned()),
            "Type" => kind = Some(value.to_owned()),
            "OnlyShowIn" => only_show_in = list(value),
            "NotShowIn" => not_show_in = list(value),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }
    if hidden || kind.as_deref() != Some("Application") {
        return None;
    }
    Some(Entry {
        id: id.to_owned(),
        path: path.to_owned(),
        name: name?,
        icon,
        exec,
        wm_class,
        only_show_in,
        not_show_in,
    })
}

/// The program an `Exec` line runs: its first word, unquoted, skipping
/// wrappers (`env VAR=x prog`, `flatpak run id`, `/usr/bin/snap run name`).
/// For an interpreter (`java -jar /x/foo.jar`, `python3 /x/app.py`) it's
/// the script: the interpreter belongs to every script it runs. `None`
/// when that can't be told (inline `sh -c '…'`, a relative script).
fn program(exec: &str) -> Option<String> {
    let mut words = shell_words(exec).into_iter().peekable();
    let mut first = words.next()?;
    loop {
        let base = Path::new(&first)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match base.as_str() {
            "env" => {
                while words.peek().is_some_and(|w| w.contains('=') || w.starts_with('-')) {
                    words.next();
                }
                first = words.next()?;
            }
            "flatpak" | "snap" => {
                // `flatpak run [--opts] <id>`, `snap run <name>`
                words.next();
                while words.peek().is_some_and(|w| w.starts_with('-')) {
                    words.next();
                }
                return words.next();
            }
            name if is_interpreter(name) => {
                for word in words {
                    match word.as_str() {
                        // Inline code or a module: no script file.
                        "-c" | "-m" | "-e" => return None,
                        w if w.starts_with('-') => continue,
                        w => return Path::new(w).is_absolute().then(|| w.to_owned()),
                    }
                }
                return None;
            }
            _ => return Some(first),
        }
    }
}

fn is_interpreter(name: &str) -> bool {
    matches!(
        name,
        "sh" | "bash" | "dash" | "zsh" | "java" | "node" | "nodejs" | "wine" | "wine64" | "perl" | "ruby"
            | "gjs" | "mono" | "electron"
    ) || name.starts_with("python")
}

/// Splits on whitespace, honouring double quotes (enough for Exec lines).
fn shell_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_visible_apps_only() {
        let text = "[Desktop Entry]\nType=Application\nName=Text Editor\nName[de]=Texteditor\n\
                    Exec=gnome-text-editor %U\nIcon=org.gnome.TextEditor\n\
                    StartupWMClass=gnome-text-editor\n[Desktop Action new]\nName=New\n";
        let e = parse("org.gnome.TextEditor", Path::new("/x"), text).unwrap();
        assert_eq!(e.name, "Text Editor");
        assert_eq!(e.exec.as_deref(), Some("gnome-text-editor"));
        assert_eq!(e.wm_class.as_deref(), Some("gnome-text-editor"));
        assert!(parse("a", Path::new("/x"), "[Desktop Entry]\nType=Application\nName=A\nNoDisplay=true\n").is_none());
        assert!(parse("a", Path::new("/x"), "[Desktop Entry]\nType=Link\nName=A\n").is_none());
        let xfce = parse("a", Path::new("/x"), "[Desktop Entry]\nType=Application\nName=Display\nOnlyShowIn=XFCE;\n").unwrap();
        let gnome = ["ubuntu".to_owned(), "GNOME".to_owned()];
        assert!(!xfce.shown_in(&gnome));
        assert!(xfce.shown_in(&["XFCE".to_owned()]));
        assert!(xfce.shown_in(&[]));
        assert!(e.shown_in(&gnome));
    }

    #[test]
    fn finds_the_program_behind_wrappers() {
        assert_eq!(program("\"/opt/my app/run\" --x").as_deref(), Some("/opt/my app/run"));
        assert_eq!(program("env BAMF=1 GDK=x /snap/bin/code --new").as_deref(), Some("/snap/bin/code"));
        assert_eq!(
            program("/usr/bin/flatpak run --branch=stable --command=x io.podman_desktop.PodmanDesktop").as_deref(),
            Some("io.podman_desktop.PodmanDesktop")
        );
        assert_eq!(program("/usr/bin/snap run code").as_deref(), Some("code"));
        // Interpreters: the script is the program.
        assert_eq!(program("java -jar /home/u/tools/foo.jar").as_deref(), Some("/home/u/tools/foo.jar"));
        assert_eq!(program("/usr/bin/env python3 -u /opt/x/app.py %U").as_deref(), Some("/opt/x/app.py"));
        assert_eq!(program("sh -c \"cd /home/u/proj && ./run\""), None);
        assert_eq!(program("python3 app.py"), None);
        assert_eq!(program("python3 -m http.server"), None);
    }
}
