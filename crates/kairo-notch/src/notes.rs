//! Notes, each a title, a checklist and free text, kept in
//! `$XDG_DATA_HOME/kairo/notes.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub title: String,
    pub todos: Vec<Todo>,
    pub text: String,
    pub pinned: bool,
    /// Last edit, Unix seconds.
    pub edited: i64,
}

impl Note {
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty() && self.text.trim().is_empty() && self.todos.is_empty()
    }

    /// The title, else the first line of text, else "Untitled".
    pub fn name(&self) -> &str {
        let title = self.title.trim();
        if !title.is_empty() {
            return title;
        }
        self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Untitled")
    }

    pub fn add(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.todos.push(Todo { text: text.to_owned(), done: false });
        }
    }

    pub fn done(&self) -> usize {
        self.todos.iter().filter(|t| t.done).count()
    }

    pub fn words(&self) -> usize {
        let todos: usize = self.todos.iter().map(|t| t.text.split_whitespace().count()).sum();
        self.title.split_whitespace().count() + self.text.split_whitespace().count() + todos
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    pub notes: Vec<Note>,
    /// The single list and note of the first version, read once and
    /// turned into a note.
    #[serde(skip_serializing)]
    todos: Vec<Todo>,
    #[serde(skip_serializing)]
    text: String,
}

impl Notes {
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("dev", "kairo", "kairo").map(|d| d.data_dir().join("notes.json"))
    }

    /// What's saved at `path`; nothing yet, or unreadable, is empty.
    pub fn load(path: &Path) -> Notes {
        let mut notes: Notes =
            std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        if !notes.todos.is_empty() || !notes.text.trim().is_empty() {
            let edited = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            notes.notes.insert(
                0,
                Note {
                    title: "Notes".into(),
                    todos: std::mem::take(&mut notes.todos),
                    text: std::mem::take(&mut notes.text),
                    pinned: true,
                    edited,
                },
            );
        }
        notes
    }

    /// Writes beside `path` first, so a crash never leaves half a file.
    /// Empty notes aren't kept.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let kept = Notes { notes: self.notes.iter().filter(|n| !n.is_empty()).cloned().collect(), ..Notes::default() };
        let temp = path.with_extension("json.new");
        std::fs::write(&temp, serde_json::to_vec_pretty(&kept)?)?;
        std::fs::rename(&temp, path)
    }

    /// Indexes in the order shown: pinned first, then the latest edits.
    pub fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.notes.len()).collect();
        order.sort_by_key(|&i| (!self.notes[i].pinned, -self.notes[i].edited));
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_skips_empty_notes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kairo/notes.json");
        assert_eq!(Notes::load(&path), Notes::default());
        let mut note = Note { title: "Launch".into(), edited: 5, ..Note::default() };
        note.add("  review copy ");
        note.add("   ");
        note.add("tell the team");
        note.todos[0].done = true;
        let notes = Notes { notes: vec![note, Note::default()], ..Notes::default() };
        notes.save(&path).unwrap();
        let back = Notes::load(&path);
        assert_eq!(back.notes, notes.notes[..1]);
        assert_eq!((back.notes[0].done(), back.notes[0].words()), (1, 6));
    }

    #[test]
    fn reads_the_first_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        std::fs::write(&path, r#"{"todos":[{"text":"milk","done":false}],"text":"ideas"}"#).unwrap();
        let notes = Notes::load(&path);
        assert_eq!(notes.notes.len(), 1);
        assert_eq!((notes.notes[0].name(), notes.notes[0].text.as_str(), notes.notes[0].pinned), ("Notes", "ideas", true));
    }

    #[test]
    fn orders_pinned_then_latest() {
        let n = |pinned, edited| Note { title: "x".into(), pinned, edited, ..Note::default() };
        let notes = Notes { notes: vec![n(false, 1), n(true, 0), n(false, 9)], ..Notes::default() };
        assert_eq!(notes.order(), [1, 2, 0]);
    }
}
