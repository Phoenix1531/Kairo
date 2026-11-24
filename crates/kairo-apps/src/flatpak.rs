//! Flatpak apps and runtimes, read from the installations' directories.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flatpak {
    /// `io.podman_desktop.PodmanDesktop`
    pub id: String,
    /// Installed for this user only (`flatpak --user`).
    pub user: bool,
    /// `/var/lib/flatpak/app/<id>`: every deployed branch and commit.
    pub dir: PathBuf,
    /// `org.freedesktop.Platform/x86_64/25.08`
    pub runtime: Option<String>,
}

pub struct Paths {
    pub system: PathBuf,
    pub user: PathBuf,
}

impl Paths {
    pub fn new(home: &Path) -> Paths {
        Paths {
            system: PathBuf::from("/var/lib/flatpak"),
            user: home.join(".local/share/flatpak"),
        }
    }
}

pub fn apps(paths: &Paths) -> Vec<Flatpak> {
    let mut apps = Vec::new();
    for (root, user) in [(&paths.system, false), (&paths.user, true)] {
        let Ok(dir) = fs::read_dir(root.join("app")) else {
            continue;
        };
        for entry in dir.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            let metadata = fs::read_to_string(entry.path().join("current/active/metadata")).unwrap_or_default();
            apps.push(Flatpak {
                runtime: metadata_value(&metadata, "Application", "runtime"),
                id,
                user,
                dir: entry.path(),
            });
        }
    }
    apps.sort_by(|a, b| a.id.cmp(&b.id));
    apps
}

/// Every runtime directory (`<installation>/runtime/<id>`).
pub fn runtimes(paths: &Paths) -> Vec<PathBuf> {
    [&paths.system, &paths.user]
        .iter()
        .filter_map(|root| fs::read_dir(root.join("runtime")).ok())
        .flat_map(|dir| dir.flatten().map(|e| e.path()))
        .collect()
}

pub fn data_dir(home: &Path, id: &str) -> PathBuf {
    home.join(".var/app").join(id)
}

fn metadata_value(text: &str, group: &str, key: &str) -> Option<String> {
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == format!("[{group}]");
        } else if in_group {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_installations() {
        let root = tempfile::tempdir().unwrap();
        let active = root.path().join("sys/app/org.example.App/current/active");
        fs::create_dir_all(&active).unwrap();
        fs::write(
            active.join("metadata"),
            "[Application]\nname=org.example.App\nruntime=org.gnome.Platform/x86_64/47\n[Context]\nshared=network\n",
        )
        .unwrap();
        fs::create_dir_all(root.path().join("user/app/com.example.Mine")).unwrap();
        fs::create_dir_all(root.path().join("sys/runtime/org.gnome.Platform")).unwrap();
        let paths = Paths { system: root.path().join("sys"), user: root.path().join("user") };
        let apps = apps(&paths);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].id, "com.example.Mine");
        assert!(apps[0].user);
        assert_eq!(apps[1].runtime.as_deref(), Some("org.gnome.Platform/x86_64/47"));
        assert_eq!(runtimes(&paths).len(), 1);
    }
}
