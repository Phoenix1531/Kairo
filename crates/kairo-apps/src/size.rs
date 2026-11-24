//! Disk usage of a file or directory tree, as `du` counts it.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Bytes allocated on disk (sparse files and small files counted as
    /// stored; hard links once).
    pub bytes: u64,
    /// Newest modification time inside, in seconds since the epoch.
    pub modified: i64,
    /// Some of it couldn't be read, so `bytes` is a lower bound.
    pub partial: bool,
}

/// Walks `path` without following symlinks or crossing into other
/// filesystems (a mounted snap, a network share).
pub fn usage(path: &Path) -> Usage {
    let mut usage = Usage::default();
    let Ok(meta) = fs::symlink_metadata(path) else {
        usage.partial = true;
        return usage;
    };
    let device = meta.dev();
    let mut links = HashSet::new();
    let mut stack = vec![(path.to_owned(), meta)];
    while let Some((path, meta)) = stack.pop() {
        if meta.nlink() > 1 && !meta.is_dir() && !links.insert(meta.ino()) {
            continue;
        }
        usage.bytes += meta.blocks() * 512;
        usage.modified = usage.modified.max(meta.mtime());
        if !meta.is_dir() || meta.dev() != device {
            continue;
        }
        let Ok(dir) = fs::read_dir(&path) else {
            usage.partial = true;
            continue;
        };
        for entry in dir.flatten() {
            match entry.metadata() {
                Ok(meta) => stack.push((entry.path(), meta)),
                Err(_) => usage.partial = true,
            }
        }
    }
    usage
}

/// [`usage`] of many paths, spread over the CPU's cores.
pub fn usages(paths: &[PathBuf]) -> Vec<Usage> {
    let results = Mutex::new(vec![Usage::default(); paths.len()]);
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(paths.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(i) else { break };
                    let u = usage(path);
                    results.lock().unwrap_or_else(|e| e.into_inner())[i] = u;
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_hard_links_once_and_skips_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let data = vec![7u8; 64 * 1024];
        fs::write(dir.path().join("a"), &data).unwrap();
        fs::hard_link(dir.path().join("a"), dir.path().join("b")).unwrap();
        std::os::unix::fs::symlink("/usr", dir.path().join("usr")).unwrap();
        let u = usage(dir.path());
        assert!(u.bytes >= 64 * 1024 && u.bytes < 2 * 64 * 1024, "{}", u.bytes);
        assert!(!u.partial);
        assert!(u.modified > 0);
        assert!(usage(&dir.path().join("missing")).partial);
        let both = usages(&[dir.path().join("a"), dir.path().to_owned()]);
        assert!(both[0].bytes >= 64 * 1024);
        assert_eq!(both[1], u);
    }
}
