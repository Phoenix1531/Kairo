//! The last scan, shown at once next time while a fresh one runs, and the
//! folders the user said aren't leftovers.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::Scan;

/// `~/.local/share/kairo`
pub fn dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "kairo", "kairo").map(|d| d.data_dir().to_owned())
}

pub fn load_scan(dir: &Path) -> Option<Scan> {
    serde_json::from_slice(&fs::read(dir.join("app-scan.json")).ok()?).ok()
}

pub fn save_scan(dir: &Path, scan: &Scan) -> std::io::Result<()> {
    write_atomic(&dir.join("app-scan.json"), &serde_json::to_vec(scan)?)
}

/// Leftover keys the user marked "Not a leftover".
pub fn load_ignored(dir: &Path) -> BTreeSet<String> {
    fs::read(dir.join("app-ignored.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_ignored(dir: &Path, ignored: &BTreeSet<String>) -> std::io::Result<()> {
    write_atomic(&dir.join("app-ignored.json"), &serde_json::to_vec_pretty(ignored)?)
}

/// `apt-get -s autoremove`'s answer, kept with the package state it was
/// worked out from: apt takes seconds to reach it, and it only changes when
/// packages do.
#[derive(serde::Serialize, serde::Deserialize)]
struct Autoremove {
    stamp: String,
    packages: Vec<String>,
}

pub fn load_autoremove(dir: &Path, stamp: &str) -> Option<Vec<String>> {
    let saved: Autoremove = serde_json::from_slice(&fs::read(dir.join("apt-autoremove.json")).ok()?).ok()?;
    (saved.stamp == stamp).then_some(saved.packages)
}

pub fn save_autoremove(dir: &Path, stamp: &str, packages: &[String]) -> std::io::Result<()> {
    let saved = Autoremove { stamp: stamp.to_owned(), packages: packages.to_vec() };
    write_atomic(&dir.join("apt-autoremove.json"), &serde_json::to_vec(&saved)?)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_scan(dir.path()).is_none());
        let scan = Scan { finished_at: 42, ..Scan::default() };
        save_scan(dir.path(), &scan).unwrap();
        assert_eq!(load_scan(dir.path()), Some(scan));
        let ignored: BTreeSet<String> = ["path:/home/x/.config/foo".to_owned()].into();
        save_ignored(dir.path(), &ignored).unwrap();
        assert_eq!(load_ignored(dir.path()), ignored);
        let unused = vec!["libfoo1".to_owned()];
        save_autoremove(dir.path(), "a", &unused).unwrap();
        assert_eq!(load_autoremove(dir.path(), "a"), Some(unused));
        assert_eq!(load_autoremove(dir.path(), "b"), None);
    }
}
