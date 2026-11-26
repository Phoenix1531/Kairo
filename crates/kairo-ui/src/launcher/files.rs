//! The launcher's file search: names of the files and folders in the home
//! folder, gathered in the background each time the launcher opens.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gtk::glib;

/// Enough for a large home folder; past it the walk stops.
const MAX_ENTRIES: usize = 400_000;
const MAX_DEPTH: usize = 10;
/// Folders full of files nobody opens by name.
const SKIP: [&str; 9] =
    ["node_modules", "target", "__pycache__", "venv", "site-packages", "snap", "build", "dist", "vendor"];

#[derive(Default)]
struct Index {
    entries: Arc<Vec<Entry>>,
    walking: bool,
}

pub struct Entry {
    pub path: PathBuf,
    /// The file name, lowercase, for matching.
    pub key: String,
}

static INDEX: Mutex<Option<Index>> = Mutex::new(None);

/// Starts a fresh walk of `home` unless one is running; until it finishes
/// searches use the last one. `done` runs on the main thread after.
pub fn refresh(home: PathBuf, done: fn()) {
    {
        let mut index = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        let index = index.get_or_insert_with(Index::default);
        if index.walking {
            return;
        }
        index.walking = true;
    }
    std::thread::spawn(move || {
        let entries = Arc::new(walk(&home));
        let mut index = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = index.as_mut() {
            index.entries = entries;
            index.walking = false;
        }
        glib::MainContext::default().invoke(done);
    });
}

/// Up to `limit` files whose names contain every word of `query`, names
/// starting with it first, then shortest paths.
pub fn search(query: &str, limit: usize) -> Vec<PathBuf> {
    let entries = match INDEX.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(index) => index.entries.clone(),
        None => return Vec::new(),
    };
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(bool, usize, &Entry)> = entries
        .iter()
        .filter(|e| words.iter().all(|w| e.key.contains(w)))
        .map(|e| (!e.key.starts_with(words[0]), e.path.as_os_str().len(), e))
        .collect();
    found.sort_by_key(|(later, len, _)| (*later, *len));
    found.into_iter().take(limit).map(|(_, _, e)| e.path.clone()).collect()
}

fn walk(home: &Path) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut stack = vec![(home.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Hidden files are settings, not documents.
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < MAX_DEPTH && !SKIP.contains(&name.as_str()) {
                stack.push((entry.path(), depth + 1));
            }
            entries.push(Entry { path: entry.path(), key: name.to_lowercase() });
            if entries.len() >= MAX_ENTRIES {
                return entries;
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_and_finds() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Documents/Taxes")).unwrap();
        std::fs::create_dir_all(home.path().join(".config/secret")).unwrap();
        std::fs::create_dir_all(home.path().join("code/node_modules/pkg")).unwrap();
        std::fs::write(home.path().join("Documents/Taxes/tax return 2026.pdf"), "").unwrap();
        let entries = walk(home.path());
        let names: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        assert!(names.contains(&"tax return 2026.pdf"));
        assert!(names.contains(&"node_modules"));
        assert!(!names.contains(&"secret") && !names.contains(&"pkg"));
        assert!(names.contains(&"taxes"));
    }
}
