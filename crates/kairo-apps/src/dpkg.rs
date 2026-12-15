//! apt/dpkg packages, read from dpkg's own database (no subprocess).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Installed,
    /// Removed, but its configuration files are still on disk (`rc`).
    ConfigFiles,
    Other,
}

#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub state: State,
    pub version: String,
    /// Bytes (dpkg records KiB).
    pub installed_size: u64,
    pub essential: bool,
    pub priority: String,
    /// The source package it was built from (its own name if not recorded).
    pub source: String,
    /// `Depends` and `Pre-Depends`: each clause is satisfied by any one of
    /// its alternatives (`a | b`).
    pub depends: Vec<Vec<String>>,
    /// Virtual packages it provides (`x-terminal-emulator`).
    pub provides: Vec<String>,
    pub recommends: Vec<String>,
    pub conffiles: Vec<PathBuf>,
}

pub struct Db {
    pub packages: HashMap<String, Package>,
    /// Virtual package → installed packages providing it.
    providers: HashMap<String, Vec<String>>,
}

impl Db {
    pub fn load(admin_dir: &Path) -> Db {
        let text = fs::read_to_string(admin_dir.join("status")).unwrap_or_default();
        Db::parse(&text)
    }

    pub fn parse(status: &str) -> Db {
        let mut packages = HashMap::new();
        for stanza in status.split("\n\n") {
            if let Some(p) = parse_stanza(stanza) {
                // Multi-arch duplicates (`libfoo:i386`): keep an installed one.
                match packages.get(&p.name) {
                    Some(Package { state: State::Installed, .. }) => {}
                    _ => {
                        packages.insert(p.name.clone(), p);
                    }
                }
            }
        }
        let mut providers: HashMap<String, Vec<String>> = HashMap::new();
        for p in packages.values().filter(|p| p.state == State::Installed) {
            for v in &p.provides {
                providers.entry(v.clone()).or_default().push(p.name.clone());
            }
        }
        Db { packages, providers }
    }

    pub fn installed(&self) -> impl Iterator<Item = &Package> {
        self.packages.values().filter(|p| p.state == State::Installed)
    }

    pub fn get_installed(&self, name: &str) -> Option<&Package> {
        self.packages.get(name).filter(|p| p.state == State::Installed)
    }

    /// Whether a dependency clause still holds once `gone` is removed.
    fn satisfied(&self, clause: &[String], gone: &HashSet<&str>) -> bool {
        clause.iter().any(|alt| {
            self.get_installed(alt).is_some() && !gone.contains(alt.as_str())
                || self
                    .providers
                    .get(alt)
                    .is_some_and(|ps| ps.iter().any(|p| !gone.contains(p.as_str())))
        })
    }

