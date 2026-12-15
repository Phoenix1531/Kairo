//! Putting the sources together into apps, leftovers and tools.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::model::{App, Command, Kind, Leftover, Location, Origin, Reason, Removal, Runtimes, Scan, Source, Tool};
use crate::names::{self, Known};
use crate::{desktop, dpkg, flatpak, size, snap, tools};

/// Where everything is; [`Env::system`] for this computer, temporary
/// directories in tests.
pub struct Env {
    pub home: PathBuf,
    pub dpkg: PathBuf,
    pub snap: snap::Paths,
    pub flatpak: flatpak::Paths,
    pub desktop_dirs: Vec<PathBuf>,
    /// Where programs are looked up (the PATH and toolchains' bin folders).
    pub path_dirs: Vec<PathBuf>,
    pub opt: PathBuf,
    /// The distribution's name, for "Part of Ubuntu".
    pub os_name: String,
    /// `XDG_CURRENT_DESKTOP`, for which menu entries are visible.
    pub desktops: Vec<String>,
}

impl Env {
    pub fn system() -> Option<Env> {
        let home = directories::BaseDirs::new()?.home_dir().to_owned();
        let mut path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        // A desktop session's PATH misses what shells add.
        for dir in [".local/bin", "bin", ".cargo/bin", "go/bin", ".bun/bin", ".deno/bin", ".local/share/pnpm"] {
            path_dirs.push(home.join(dir));
        }
        if let Ok(versions) = fs::read_dir(home.join(".nvm/versions/node")) {
            path_dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
        }
        for dir in ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/usr/games", "/snap/bin"] {
            path_dirs.push(PathBuf::from(dir));
        }
        let mut seen = HashSet::new();
        path_dirs.retain(|d| seen.insert(d.clone()));
        Some(Env {
            dpkg: PathBuf::from("/var/lib/dpkg"),
            snap: snap::Paths::default(),
            flatpak: flatpak::Paths::new(&home),
            desktop_dirs: desktop::dirs(&home),
            path_dirs,
            opt: PathBuf::from("/opt"),
            os_name: os_name(),
            desktops: std::env::var("XDG_CURRENT_DESKTOP")
                .map(|d| d.split(':').map(str::to_owned).collect())
                .unwrap_or_default(),
            home,
        })
    }
}

fn os_name() -> String {
    fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("NAME="))
                .map(|v| v.trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| "the system".to_owned())
}

/// Unrecognised folders smaller than this aren't worth anyone's attention.
pub const MIN_UNRECOGNISED: u64 = 1024 * 1024;

/// Folders of the desktop itself, never an app's and never a leftover.
const SYSTEM_FOLDERS: &[&str] = &[
    "applications", "autostart", "backgrounds", "dconf", "desktop-directories", "dbus-1", "enchant", "environment.d",
    "evolution", "flatpak", "fontconfig", "fonts", "gnome-desktop-thumbnailer", "gnome-remote-desktop",
    "gnome-session", "gnome-settings-daemon", "gnome-shell", "goa-1.0", "grilo-plugins", "gstreamer-1.0",
    "gtk-2.0", "gtk-3.0", "gtk-4.0", "gvfs-metadata", "ibus", "icc", "icons", "kairo", "keyrings", "logs", "man",
    "menus", "mesa_shader_cache", "mesa_shader_cache_db", "mime", "nautilus", "pixmaps", "pulse", "sounds",
    "systemd", "themes", "thumbnails", "tracker3", "trash", "wireplumber", "xorg", "zeitgeist",
    // Home dot-folders of the shell and system.
    "cache", "config", "local", "var", "gnupg", "ssh", "pki", "gnome", "java", "dbus", "nv", "fltk",
];

/// Words too common in app names to tie a folder to an app.
const COMMON_WORDS: &[&str] = &[
    "desktop", "studio", "manager", "editor", "viewer", "player", "free", "online", "apps", "code", "tool",
    "tools", "client", "server", "settings", "media", "browser", "download", "downloader", "linux", "open",
    "office", "plus", "with", "your", "file", "files", "app", "launcher", "preferences", "center", "system",
];

/// Folders an app uses under a different name than any of its own.
const ALIASES: &[(&str, &str)] = &[("code", "vscode"), ("firefox", "mozilla"), ("codium", "vscodeoss")];

