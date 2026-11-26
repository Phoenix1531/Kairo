//! Disk usage of a file or directory tree, as `du` counts it.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// [`usage`] of many paths. The CPU's cores share out every folder's
/// subfolders, so one huge tree (`~/.npm`) doesn't leave the rest waiting.
pub fn usages(paths: &[PathBuf]) -> Vec<Usage> {
    struct Work {
        /// Folders to read: which path they count toward, the folder, and
        /// that path's filesystem.
        queue: Vec<(usize, PathBuf, u64)>,
        /// Workers reading a folder, which may add more.
        busy: usize,
        results: Vec<Usage>,
        links: HashSet<(usize, u64, u64)>,
    }
    let mut work = Work { queue: Vec::new(), busy: 0, results: vec![Usage::default(); paths.len()], links: HashSet::new() };
    for (i, path) in paths.iter().enumerate() {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                add(&mut work.results[i], &meta);
                if meta.is_dir() {
                    work.queue.push((i, path.clone(), meta.dev()));
                }
            }
            Err(_) => work.results[i].partial = true,
        }
    }
    fn add(usage: &mut Usage, meta: &fs::Metadata) {
        usage.bytes += meta.blocks() * 512;
        usage.modified = usage.modified.max(meta.mtime());
    }

    let work = Mutex::new(work);
    let ready = std::sync::Condvar::new();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut guard = work.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    let Some((i, dir, device)) = guard.queue.pop() else {
                        if guard.busy == 0 {
                            ready.notify_all();
                            return;
                        }
                        guard = ready.wait(guard).unwrap_or_else(|e| e.into_inner());
                        continue;
                    };
                    guard.busy += 1;
                    drop(guard);
                    // Read the folder unlocked, then add it up in one go.
                    let mut found = Usage::default();
                    let mut subdirs = Vec::new();
                    let mut linked = Vec::new();
                    match fs::read_dir(&dir) {
                        Ok(entries) => {
                            for entry in entries.flatten() {
                                let Ok(meta) = entry.metadata() else {
                                    found.partial = true;
                                    continue;
                                };
                                if meta.nlink() > 1 && !meta.is_dir() {
                                    linked.push(meta);
                                    continue;
                                }
                                add(&mut found, &meta);
                                // Don't cross into other filesystems (a mounted
                                // snap, a network share).
                                if meta.is_dir() && meta.dev() == device {
                                    subdirs.push(entry.path());
                                }
                            }
                        }
                        Err(_) => found.partial = true,
                    }
                    guard = work.lock().unwrap_or_else(|e| e.into_inner());
                    for meta in linked {
                        // Hard links count once per path measured.
                        if guard.links.insert((i, meta.dev(), meta.ino())) {
                            add(&mut found, &meta);
                        }
                    }
                    let total = &mut guard.results[i];
                    total.bytes += found.bytes;
                    total.modified = total.modified.max(found.modified);
                    total.partial |= found.partial;
                    let more = !subdirs.is_empty();
                    guard.queue.extend(subdirs.into_iter().map(|d| (i, d, device)));
                    guard.busy -= 1;
                    if more {
                        ready.notify_all();
                    }
                }
            });
        }
    });
    work.into_inner().unwrap_or_else(|e| e.into_inner()).results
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