    /// The clauses of `p` that removing `gone` breaks (ones that held before).
    fn broken<'a>(&self, p: &'a Package, gone: &HashSet<&str>) -> Vec<&'a Vec<String>> {
        let nothing = HashSet::new();
        p.depends
            .iter()
            .filter(|clause| !self.satisfied(clause, gone) && self.satisfied(clause, &nothing))
            .collect()
    }

    /// The packages that make up `owner`'s app: `owner` plus the installed
    /// packages built from the same source that removing it with them
    /// leaves every other package working. Sorted, owner first.
    pub fn group(&self, owner: &str) -> Vec<String> {
        let Some(root) = self.get_installed(owner) else {
            return Vec::new();
        };
        let mut group: HashSet<&str> = self
            .installed()
            .filter(|p| p.source == root.source)
            .map(|p| p.name.as_str())
            .collect();
        group.insert(owner);
        // Members that something outside needs stay, which can in turn make
        // what they need stay.
        loop {
            let mut keep = HashSet::new();
            for p in self.installed().filter(|p| !group.contains(p.name.as_str())) {
                for clause in self.broken(p, &group) {
                    for alt in clause {
                        keep.insert(alt.as_str());
                        for provider in self.providers.get(alt).into_iter().flatten() {
                            keep.insert(provider.as_str());
                        }
                    }
                }
            }
            keep.remove(owner);
            let before = group.len();
            group.retain(|m| !keep.contains(m));
            if group.len() == before {
                break;
            }
        }
        let mut rest: Vec<String> = group.into_iter().filter(|&n| n != owner).map(str::to_owned).collect();
        rest.sort();
        let mut names = vec![owner.to_owned()];
        names.extend(rest);
        names
    }

    /// Installed packages outside `group` that removing it removes too, as
    /// apt would: those it leaves with a broken dependency, transitively.
    pub fn dependents(&self, group: &[String]) -> Vec<String> {
        let mut gone: HashSet<&str> = group.iter().map(String::as_str).collect();
        let mut out = Vec::new();
        loop {
            let newly: Vec<&str> = self
                .installed()
                .filter(|p| !gone.contains(p.name.as_str()))
                .filter(|p| !self.broken(p, &gone).is_empty())
                .map(|p| p.name.as_str())
                .collect();
            if newly.is_empty() {
                break;
            }
            for name in newly {
                gone.insert(name);
                out.push(name.to_owned());
            }
        }
        out.sort();
        out
    }

    /// Depends and Recommends of the installed distribution metapackages
    /// (`ubuntu-desktop`, `ubuntu-minimal`, …): what the desktop is made of.
    pub fn distribution_set(&self) -> (HashSet<String>, HashSet<String>) {
        let metas = self.installed().filter(|p| is_distribution_meta(&p.name));
        let (mut depends, mut recommends) = (HashSet::new(), HashSet::new());
        for meta in metas {
            depends.extend(meta.depends.iter().flatten().cloned());
            recommends.extend(meta.recommends.iter().cloned());
        }
        (depends, recommends)
    }
}

fn is_distribution_meta(name: &str) -> bool {
    matches!(
        name,
        "ubuntu-desktop" | "ubuntu-desktop-minimal" | "ubuntu-minimal" | "ubuntu-standard" | "ubuntu-server"
            | "kubuntu-desktop" | "xubuntu-desktop" | "lubuntu-desktop" | "ubuntu-mate-desktop"
            | "pop-desktop" | "elementary-desktop" | "linuxmint-desktop" | "mint-meta-core"
            | "task-desktop" | "task-gnome-desktop" | "task-kde-desktop"
    )
}

fn parse_stanza(stanza: &str) -> Option<Package> {
    let mut fields: HashMap<&str, String> = HashMap::new();
    let mut current: Option<&str> = None;
    for line in stanza.lines() {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(key) = current {
                let value = fields.entry(key).or_default();
                value.push('\n');
                value.push_str(line.trim());
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            current = Some(key);
            fields.insert(key, value.trim().to_owned());
        }
    }
    let name = fields.get("Package")?.clone();
    let status = fields.get("Status").map(String::as_str).unwrap_or("");
    let state = if status.ends_with(" installed") {
        State::Installed
    } else if status.ends_with(" config-files") {
        State::ConfigFiles
    } else {
        State::Other
    };
    let field = |k: &str| fields.get(k).cloned().unwrap_or_default();
    let mut depends = clauses(&field("Depends"));
    depends.extend(clauses(&field("Pre-Depends")));
    let source = fields
        .get("Source")
        .and_then(|s| s.split_whitespace().next())
        .map(str::to_owned)
        .unwrap_or_else(|| name.clone());
    Some(Package {
        installed_size: field("Installed-Size").parse::<u64>().unwrap_or(0) * 1024,
        essential: field("Essential") == "yes",
        priority: field("Priority"),
        version: field("Version"),
        recommends: clauses(&field("Recommends")).into_iter().flatten().collect(),
        provides: clauses(&field("Provides")).into_iter().flatten().collect(),
        conffiles: field("Conffiles")
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .filter(|p| p.starts_with('/'))
            .map(PathBuf::from)
            .collect(),
        name,
        state,
        source,
        depends,
    })
}