pub fn scan(env: &Env) -> Scan {
    // apt takes a couple of seconds to work this out; it runs alongside.
    let autoremove = env
        .dpkg
        .join("status")
        .exists()
        .then(|| {
            let dpkg = env.dpkg.clone();
            std::thread::spawn(move || unused_packages(&dpkg))
        });
    // Home folders are most of what gets measured, and they're known up
    // front: size them while the packages are worked out.
    let folders = home_folders(env);
    let early_paths: Vec<PathBuf> = folders.iter().map(|(p, _)| p.clone()).collect();
    let early = std::thread::spawn(move || {
        let usages = size::usages(&early_paths);
        early_paths.into_iter().zip(usages).collect::<HashMap<_, _>>()
    });
    let db = dpkg::Db::load(&env.dpkg);
    let snaps = snap::scan(&env.snap);
    let seeded = snap::seeded(&env.snap);
    let flatpaks = flatpak::apps(&env.flatpak);
    let entries = desktop::scan(&env.desktop_dirs);
    let opt_dirs: Vec<PathBuf> = fs::read_dir(&env.opt)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();

    // Which package owns each menu entry, its program, and each /opt folder.
    let programs: Vec<Option<PathBuf>> = entries
        .iter()
        .map(|e| e.exec.as_deref().and_then(|p| resolve(p, &env.path_dirs)))
        .collect();
    let mut wanted: HashSet<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
    for program in programs.iter().flatten() {
        wanted.insert(program.clone());
        if let Ok(real) = fs::canonicalize(program) {
            wanted.insert(real);
        }
    }
    wanted.extend(opt_dirs.iter().cloned());
    let owners = dpkg::owners(&env.dpkg, &wanted);

    let mut b = Builder::new(env);

    // Every menu entry, to the app it belongs to.
    for (entry, program) in entries.iter().zip(&programs) {
        // No program to go by (D-Bus-activated, inline shell code): it
        // can't be tied to an app, nor called broken.
        if entry.exec.is_none() {
            continue;
        }
        let target = classify(env, entry, program.as_deref(), &owners, &snaps, &flatpaks);
        let in_home = entry.path.starts_with(&env.home);
        match target {
            Target::Broken(program) => b.broken_launcher(entry, program, in_home),
            target => {
                // Whether the entry is the app's own rather than a user's
                // launcher that runs its program (a web app, an override).
                let own = !in_home || !matches!(target, Target::Apt(_) | Target::Snap(_) | Target::Flatpak(_));
                let shown = entry.shown_in(&env.desktops);
                let i = b.app_for(&target, &db, &snaps, &seeded, &flatpaks);
                b.add_entry(i, entry, own, shown, program.as_deref());
            }
        }
    }
    // Apps without a menu entry: command-line and service snaps, Flatpaks,
    // AppImages nobody made a launcher for, unpackaged /opt folders.
    for s in snaps.iter().filter(|s| !s.is_runtime()) {
        b.app_for(&Target::Snap(s.name.clone()), &db, &snaps, &seeded, &flatpaks);
    }
    for f in &flatpaks {
        b.app_for(&Target::Flatpak(f.id.clone()), &db, &snaps, &seeded, &flatpaks);
    }
    for image in find_appimages(&env.home) {
        b.app_for(&Target::AppImage(image), &db, &snaps, &seeded, &flatpaks);
    }
    for dir in opt_dirs.iter().filter(|d| !owners.contains_key(*d) && fs::read_dir(d).is_ok()) {
        b.app_for(&Target::Opt(dir.clone()), &db, &snaps, &seeded, &flatpaks);
    }

    // Everything installed, for recognising folders.
    let mut known = Known::default();
    for p in db.installed() {
        known.add(&p.name);
    }
    for s in &snaps {
        known.add(&s.name);
    }
    for f in &flatpaks {
        known.add(&f.id);
    }
    for e in &entries {
        known.add(&e.id);
        known.add(&e.name);
        for v in [&e.exec, &e.wm_class].into_iter().flatten() {
            known.add(v);
        }
    }
    for keys in &b.keys {
        for k in keys {
            known.add(k);
        }
    }
    // Each distinctive word of the user's apps' names: the GitHub Copilot
    // app may keep `~/.copilot`.
    for app in b.apps.iter().filter(|a| a.origin == Origin::User) {
        for word in names::words(&app.name) {
            if word.len() >= 4 && !COMMON_WORDS.contains(&word.as_str()) {
                known.add(&word);
            }
        }
    }
    for dir in &env.path_dirs {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            known.add(&entry.file_name().to_string_lossy());
        }
    }
    for dir in [".vscode", ".vscode-oss", ".vscode-server", ".cursor", ".windsurf"] {
        for entry in fs::read_dir(env.home.join(dir).join("extensions")).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let (publisher, extension) = name.split_once('.').unwrap_or((&name, ""));
            known.add(publisher);
            known.add(extension);
        }
    }

    // Developer tools claim their folders first.
    let mut tools = Vec::new();
    let mut claimed: HashSet<PathBuf> = HashSet::new();
    for toolchain in tools::TOOLCHAINS {
        let dirs = tools::present(&env.home, toolchain);
        if dirs.is_empty() {
            continue;
        }
        claimed.extend(dirs.iter().cloned());
        let has_program = toolchain.program.is_none_or(|p| env.path_dirs.iter().any(|d| d.join(p).exists()));
        tools.push(Tool {
            name: toolchain.name.to_owned(),
            locations: dirs.into_iter().map(|d| Location::new(d.clone(), kind_of(env, &d), true)).collect(),
            cleanup: toolchain.cleanup.filter(|_| has_program).map(str::to_owned),
        });
    }

    // Removed apt packages whose settings remain.
    let removed: Vec<&dpkg::Package> = db.packages.values().filter(|p| p.state == dpkg::State::ConfigFiles).collect();
    let removed_keys: Vec<(String, HashSet<String>)> = removed
        .iter()
        .map(|p| (p.name.clone(), names::identity_keys([p.name.as_str()])))
        .collect();

    // Home folders, to their app or as leftovers.
    let mut unrecognised = Vec::new();
    let mut matched_removed: HashMap<String, Vec<Location>> = HashMap::new();
    for (path, kind) in folders {
        if claimed.contains(&path) {
            continue;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let parent = path.parent().unwrap_or(Path::new(""));
        let location = Location::new(path.clone(), kind, true);
        if parent == env.home.join("snap") {
            match snaps.iter().find(|s| s.name == name) {
                Some(s) if !s.is_runtime() => b.attach(&format!("snap:{name}"), location),
                Some(_) => {}
                None => b.leftovers.push(Leftover {
                    key: format!("snap:{name}"),
                    title: name.clone(),
                    reason: Reason::RemovedSnap { name },
                    locations: vec![location],
                    command: None,
                    package_bytes: 0,
                }),
            }
            continue;
        }
        if parent == env.home.join(".var/app") {
            if flatpaks.iter().any(|f| f.id == name) {
                b.attach(&format!("flatpak:{name}"), location);
            } else {
                b.leftovers.push(Leftover {
                    key: format!("flatpak:{name}"),
                    title: name.clone(),
                    reason: Reason::RemovedFlatpak { id: name },
                    locations: vec![location],
                    command: None,
                    package_bytes: 0,
                });
            }
            continue;
        }
        if let Some(i) = b.keys.iter().position(|keys| names::attributes(&name, keys)) {
            b.apps[i].locations.push(location);
        } else if let Some((package, _)) = removed_keys.iter().find(|(_, keys)| names::attributes(&name, keys)) {
            matched_removed.entry(package.clone()).or_default().push(location);
        } else if !known.recognises(&name) {
            unrecognised.push(location);
        }
    }

    // Removed packages: one entry each for those that left home folders,
    // one for the rest (only system settings, which `apt purge` clears).
    let mut rest = Vec::new();
    for p in &removed {
        let conffiles = p
            .conffiles
            .iter()
            .filter(|f| f.exists())
            .map(|f| Location::new(f.clone(), Kind::Config, false));
        match matched_removed.remove(&p.name) {
            Some(mut locations) => {
                locations.extend(conffiles);
                b.leftovers.push(Leftover {
                    key: format!("apt:{}", p.name),
                    title: p.name.clone(),
                    reason: Reason::RemovedPackage { package: p.name.clone() },
                    locations,
                    command: Some(Command::root(vec![args(["apt-get", "purge", &p.name])])),
                    package_bytes: 0,
                });
            }
            None => rest.push((p.name.clone(), conffiles.collect::<Vec<_>>())),
        }
    }
    if !rest.is_empty() {
        rest.sort_by(|a, b| a.0.cmp(&b.0));
        let count = rest.len();
        b.leftovers.push(Leftover {
            key: "apt:~c".to_owned(),
            title: format!("{count} removed package{}", if count == 1 { "" } else { "s" }),
            reason: Reason::RemovedPackage {
                package: rest.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
            },
            locations: rest.into_iter().flat_map(|(_, l)| l).collect(),
            // `~c`: every package in the config-files state.
            command: Some(Command::root(vec![args(["apt-get", "purge", "~c"])])),
            package_bytes: 0,
        });
    }

    // Snap revisions kept to roll back to.
    let old: Vec<(&snap::Snap, &PathBuf, &str)> =
        snaps.iter().flat_map(|s| s.old_revisions().into_iter().map(move |(f, rev)| (s, f, rev))).collect();
    if !old.is_empty() {
        b.leftovers.push(Leftover {
            key: "snap:revisions".to_owned(),
            title: format!("{} old snap revision{}", old.len(), if old.len() == 1 { "" } else { "s" }),
            reason: Reason::OldSnapRevisions,
            locations: old.iter().map(|(_, f, _)| Location::new((*f).clone(), Kind::Program, false)).collect(),
            command: Some(Command::root(
                old.iter().map(|(s, _, rev)| args(["snap", "remove", &s.name, "--revision", rev])).collect(),
            )),
            package_bytes: 0,
        });
    }

    // Dependencies nothing needs any more, as apt itself works them out.
    if let Some(autoremove) = autoremove {
        match autoremove.join().unwrap_or_else(|_| Err(std::io::Error::other("crashed"))) {
            Ok(unused) if !unused.is_empty() => b.leftovers.push(Leftover {
                key: "apt:autoremove".to_owned(),
                title: format!("{} unused package{}", unused.len(), if unused.len() == 1 { "" } else { "s" }),
                package_bytes: unused
                    .iter()
                    .filter_map(|n| db.get_installed(n.split(':').next().unwrap_or(n)))
                    .map(|p| p.installed_size)
                    .sum(),
                reason: Reason::UnusedPackages { packages: unused },
                locations: Vec::new(),
                command: Some(Command::root(vec![args(["apt-get", "autoremove", "--purge"])])),
            }),
            Ok(_) => {}
            Err(e) => eprintln!("kairo-apps: apt-get -s autoremove: {e}"),
        }
    }

    let runtimes = runtimes(&snaps, &env.flatpak);
    let mut scan = Scan {
        finished_at: 0,
        apps: b.apps,
        leftovers: b.leftovers,
        tools,
        runtimes,
    };
    unrecognised.sort_by(|a, b| a.path.cmp(&b.path));
    for location in unrecognised {
        scan.leftovers.push(Leftover {
            key: format!("path:{}", location.path.display()),
            title: display_name(&location.path),
            reason: Reason::Unrecognised,
            locations: vec![location],
            command: None,
            package_bytes: 0,
        });
    }
    measure(&mut scan, early.join().unwrap_or_default());
    // Empty toolchain folders aren't worth a row.
    scan.tools.retain(|t| t.bytes() >= MIN_UNRECOGNISED);
    scan.leftovers
        .retain(|l| l.reason.is_certain() || l.bytes() >= MIN_UNRECOGNISED);
    scan.finished_at = now();
    scan
}

