//! Power Rename (docs/PLAN.md §4): works out new names for many files at
//! once, flags the ones that can't be used, and renames them without ever
//! overwriting a file, including swaps (a → b, b → a). Every batch can be
//! undone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use regex::{Regex, RegexBuilder};

/// Which part of a file name the rules change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Part {
    /// The name before the extension.
    #[default]
    Name,
    Extension,
    /// The whole file name.
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
    /// Every Word Capitalised.
    Title,
    /// Only the first letter capitalised.
    Sentence,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rules {
    /// Text to look for; empty replaces the whole part.
    pub find: String,
    /// What it becomes. `{n}` numbers the files (`{n:3}` pads to 001),
    /// `{name}` is the original name, `{date}` the modified date.
    pub replace: String,
    pub regex: bool,
    pub match_case: bool,
    pub part: Part,
    pub case: Case,
    /// The number `{n}` starts at.
    pub start: u64,
}

/// A file to rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    /// Its modified date as `{date}` shows it (2026-11-25).
    pub date: String,
}

/// Why a file can't take its new name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Empty,
    /// Contains `/` or a NUL byte.
    Invalid,
    /// Two files would get the same name.
    Duplicate,
    /// Another file already has it.
    Exists,
}

impl Problem {
    pub fn describe(self) -> &'static str {
        match self {
            Problem::Empty => "The new name is empty",
            Problem::Invalid => "Names can't contain /",
            Problem::Duplicate => "Another file gets the same name",
            Problem::Exists => "A file with this name already exists",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub from: PathBuf,
    pub to: PathBuf,
    pub problem: Option<Problem>,
}

impl Change {
    pub fn changes(&self) -> bool {
        self.from != self.to
    }

    /// Will be renamed by [`apply`].
    pub fn ready(&self) -> bool {
        self.changes() && self.problem.is_none()
    }
}

/// The regex didn't compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPattern(pub String);

/// New names for `files`, in order. `exists` says whether a path is taken
/// on disk (`Path::exists` outside tests).
pub fn plan(files: &[File], rules: &Rules, exists: impl Fn(&Path) -> bool) -> Result<Vec<Change>, BadPattern> {
    let pattern = pattern(rules)?;
    let mut changes: Vec<Change> = files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let number = rules.start + i as u64;
            let new = rename(&name, rules, pattern.as_ref(), number, &file.date);
            let problem = if new.is_empty() || new == "." || new == ".." {
                Some(Problem::Empty)
            } else if new.contains(['/', '\0']) {
                Some(Problem::Invalid)
            } else {
                None
            };
            Change { from: file.path.clone(), to: file.path.with_file_name(&new), problem }
        })
        .collect();

    // Names that would clash. Files leaving a name free it for another.
    let leaving: HashSet<PathBuf> = changes.iter().filter(|c| c.ready()).map(|c| c.from.clone()).collect();
    let mut count: HashMap<PathBuf, usize> = HashMap::new();
    for change in &changes {
        // A file that keeps its name (or can't change it) still holds it.
        let held = if change.ready() { &change.to } else { &change.from };
        *count.entry(held.clone()).or_default() += 1;
    }
    for change in changes.iter_mut().filter(|c| c.ready()) {
        if count[&change.to] > 1 {
            change.problem = Some(Problem::Duplicate);
        } else if !leaving.contains(&change.to) && !same_file_new_case(change) && exists(&change.to) {
            change.problem = Some(Problem::Exists);
        }
    }
    Ok(changes)
}

// On a case-insensitive disk "a.txt" → "A.txt" finds itself.
fn same_file_new_case(change: &Change) -> bool {
    change.from.to_string_lossy().to_lowercase() == change.to.to_string_lossy().to_lowercase()
}

fn pattern(rules: &Rules) -> Result<Option<Regex>, BadPattern> {
    if rules.find.is_empty() {
        return Ok(None);
    }
    let source = if rules.regex { rules.find.clone() } else { regex::escape(&rules.find) };
    RegexBuilder::new(&source)
        .case_insensitive(!rules.match_case)
        .build()
        .map(Some)
        .map_err(|e| BadPattern(e.to_string()))
}