/// A relationship field's clauses: `a (>= 1), b:any | c` → `[[a], [b, c]]`.
fn clauses(field: &str) -> Vec<Vec<String>> {
    field
        .split(',')
        .map(|clause| {
            clause
                .split('|')
                .filter_map(|alt| alt.split_whitespace().next())
                .map(|name| name.split(':').next().unwrap_or(name).to_owned())
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|alts| !alts.is_empty())
        .collect()
}

/// What a package's files take, from its file list: for packages whose
/// control data has no `Installed-Size`.
pub fn files_size(admin_dir: &Path, package: &str) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let info = admin_dir.join("info");
    let list = fs::read_to_string(info.join(format!("{package}.list")))
        .or_else(|_| {
            // Multi-arch packages: `<name>:<arch>.list`.
            fs::read_dir(&info)?
                .flatten()
                .find(|e| e.file_name().to_string_lossy().starts_with(&format!("{package}:")))
                .map(|e| fs::read_to_string(e.path()))
                .unwrap_or_else(|| Err(std::io::ErrorKind::NotFound.into()))
        })
        .unwrap_or_default();
    list.lines()
        .filter_map(|l| fs::symlink_metadata(l).ok())
        .filter(|m| m.is_file())
        .map(|m| m.blocks() * 512)
        .sum()
}

/// The packages `apt-get` would remove for `args` (`["purge", "vlc"]`,
/// `["autoremove", "--purge"]`), from a simulation: it needs no rights and
/// changes nothing.
pub fn simulate(args: &[String]) -> std::io::Result<Vec<String>> {
    let out = std::process::Command::new("apt-get")
        .arg("-s")
        .args(args)
        .env("LC_ALL", "C")
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let reason = stderr.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("apt-get failed");
        return Err(std::io::Error::other(reason.to_owned()));
    }
    Ok(simulated_removals(&String::from_utf8_lossy(&out.stdout)))
}