/// What `apt-get -s autoremove --purge` would remove, from the cache while
/// the installed packages and their auto-installed marks are unchanged.
fn unused_packages(dpkg: &Path) -> std::io::Result<Vec<String>> {
    let simulate = || dpkg::simulate(&args(["autoremove", "--purge"]));
    // Only the real system's answer is worth keeping.
    if dpkg != Path::new("/var/lib/dpkg") {
        return simulate();
    }
    let modified = |path: &str| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos())
    };
    let stamp = format!("{} {}", modified("/var/lib/dpkg/status"), modified("/var/lib/apt/extended_states"));
    let dir = crate::cache::dir();
    if let Some(hit) = dir.as_deref().and_then(|d| crate::cache::load_autoremove(d, &stamp)) {
        return Ok(hit);
    }
    let unused = simulate()?;
    if let Some(dir) = dir {
        let _ = crate::cache::save_autoremove(&dir, &stamp, &unused);
    }
    Ok(unused)
}

/// Fills in every location's size, in parallel, reusing `known` sizes.
fn measure(scan: &mut Scan, known: HashMap<PathBuf, size::Usage>) {
    let mut locations: Vec<&mut Location> = Vec::new();
    for app in &mut scan.apps {
        locations.extend(app.locations.iter_mut());
    }
    for leftover in &mut scan.leftovers {
        locations.extend(leftover.locations.iter_mut());
    }
    for tool in &mut scan.tools {
        locations.extend(tool.locations.iter_mut());
    }
    let paths: Vec<PathBuf> =
        locations.iter().map(|l| l.path.clone()).filter(|p| !known.contains_key(p)).collect();
    let mut usages: HashMap<PathBuf, size::Usage> = paths.iter().cloned().zip(size::usages(&paths)).collect();
    usages.extend(known);
    for location in locations {
        let usage = usages.get(&location.path).copied().unwrap_or_default();
        location.bytes = usage.bytes;
        location.modified = usage.modified;
        location.partial = usage.partial;
    }
    for app in &mut scan.apps {
        if app.source != Source::Apt {
            app.program_bytes = app.locations.iter().filter(|l| l.kind == Kind::Program).map(|l| l.bytes).sum();
        }
    }
}

