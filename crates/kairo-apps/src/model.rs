//! What a scan finds.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Apt,
    Snap,
    Flatpak,
    AppImage,
    /// Installed some other way (a script, a tarball in `/opt`).
    Other,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Apt => "apt",
            Source::Snap => "Snap",
            Source::Flatpak => "Flatpak",
            Source::AppImage => "AppImage",
            Source::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// Part of the operating system or desktop; not offered for removal.
    System,
    /// Came with the distribution, but optional.
    Preinstalled,
    /// Installed by someone on this computer.
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// The app itself: a `.snap` file, a Flatpak deployment, an AppImage.
    Program,
    Config,
    Data,
    Cache,
    State,
    /// A menu entry (`.desktop` file).
    Launcher,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Program => "Program",
            Kind::Config => "Settings",
            Kind::Data => "Data",
            Kind::Cache => "Cache",
            Kind::State => "State",
            Kind::Launcher => "Menu entry",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub path: PathBuf,
    pub kind: Kind,
    /// Disk usage, filled in by the scan.
    pub bytes: u64,
    /// Newest modification inside (seconds since the epoch; 0 if unknown).
    pub modified: i64,
    /// Not all of it was readable; `bytes` is a lower bound.
    pub partial: bool,
    /// The user owns it and may move it to the Trash.
    pub trashable: bool,
}

impl Location {
    pub fn new(path: PathBuf, kind: Kind, trashable: bool) -> Location {
        Location { path, kind, bytes: 0, modified: 0, partial: false, trashable }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Removal {
    /// A package-manager command, for the user to run in a terminal: it
    /// needs administrator rights and the package manager's own checks.
    Command {
        command: String,
        /// Other installed packages the command removes too.
        also_removes: Vec<String>,
    },
    /// Everything is in the home folder: moving it to the Trash removes it.
    Trash,
    /// Part of the system.
    Protected { reason: String },
    /// Kairo can't tell how it was installed.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// Stable across scans: `apt:vlc`, `snap:code`, `appimage:/path`.
    pub key: String,
    pub name: String,
    pub icon: Option<String>,
    pub source: Source,
    pub origin: Origin,
    pub version: Option<String>,
    /// The program's size: the packages' installed size, the snap's or
    /// Flatpak's files, the AppImage.
    pub program_bytes: u64,
    pub locations: Vec<Location>,
    pub removal: Removal,
    /// What its package manager calls it: the apt packages that make it up,
    /// the snap, the Flatpak id.
    pub packages: Vec<String>,
    /// Menu names and ids, for search.
    pub aliases: Vec<String>,
}

impl App {
    /// Settings, data, caches: everything but the program.
    pub fn data_bytes(&self) -> u64 {
        self.locations.iter().filter(|l| l.kind != Kind::Program).map(|l| l.bytes).sum()
    }

    pub fn total_bytes(&self) -> u64 {
        self.program_bytes + self.data_bytes()
    }

    pub fn data(&self) -> impl Iterator<Item = &Location> {
        self.locations.iter().filter(|l| l.kind != Kind::Program && l.kind != Kind::Launcher)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// An apt package removed without purging (`rc`): its settings remain.
    RemovedPackage { package: String },
    RemovedSnap { name: String },
    RemovedFlatpak { id: String },
    /// A menu entry whose program no longer exists.
    BrokenLauncher { program: String },
    /// Nothing installed matches the folder's name. A best guess: the app
    /// may have been removed, or installed in a way Kairo can't see.
    Unrecognised,
}

impl Reason {
    /// Whether the evidence is definite rather than a name heuristic.
    pub fn is_certain(&self) -> bool {
        !matches!(self, Reason::Unrecognised)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftover {
    pub key: String,
    pub title: String,
    pub reason: Reason,
    pub locations: Vec<Location>,
    /// For what can't go to the Trash (files outside the home folder).
    pub command: Option<String>,
}

impl Leftover {
    pub fn bytes(&self) -> u64 {
        self.locations.iter().map(|l| l.bytes).sum()
    }

    pub fn modified(&self) -> i64 {
        self.locations.iter().map(|l| l.modified).max().unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub locations: Vec<Location>,
    pub cleanup: Option<String>,
}

impl Tool {
    pub fn bytes(&self) -> u64 {
        self.locations.iter().map(|l| l.bytes).sum()
    }
}

/// Shared runtimes of one packaging system (snap bases, Flatpak platforms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runtimes {
    pub source: Source,
    pub count: usize,
    pub bytes: u64,
    /// Runtimes nothing uses any more.
    pub unused: Vec<String>,
    /// Removes the unused ones.
    pub command: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    /// Seconds since the epoch.
    pub finished_at: i64,
    pub apps: Vec<App>,
    pub leftovers: Vec<Leftover>,
    pub tools: Vec<Tool>,
    pub runtimes: Vec<Runtimes>,
}

impl Scan {
    /// Every location of `path`'s owner, for updating after a Trash.
    pub fn remove_location(&mut self, path: &Path) {
        for app in &mut self.apps {
            app.locations.retain(|l| l.path != path);
        }
        for leftover in &mut self.leftovers {
            leftover.locations.retain(|l| l.path != path);
        }
        self.leftovers.retain(|l| !l.locations.is_empty() || l.command.is_some());
        for tool in &mut self.tools {
            tool.locations.retain(|l| l.path != path);
        }
    }
}

/// Shell-quotes a path or argument for a copied command.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:+@=".contains(c)) {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}
