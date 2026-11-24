//! Which apps are open, so their files aren't removed from under them.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{App, Kind, Source};

/// A snapshot of the user's processes.
#[derive(Debug, Default)]
pub struct Running {
    /// App ids of the scopes processes run in: GNOME starts each app in
    /// `app-<id>-<n>.scope`, Flatpak in `app-flatpak-<id>-<n>.scope`; snaps
    /// are recorded as `snap:<name>`.
    scopes: HashSet<String>,
    /// Programs, for apps started some other way (a terminal).
    exes: HashSet<PathBuf>,
    /// The files of running AppImages (`APPIMAGE` in their environment).
    appimages: HashSet<PathBuf>,
}

impl Running {
    /// Reads `/proc`; other users' processes are skipped (unreadable).
    pub fn now() -> Running {
        let mut running = Running::default();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let dir = entry.path();
            if !entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Some(id) = fs::read_to_string(dir.join("cgroup")).ok().and_then(|c| scope_app(&c)) {
                running.scopes.insert(id);
            }
            if let Ok(exe) = fs::read_link(dir.join("exe")) {
                running.exes.insert(exe);
            }
            if let Ok(environ) = fs::read(dir.join("environ")) {
                for var in environ.split(|b| *b == 0) {
                    if let Some(path) = var.strip_prefix(b"APPIMAGE=") {
                        running.appimages.insert(PathBuf::from(String::from_utf8_lossy(path).into_owned()));
                    }
                }
            }
        }
        running
    }

    pub fn includes(&self, app: &App) -> bool {
        let id_open = |id: &str| self.scopes.contains(id.strip_suffix(".desktop").unwrap_or(id));
        if app.aliases.iter().chain(&app.packages).any(|id| id_open(id)) {
            return true;
        }
        if app.source == Source::Snap && app.packages.iter().any(|n| self.scopes.contains(&format!("snap:{n}"))) {
            return true;
        }
        let program_files = app.locations.iter().filter(|l| l.kind == Kind::Program).map(|l| &l.path);
        if app.source == Source::AppImage && program_files.clone().any(|p| self.appimages.contains(p)) {
            return true;
        }
        // A program, or anything in its own folder (Chrome's launcher script
        // starts /opt/google/chrome/chrome); shared bin folders don't count.
        let dirs: Vec<&Path> = app
            .programs
            .iter()
            .filter_map(|p| p.parent())
            .chain(program_files.filter(|_| app.source == Source::Other).map(PathBuf::as_path))
            .filter(|d| !is_shared_bin(d))
            .collect();
        self.exes.iter().any(|exe| app.programs.contains(exe) || dirs.iter().any(|d| exe.starts_with(d)))
    }
}

fn is_shared_bin(dir: &Path) -> bool {
    dir.ends_with("bin") || dir.ends_with("sbin") || dir.ends_with("games") || dir == Path::new("/")
}

/// The app id in a `/proc/<pid>/cgroup`'s scope, unescaped:
/// `…/app-gnome-google\x2dchrome-1234.scope` → `google-chrome`,
/// `…/snap.code.code-<uuid>.scope` → `snap:code`.
fn scope_app(cgroup: &str) -> Option<String> {
    let unit = cgroup.lines().last()?.rsplit('/').next()?.strip_suffix(".scope")?;
    if let Some(snap) = unit.strip_prefix("snap.") {
        return snap.split('.').next().map(|name| format!("snap:{name}"));
    }
    let id = unit.strip_prefix("app-")?;
    let id = id.strip_prefix("gnome-").or_else(|| id.strip_prefix("flatpak-")).unwrap_or(id);
    // The trailing `-<number>` (a pid or counter) isn't part of the id.
    let (id, n) = id.rsplit_once('-')?;
    n.bytes().all(|b| b.is_ascii_hexdigit()).then(|| unescape(id))
}

/// systemd's `\xNN` escapes.
fn unescape(s: &str) -> String {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'x') {
            if let Some(b) = s.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_scopes() {
        let line = |unit: &str| format!("0::/user.slice/user-1000.slice/user@1000.service/app.slice/{unit}\n");
        assert_eq!(scope_app(&line("app-com.google.Chrome-6641.scope")).as_deref(), Some("com.google.Chrome"));
        assert_eq!(scope_app(&line(r"app-gnome-google\x2dchrome-1234.scope")).as_deref(), Some("google-chrome"));
        assert_eq!(
            scope_app(&line("app-flatpak-io.podman_desktop.PodmanDesktop-88.scope")).as_deref(),
            Some("io.podman_desktop.PodmanDesktop")
        );
        assert_eq!(scope_app(&line("snap.code.code-3f2a.scope")).as_deref(), Some("snap:code"));
        assert_eq!(scope_app(&line("session-2.scope")), None);
        assert_eq!(scope_app(&line("app-gnome-session-manager.slice")), None);
    }

    #[test]
    fn matches_apps_by_scope_and_program_folder() {
        let mut running = Running::default();
        running.scopes.insert("com.google.Chrome".to_owned());
        running.exes.insert(PathBuf::from("/opt/vendor/tool/tool-bin"));
        running.exes.insert(PathBuf::from("/usr/bin/bash"));
        let app = |aliases: &[&str], programs: &[&str]| App {
            key: "k".into(),
            name: "n".into(),
            icon: None,
            source: Source::Apt,
            origin: crate::model::Origin::User,
            version: None,
            program_bytes: 0,
            locations: Vec::new(),
            removal: crate::model::Removal::Unknown,
            packages: Vec::new(),
            aliases: aliases.iter().map(|s| (*s).to_owned()).collect(),
            programs: programs.iter().map(PathBuf::from).collect(),
        };
        assert!(running.includes(&app(&["com.google.Chrome"], &[])));
        assert!(running.includes(&app(&[], &["/opt/vendor/tool/launcher.sh"])));
        // bash running doesn't make every /usr/bin app open.
        assert!(!running.includes(&app(&["vlc"], &["/usr/bin/vlc"])));
    }
}