fn runtimes(snaps: &[snap::Snap], flatpak: &flatpak::Paths) -> Vec<Runtimes> {
    let mut out = Vec::new();
    let snap_runtimes: Vec<&snap::Snap> = snaps.iter().filter(|s| s.is_runtime()).collect();
    if !snap_runtimes.is_empty() {
        let unused: Vec<String> = snap::unused_runtimes(snaps).iter().map(|s| s.name.clone()).collect();
        out.push(Runtimes {
            source: Source::Snap,
            count: snap_runtimes.len(),
            bytes: snap_runtimes
                .iter()
                .flat_map(|s| &s.files)
                .map(|f| size::usage(f).bytes)
                .sum(),
            command: (!unused.is_empty()).then(|| {
                Command::root(unused.iter().map(|n| args(["snap", "remove", "--purge", n])).collect())
            }),
            unused,
        });
    }
    let flatpak_runtimes = flatpak::runtimes(flatpak);
    if !flatpak_runtimes.is_empty() {
        out.push(Runtimes {
            source: Source::Flatpak,
            count: flatpak_runtimes.len(),
            bytes: size::usages(&flatpak_runtimes).iter().map(|u| u.bytes).sum(),
            // Flatpak knows which runtimes and extensions are in use.
            unused: Vec::new(),
            command: Some(Command::user(vec![args(["flatpak", "uninstall", "--unused"])])),
        });
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Apt(String),
    Snap(String),
    Flatpak(String),
    AppImage(PathBuf),
    /// An unpackaged folder in /opt.
    Opt(PathBuf),
    /// A program found nowhere else.
    Program(PathBuf),
    Broken(String),
}

fn classify(
    env: &Env,
    entry: &desktop::Entry,
    program: Option<&Path>,
    owners: &HashMap<PathBuf, String>,
    snaps: &[snap::Snap],
    flatpaks: &[flatpak::Flatpak],
) -> Target {
    let dir = entry.path.parent().unwrap_or(Path::new(""));
    if dir.ends_with("snapd/desktop/applications") {
        return match snap::name_from_desktop_id(&entry.id).filter(|n| snaps.iter().any(|s| s.name == *n)) {
            Some(name) => Target::Snap(name.to_owned()),
            None => Target::Broken(entry.id.clone()),
        };
    }
    let flatpak_of = |id: &str| {
        flatpaks
            .iter()
            .find(|f| id == f.id || id.starts_with(&format!("{}.", f.id)))
            .map(|f| Target::Flatpak(f.id.clone()))
    };
    if dir.ends_with("exports/share/applications") {
        return flatpak_of(&entry.id).unwrap_or_else(|| Target::Broken(entry.id.clone()));
    }
    if let Some(package) = owners.get(&entry.path) {
        return Target::Apt(package.clone());
    }
    let exec = entry.exec.as_deref().unwrap_or("");
    let Some(program) = program else {
        if let Some(target) = flatpak_of(exec) {
            return target;
        }
        if snaps.iter().any(|s| s.name == exec) {
            return Target::Snap(exec.to_owned());
        }
        return Target::Broken(exec.to_owned());
    };
    if let Ok(rest) = program.strip_prefix("/snap") {
        let first = rest.iter().next().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = if first == "bin" {
            program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            first
        };
        let name = name.split('.').next().unwrap_or(&name).to_owned();
        if snaps.iter().any(|s| s.name == name) {
            return Target::Snap(name);
        }
    }
    if is_appimage(program) {
        return Target::AppImage(program.to_owned());
    }
    let real = fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());
    if let Some(package) = owners.get(program).or_else(|| owners.get(&real)) {
        return Target::Apt(package.clone());
    }
    if let Ok(rest) = real.strip_prefix(&env.opt) {
        if let Some(first) = rest.iter().next() {
            let dir = env.opt.join(first);
            return match owners.get(&dir) {
                Some(package) => Target::Apt(package.clone()),
                None => Target::Opt(dir),
            };
        }
    }
    Target::Program(program.to_owned())
}