/// One file name, renamed.
fn rename(name: &str, rules: &Rules, pattern: Option<&Regex>, number: u64, date: &str) -> String {
    // Hidden files (".bashrc") have no extension.
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], Some(&name[dot + 1..])),
        _ => (name, None),
    };
    let tokens = |text: &str| expand(text, stem, number, date);
    let change = |part: &str| -> String {
        let replaced = match pattern {
            None if rules.replace.is_empty() => part.to_owned(),
            None => tokens(&rules.replace),
            Some(re) => {
                let replace = tokens(&rules.replace);
                if rules.regex {
                    re.replace_all(part, replace.as_str()).into_owned()
                } else {
                    re.replace_all(part, regex::NoExpand(&replace)).into_owned()
                }
            }
        };
        recase(&replaced, rules.case)
    };
    match (rules.part, ext) {
        (Part::Name, Some(ext)) => format!("{}.{ext}", change(stem)),
        (Part::Name | Part::Both, None) => change(name),
        (Part::Extension, Some(ext)) => {
            let ext = change(ext);
            if ext.is_empty() { stem.to_owned() } else { format!("{stem}.{ext}") }
        }
        (Part::Extension, None) => name.to_owned(),
        (Part::Both, Some(_)) => change(name),
    }
}

/// Fills in `{n}`, `{n:3}`, `{name}` and `{date}`; anything else stays.
fn expand(text: &str, stem: &str, number: u64, date: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let token = &after[..close];
        match token {
            "n" => out.push_str(&number.to_string()),
            "name" => out.push_str(stem),
            "date" => out.push_str(date),
            _ => match token.strip_prefix("n:").and_then(|w| w.parse::<usize>().ok()) {
                Some(width) => out.push_str(&format!("{number:0width$}", width = width.min(12))),
                None => out.push_str(&rest[open..open + close + 2]),
            },
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

fn recase(text: &str, case: Case) -> String {
    match case {
        Case::Keep => text.to_owned(),
        Case::Lower => text.to_lowercase(),
        Case::Upper => text.to_uppercase(),
        Case::Title => {
            let mut out = String::with_capacity(text.len());
            let mut start = true;
            for c in text.chars() {
                if start {
                    out.extend(c.to_uppercase());
                } else {
                    out.extend(c.to_lowercase());
                }
                start = !c.is_alphanumeric() && c != '\'';
            }
            out
        }
        Case::Sentence => {
            let lower = text.to_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => lower,
            }
        }
    }
}

/// What [`apply`] did: the renames made, to undo with [`undo`], and the
/// files it couldn't rename.
#[derive(Debug, Default)]
pub struct Outcome {
    pub done: Vec<(PathBuf, PathBuf)>,
    pub failed: Vec<(PathBuf, String)>,
}

/// Renames every ready change. Each file first moves to a temporary name
/// beside it, so swaps and chains (a → b → c) work, then to its new name,
/// which is never overwritten.
pub fn apply(changes: &[Change]) -> Outcome {
    let pairs: Vec<(PathBuf, PathBuf)> =
        changes.iter().filter(|c| c.ready()).map(|c| (c.from.clone(), c.to.clone())).collect();
    move_all(&pairs)
}

/// Puts back what [`apply`] renamed.
pub fn undo(done: &[(PathBuf, PathBuf)]) -> Outcome {
    let pairs: Vec<(PathBuf, PathBuf)> = done.iter().map(|(from, to)| (to.clone(), from.clone())).collect();
    move_all(&pairs)
}

fn move_all(pairs: &[(PathBuf, PathBuf)]) -> Outcome {
    let mut outcome = Outcome::default();
    let id = std::process::id();
    // Step 1: out of the way.
    let mut parked = Vec::new();
    for (i, (from, to)) in pairs.iter().enumerate() {
        let temp = from.with_file_name(format!(".kairo-rename-{id}-{i}"));
        match std::fs::rename(from, &temp) {
            Ok(()) => parked.push((from, temp, to)),
            Err(e) => outcome.failed.push((from.clone(), e.to_string())),
        }
    }
    // Step 2: into place, or back if the name was taken meanwhile.
    for (from, temp, to) in parked {
        let result = if to.symlink_metadata().is_ok() {
            Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
        } else {
            std::fs::rename(&temp, to)
        };
        match result {
            Ok(()) => outcome.done.push((from.clone(), to.clone())),
            Err(e) => {
                let back = std::fs::rename(&temp, from);
                let detail = match back {
                    Ok(()) => e.to_string(),
                    Err(_) => format!("{e}; it is now named {}", temp.display()),
                };
                outcome.failed.push((from.clone(), detail));
            }
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<File> {
        names.iter().map(|n| File { path: PathBuf::from("/d").join(n), date: "2026-11-25".to_owned() }).collect()
    }

    fn names(changes: &[Change]) -> Vec<String> {
        changes.iter().map(|c| c.to.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    fn rules(find: &str, replace: &str) -> Rules {
        Rules { find: find.into(), replace: replace.into(), start: 1, ..Rules::default() }
    }

    #[test]
    fn replaces_text_in_the_name_only() {
        let c = plan(&files(&["IMG cat.jpg", "img dog.JPG"]), &rules("img", "Photo"), |_| false).unwrap();
        assert_eq!(names(&c), ["Photo cat.jpg", "Photo dog.JPG"]);
        let mut r = rules("img", "Photo");
        r.match_case = true;
        let c = plan(&files(&["IMG cat.jpg", "img dog.jpg"]), &r, |_| false).unwrap();
        assert_eq!(names(&c), ["IMG cat.jpg", "Photo dog.jpg"]);
        assert!(!c[0].changes());
    }

    #[test]
    fn regex_groups_tokens_and_numbering() {
        let mut r = rules(r"(\d+)-(\d+)", "$2-$1");
        r.regex = true;
        assert_eq!(names(&plan(&files(&["10-20.txt"]), &r, |_| false).unwrap()), ["20-10.txt"]);
        // Empty find: the whole name is replaced.
        let r = rules("", "Trip {n:3} {date}");
        assert_eq!(
            names(&plan(&files(&["a.jpg", "b.jpg"]), &r, |_| false).unwrap()),
            ["Trip 001 2026-11-25.jpg", "Trip 002 2026-11-25.jpg"]
        );
        let r = rules("x", "{name}{unknown}{n");
        assert_eq!(names(&plan(&files(&["x.md"]), &r, |_| false).unwrap()), ["x{unknown}{n.md"]);
        // Plain mode doesn't treat $ specially.
        assert_eq!(names(&plan(&files(&["a.md"]), &rules("a", "$1"), |_| false).unwrap()), ["$1.md"]);
        assert!(plan(&files(&["a"]), &Rules { regex: true, ..rules("(", "") }, |_| false).is_err());
    }

    #[test]
    fn case_and_parts() {
        let mut r = rules("", "");
        r.case = Case::Title;
        assert_eq!(names(&plan(&files(&["my holiday_pics.JPG"]), &r, |_| false).unwrap()), ["My Holiday_Pics.JPG"]);
        r.case = Case::Lower;
        r.part = Part::Extension;
        assert_eq!(names(&plan(&files(&["A.JPG", ".bashrc"]), &r, |_| false).unwrap()), ["A.jpg", ".bashrc"]);
        r.case = Case::Sentence;
        r.part = Part::Both;
        assert_eq!(names(&plan(&files(&["HELLO World.TXT"]), &r, |_| false).unwrap()), ["Hello world.txt"]);
    }

    #[test]
    fn flags_problems() {
        let c = plan(&files(&["a.txt", "b.txt", "c.txt"]), &rules("[ab]", "x"), |_| false).unwrap();
        // Not a regex: nothing matches.
        assert!(c.iter().all(|c| !c.changes()));
        let mut r = rules("[ab]", "c");
        r.regex = true;
        let c = plan(&files(&["a.txt", "b.txt", "c.txt"]), &r, |_| false).unwrap();
        assert_eq!(c[0].problem, Some(Problem::Duplicate));
        assert_eq!(c[1].problem, Some(Problem::Duplicate));
        let c = plan(&files(&["a.txt"]), &rules("a", "z"), |p| p.ends_with("z.txt")).unwrap();
        assert_eq!(c[0].problem, Some(Problem::Exists));
        let c = plan(&files(&["a.txt"]), &rules("a", "x/y"), |_| false).unwrap();
        assert_eq!(c[0].problem, Some(Problem::Invalid));
        let c = plan(&files(&["a"]), &rules("a", ""), |_| false).unwrap();
        assert_eq!(c[0].problem, Some(Problem::Empty));
        // A name another file in the batch is leaving is free.
        let mut r = rules("a", "b");
        r.match_case = true;
        let c = plan(&files(&["a.txt", "b.txt"]), &Rules { find: "b".into(), replace: "c".into(), ..r.clone() }, |_| false).unwrap();
        assert!(c[1].ready());
        let c = plan(&files(&["a.txt", "b.txt"]), &r, |_| true).unwrap();
        // b.txt keeps its name, so a can't take it.
        assert_eq!(c[0].problem, Some(Problem::Duplicate));
    }

    #[test]
    fn applies_swaps_and_undoes() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (dir.path().join("a"), dir.path().join("b"), dir.path().join("c"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        std::fs::write(&c, "C").unwrap();
        let changes = [
            Change { from: a.clone(), to: b.clone(), problem: None },
            Change { from: b.clone(), to: a.clone(), problem: None },
        ];
        let out = apply(&changes);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "A");
        // Never overwrites: c is taken.
        let clash = [Change { from: a.clone(), to: c.clone(), problem: None }];
        let blocked = apply(&clash);
        assert_eq!(blocked.failed.len(), 1);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "C");
        let back = undo(&out.done);
        assert!(back.failed.is_empty());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "A");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }
}