/// `Purg vlc [3.0.20]` and `Remv libvlc5 [3.0.20]` lines of a simulation.
fn simulated_removals(text: &str) -> Vec<String> {
    let mut names: Vec<String> = text
        .lines()
        .filter_map(|l| l.strip_prefix("Purg ").or_else(|| l.strip_prefix("Remv ")))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Which package owns each of `wanted` (absolute paths), from the
/// `info/<package>.list` files.
pub fn owners(admin_dir: &Path, wanted: &HashSet<PathBuf>) -> HashMap<PathBuf, String> {
    let mut found = HashMap::new();
    if wanted.is_empty() {
        return found;
    }
    let wanted: HashSet<&Path> = wanted.iter().map(PathBuf::as_path).collect();
    let Ok(dir) = fs::read_dir(admin_dir.join("info")) else {
        return found;
    };
    let lists: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "list"))
        .collect();
    // A couple of thousand files: shared out across the CPU's cores.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let chunk = lists.len().div_ceil(threads).max(1);
    let parts: Vec<Vec<(PathBuf, String)>> = std::thread::scope(|scope| {
        let wanted = &wanted;
        let handles: Vec<_> = lists
            .chunks(chunk)
            .map(|lists| {
                scope.spawn(move || {
                    let mut found = Vec::new();
                    for list in lists {
                        let stem = list.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
                        let package = stem.split(':').next().unwrap_or(stem);
                        let Ok(text) = fs::read_to_string(list) else { continue };
                        for line in text.lines() {
                            let path = Path::new(line);
                            if wanted.contains(path) {
                                found.push((path.to_owned(), package.to_owned()));
                            }
                        }
                    }
                    found
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    // In directory order, as before: the first package listing a path owns it.
    for (path, package) in parts.into_iter().flatten() {
        found.entry(path).or_insert(package);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "\
Package: vlc
Status: install ok installed
Priority: optional
Installed-Size: 196
Version: 3.0.20
Depends: vlc-bin (= 3.0.20), vlc-plugin-base (= 3.0.20)
Recommends: vlc-l10n
Provides: mp3-decoder

Package: vlc-bin
Status: install ok installed
Installed-Size: 100
Source: vlc
Depends: libvlc5

Package: vlc-plugin-base
Status: install ok installed
Installed-Size: 9000
Source: vlc (3.0.20)

Package: libvlc5
Status: install ok installed
Installed-Size: 400
Source: vlc
Depends: libc6 (>= 2.34)

Package: obs-studio
Status: install ok installed
Installed-Size: 50000
Depends: libvlc5 | libvlc-bin, libc6

Package: xorg
Status: install ok installed
Depends: xterm | x-terminal-emulator

Package: gnome-terminal
Status: install ok installed
Provides: x-terminal-emulator

Package: xfce4-terminal
Status: install ok installed
Provides: x-terminal-emulator

Package: update-manager
Status: install ok installed
Depends: update-notifier | synaptic

Package: update-notifier
Status: install ok installed

Package: synaptic
Status: install ok installed

Package: libc6
Status: install ok installed
Essential: yes
Priority: required
Installed-Size: 13000

Package: brave-browser
Status: deinstall ok config-files
Installed-Size: 300000
Conffiles:
 /etc/cron.daily/brave-browser 0123
 /etc/default/brave-browser newconffile
";

    #[test]
    fn parses_status() {
        let db = Db::parse(STATUS);
        let vlc = &db.packages["vlc"];
        assert_eq!(vlc.installed_size, 196 * 1024);
        assert_eq!(vlc.depends, [vec!["vlc-bin"], vec!["vlc-plugin-base"]]);
        assert_eq!(vlc.provides, ["mp3-decoder"]);
        assert_eq!(db.packages["vlc-plugin-base"].source, "vlc");
        assert!(db.packages["libc6"].essential);
        let brave = &db.packages["brave-browser"];
        assert_eq!(brave.state, State::ConfigFiles);
        assert_eq!(brave.conffiles.len(), 2);
        assert_eq!(db.packages["obs-studio"].depends, [vec!["libvlc5", "libvlc-bin"], vec!["libc6"]]);
    }

    #[test]
    fn group_keeps_what_others_need() {
        let db = Db::parse(STATUS);
        // libvlc5 is shared with OBS, so it stays; the rest of vlc goes.
        assert_eq!(db.group("vlc"), ["vlc", "vlc-bin", "vlc-plugin-base"]);
        assert!(db.dependents(&db.group("vlc")).is_empty());
        // Transitively: vlc needs vlc-bin, which needs libvlc5.
        assert_eq!(db.dependents(&["libvlc5".to_owned()]), ["obs-studio", "vlc", "vlc-bin"]);
        assert!(db.group("brave-browser").is_empty());
    }

    #[test]
    fn alternatives_and_virtual_packages_keep_dependents() {
        let db = Db::parse(STATUS);
        // update-notifier also satisfies update-manager.
        assert!(db.dependents(&["synaptic".to_owned()]).is_empty());
        // xfce4-terminal also provides x-terminal-emulator.
        assert!(db.dependents(&["gnome-terminal".to_owned()]).is_empty());
        assert_eq!(
            db.dependents(&["gnome-terminal".to_owned(), "xfce4-terminal".to_owned()]),
            ["xorg"]
        );
    }

    #[test]
    fn reads_simulations() {
        let text = "NOTE: This is only a simulation!\nReading package lists...\n\
                    Purg vlc [3.0.20-3] \nRemv libvlc5:amd64 [3.0.20-3]\nPurg vlc [3.0.20-3]\nInst x\n";
        assert_eq!(simulated_removals(text), ["libvlc5:amd64", "vlc"]);
    }

    #[test]
    fn finds_owners() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("info")).unwrap();
        fs::write(dir.path().join("info/vlc.list"), "/.\n/usr/share/applications/vlc.desktop\n").unwrap();
        fs::write(dir.path().join("info/libvlc5:amd64.list"), "/usr/lib/libvlc.so.5\n").unwrap();
        let wanted: HashSet<PathBuf> = ["/usr/share/applications/vlc.desktop", "/usr/lib/libvlc.so.5", "/nope"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let found = owners(dir.path(), &wanted);
        assert_eq!(found[Path::new("/usr/share/applications/vlc.desktop")], "vlc");
        assert_eq!(found[Path::new("/usr/lib/libvlc.so.5")], "libvlc5");
        assert_eq!(found.len(), 2);
    }
}