/// Finds an Exec program: an existing absolute path, or a name on the PATH.
fn resolve(program: &str, path_dirs: &[PathBuf]) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() {
        return path.exists().then(|| path.to_owned());
    }
    if program.contains('/') {
        return None;
    }
    path_dirs.iter().map(|d| d.join(program)).find(|p| p.is_file())
}

fn is_appimage(path: &Path) -> bool {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")) {
        return path.is_file();
    }
    // Type 1 and 2 AppImages carry "AI" and the type after the ELF magic.
    let mut head = [0u8; 11];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && head.starts_with(b"\x7fELF")
        && &head[8..10] == b"AI"
}

/// AppImages in the usual places: the home folder and its folders, two
/// levels deep (`~/Applications`, `~/Downloads`, `~/My_Applications`).
fn find_appimages(home: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![(home.to_owned(), 0)];
    dirs.push((home.join(".local/bin"), 1));
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(read) = fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 1 && !name.starts_with('.') {
                dirs.push((entry.path(), depth + 1));
            } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".appimage") {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// Candidate data folders in the home folder, with their kind.
fn home_folders(env: &Env) -> Vec<(PathBuf, Kind)> {
    let home = &env.home;
    let roots = [
        (home.join(".config"), Kind::Config),
        (home.join(".local/share"), Kind::Data),
        (home.join(".cache"), Kind::Cache),
        (home.join(".local/state"), Kind::State),
        (home.join(".var/app"), Kind::Data),
        (home.join("snap"), Kind::Data),
    ];
    let mut out = Vec::new();
    for (root, kind) in &roots {
        for path in subdirs(root) {
            if !is_system_folder(&path) {
                out.push((path, *kind));
            }
        }
    }
    for path in subdirs(home) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with('.') && !is_system_folder(&path) {
            out.push((path, Kind::Data));
        }
    }
    out
}

fn kind_of(env: &Env, path: &Path) -> Kind {
    let home = &env.home;
    if path.starts_with(home.join(".config")) {
        Kind::Config
    } else if path.starts_with(home.join(".cache")) {
        Kind::Cache
    } else if path.starts_with(home.join(".local/state")) {
        Kind::State
    } else {
        Kind::Data
    }
}

/// Real directories (not symlinks) in `dir`.
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn is_system_folder(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let name = name.trim_start_matches('.');
    SYSTEM_FOLDERS.contains(&name)
        || name.starts_with("session_migration")
        || name.starts_with("qtshadercache")
        || name.starts_with("event-sound-cache")
}

fn display_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().trim_start_matches('.').to_owned()).unwrap_or_default()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

struct Builder<'a> {
    env: &'a Env,
    apps: Vec<App>,
    /// Identity keys of `apps[i]`, for attributing folders.
    keys: Vec<HashSet<String>>,
    /// The keys `apps[i]` started with (package, snap, id), and where its
    /// name comes from.
    own_keys: Vec<HashSet<String>>,
    naming: Vec<Naming>,
    index: HashMap<String, usize>,
    leftovers: Vec<Leftover>,
}

impl<'a> Builder<'a> {
    fn new(env: &'a Env) -> Self {
        Builder {
            env,
            apps: Vec::new(),
            keys: Vec::new(),
            own_keys: Vec::new(),
            naming: Vec::new(),
            index: HashMap::new(),
            leftovers: Vec::new(),
        }
    }

    fn attach(&mut self, key: &str, location: Location) {
        if let Some(&i) = self.index.get(key) {
            self.apps[i].locations.push(location);
        }
    }

    /// The app for `target`, created on first use.
    fn app_for(
        &mut self,
        target: &Target,
        db: &dpkg::Db,
        snaps: &[snap::Snap],
        seeded: &HashSet<String>,
        flatpaks: &[flatpak::Flatpak],
    ) -> usize {
        let key = match target {
            Target::Apt(p) => format!("apt:{p}"),
            Target::Snap(n) => format!("snap:{n}"),
            Target::Flatpak(id) => format!("flatpak:{id}"),
            Target::AppImage(p) => format!("appimage:{}", p.display()),
            Target::Opt(p) | Target::Program(p) => format!("other:{}", p.display()),
            Target::Broken(_) => unreachable!("broken launchers are leftovers"),
        };
        if let Some(&i) = self.index.get(&key) {
            return i;
        }
        let home = &self.env.home;
        let (app, names): (App, Vec<String>) = match target {
            Target::Apt(package) => {
                let p = db.get_installed(package);
                let group = db.group(package);
                let (depends, recommends) = db.distribution_set();
                let system = p.is_some_and(|p| {
                    p.essential || matches!(p.priority.as_str(), "required" | "important") || depends.contains(&p.name)
                });
                let removal = if system {
                    Removal::Protected { reason: format!("Part of {}", self.env.os_name) }
                } else {
                    Removal::Command {
                        command: Command::root(vec![
                            ["apt-get", "purge"].iter().map(|s| s.to_string()).chain(group.iter().cloned()).collect(),
                        ]),
                        also_removes: db.dependents(&group),
                    }
                };
                let app = App {
                    key: key.clone(),
                    name: package.clone(),
                    icon: None,
                    source: Source::Apt,
                    origin: if system {
                        Origin::System
                    } else if recommends.contains(package) {
                        Origin::Preinstalled
                    } else {
                        Origin::User
                    },
                    version: p.map(|p| p.version.clone()),
                    program_bytes: group
                        .iter()
                        .filter_map(|g| db.get_installed(g))
                        .map(|p| match p.installed_size {
                            0 => dpkg::files_size(&self.env.dpkg, &p.name),
                            size => size,
                        })
                        .sum(),
                    locations: Vec::new(),
                    removal,
                    packages: group.clone(),
                    aliases: group.clone(),
                    programs: Vec::new(),
                };
                (app, vec![package.clone()])
            }
            Target::Snap(name) => {
                let s = snaps.iter().find(|s| s.name == *name);
                let app = App {
                    key: key.clone(),
                    name: s.and_then(|s| s.title.clone()).unwrap_or_else(|| name.clone()),
                    icon: None,
                    source: Source::Snap,
                    origin: if seeded.contains(name) { Origin::Preinstalled } else { Origin::User },
                    version: s.map(|s| s.version.clone()),
                    program_bytes: 0,
                    locations: s
                        .map(|s| s.files.iter().map(|f| Location::new(f.clone(), Kind::Program, false)).collect())
                        .unwrap_or_default(),
                    // `--purge`: no snapshot of its data is kept.
                    removal: Removal::Command {
                        command: Command::root(vec![args(["snap", "remove", "--purge", name])]),
                        also_removes: Vec::new(),
                    },
                    packages: vec![name.clone()],
                    aliases: vec![name.clone()],
                    programs: Vec::new(),
                };
                let mut names = vec![name.clone()];
                names.extend(s.map(|s| s.apps.clone()).unwrap_or_default());
                (app, names)
            }
            Target::Flatpak(id) => {
                let f = flatpaks.iter().find(|f| f.id == *id);
                let user = f.is_some_and(|f| f.user);
                let app = App {
                    key: key.clone(),
                    name: id.rsplit('.').next().unwrap_or(id).to_owned(),
                    icon: Some(id.clone()),
                    source: Source::Flatpak,
                    origin: Origin::User,
                    version: None,
                    program_bytes: 0,
                    locations: f
                        .map(|f| vec![Location::new(f.dir.clone(), Kind::Program, user)])
                        .unwrap_or_default(),
                    removal: Removal::Command {
                        // Flatpak asks for a password itself when it needs one.
                        command: Command::user(vec![if user {
                            args(["flatpak", "uninstall", "--delete-data", "--user", id])
                        } else {
                            args(["flatpak", "uninstall", "--delete-data", id])
                        }]),
                        also_removes: Vec::new(),
                    },
                    packages: vec![id.clone()],
                    aliases: vec![id.clone()],
                    programs: Vec::new(),
                };
                (app, vec![id.clone()])
            }
            Target::AppImage(path) => {
                let in_home = path.starts_with(home);
                let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let app = App {
                    key: key.clone(),
                    name: pretty(&file),
                    icon: None,
                    source: Source::AppImage,
                    origin: Origin::User,
                    version: None,
                    program_bytes: 0,
                    locations: vec![Location::new(path.clone(), Kind::Program, in_home)],
                    removal: if in_home {
                        Removal::Trash
                    } else {
                        Removal::Command {
                            command: Command::root(vec![args(["rm", &path.to_string_lossy()])]),
                            also_removes: Vec::new(),
                        }
                    },
                    packages: Vec::new(),
                    aliases: Vec::new(),
                    programs: Vec::new(),
                };
                (app, vec![file])
            }
            Target::Opt(dir) | Target::Program(dir) => {
                let in_home = dir.starts_with(home);
                let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let is_opt = matches!(target, Target::Opt(_));
                let app = App {
                    key: key.clone(),
                    name: pretty(&name),
                    icon: None,
                    source: Source::Other,
                    origin: Origin::User,
                    version: None,
                    program_bytes: 0,
                    locations: vec![Location::new(dir.clone(), Kind::Program, in_home)],
                    // An /opt folder is the whole app. A lone program found
                    // elsewhere is usually part of something bigger (a
                    // tarball's `bin/studio.sh`): trashing it would break
                    // the app and free nothing.
                    removal: if is_opt {
                        Removal::Command {
                            command: Command::root(vec![args(["rm", "-r", &dir.to_string_lossy()])]),
                            also_removes: Vec::new(),
                        }
                    } else {
                        Removal::Unknown
                    },
                    packages: Vec::new(),
                    aliases: Vec::new(),
                    programs: Vec::new(),
                };
                (app, vec![name])
            }
            Target::Broken(_) => unreachable!(),
        };
        let mut keys = names::identity_keys(names.iter().map(String::as_str));
        add_aliases(&mut keys);
        self.apps.push(app);
        self.own_keys.push(keys.clone());
        self.keys.push(keys);
        self.naming.push(Naming::Source);
        let i = self.apps.len() - 1;
        self.index.insert(key, i);
        i
    }

    /// Adds a menu entry to app `i`: its name, icon and keys, and the entry
    /// itself when it's in the home folder.
    fn add_entry(&mut self, i: usize, entry: &desktop::Entry, own: bool, shown: bool, program: Option<&Path>) {
        if let Some(program) = program {
            let program = fs::canonicalize(program).unwrap_or_else(|_| program.to_owned());
            if !self.apps[i].programs.contains(&program) {
                self.apps[i].programs.push(program);
            }
        }
        // Generic display names ("Terminal", "Files") of the desktop's own
        // apps would claim other apps' folders.
        let name = (self.apps[i].origin == Origin::User).then_some(entry.name.as_str());
        let entry_keys = names::identity_keys(
            [Some(entry.id.as_str()), name, entry.exec.as_deref(), entry.wm_class.as_deref()]
                .into_iter()
                .flatten(),
        );
        let principal = entry_keys.iter().any(|k| self.own_keys[i].contains(k));
        let rank = match (shown, own, principal) {
            // Entries for other desktops (Xfce's "Display" on GNOME) don't
            // name the app; its package does.
            (false, _, _) => Naming::Source,
            (true, false, false) => Naming::Launcher,
            (true, false, true) => Naming::Override,
            (true, true, false) => Naming::Entry,
            (true, true, true) => Naming::Principal,
        };
        let app = &mut self.apps[i];
        if rank > self.naming[i] {
            app.name = entry.name.clone();
            if entry.icon.is_some() {
                app.icon = entry.icon.clone();
            }
            self.naming[i] = rank;
        }
        app.aliases.push(entry.name.clone());
        app.aliases.push(entry.id.clone());
        let keys = &mut self.keys[i];
        keys.extend(entry_keys);
        add_aliases(keys);
        if entry.path.starts_with(&self.env.home) {
            app.locations.push(Location::new(entry.path.clone(), Kind::Launcher, true));
        }
    }

    fn broken_launcher(&mut self, entry: &desktop::Entry, program: String, in_home: bool) {
        self.leftovers.push(Leftover {
            key: format!("launcher:{}", entry.path.display()),
            title: entry.name.clone(),
            reason: Reason::BrokenLauncher { program },
            locations: vec![Location::new(entry.path.clone(), Kind::Launcher, in_home)],
            command: (!in_home).then(|| Command::root(vec![args(["rm", &entry.path.to_string_lossy()])])),
            package_bytes: 0,
        });
    }
}

/// Where an app's name comes from, weakest first: the first entry of the
/// strongest kind names it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Naming {
    /// The package, snap or file name.
    Source,
    /// A user's launcher for its program (a web app).
    Launcher,
    /// A user's copy of its own entry.
    Override,
    Entry,
    /// Its own entry, named like the package.
    Principal,
}

/// A command step from string slices.
fn args<const N: usize>(words: [&str; N]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

fn add_aliases(keys: &mut HashSet<String>) {
    for (key, alias) in ALIASES {
        if keys.contains(*key) {
            keys.insert((*alias).to_owned());
        }
    }
}

/// `GitHub-Copilot-linux-x64.AppImage` → `GitHub Copilot`.
fn pretty(file: &str) -> String {
    let stem = Path::new(file)
        .extension()
        .filter(|e| e.eq_ignore_ascii_case("appimage"))
        .map_or(file, |e| &file[..file.len() - e.len() - 1]);
    let mut parts: Vec<&str> = stem.split(['-', '_', ' ']).filter(|p| !p.is_empty()).collect();
    while parts.len() > 1 && parts.last().is_some_and(|p| names::is_noise(&p.to_ascii_lowercase())) {
        parts.pop();
    }
    parts.join(" ")
}
