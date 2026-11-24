//! Snaps, read from `/snap/<name>/current/meta/snap.yaml` and the `.snap`
//! files snapd keeps (no subprocess).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snap {
    pub name: String,
    pub title: Option<String>,
    pub version: String,
    /// `app`, `base`, `os`, `snapd`, `kernel`, `gadget`.
    pub kind: String,
    /// The base it runs on; `core` when a (non-base) snap names none.
    pub base: Option<String>,
    pub apps: Vec<String>,
    /// Snaps its content plugs come from (`gnome-42-2204`, `gtk-common-themes`).
    pub providers: Vec<String>,
    /// Every retained revision's `.snap` file.
    pub files: Vec<PathBuf>,
    /// The revision in use (`/snap/<name>/current`).
    pub current: Option<String>,
    /// Bases, content snaps (GNOME platform, Mesa drivers) and snapd: snaps
    /// other snaps use rather than apps of their own. See [`mark_runtimes`].
    pub runtime: bool,
}

impl Snap {
    pub fn is_runtime(&self) -> bool {
        self.runtime
    }

    /// Revisions kept after updates, to roll back to: every file but the
    /// current revision's, with its revision.
    pub fn old_revisions(&self) -> Vec<(&PathBuf, &str)> {
        let Some(current) = self.current.as_deref() else {
            return Vec::new();
        };
        let prefix = format!("{}_", self.name);
        self.files
            .iter()
            .filter_map(|f| {
                let rev = f.file_name()?.to_str()?.strip_prefix(&prefix)?.strip_suffix(".snap")?;
                (rev != current).then_some((f, rev))
            })
            .collect()
    }
}

/// A snap is a runtime when it has no apps or another snap uses it (Mesa's
/// snap has a monitoring service, but it's the graphics drivers of others).
pub fn mark_runtimes(snaps: &mut [Snap]) {
    let used: HashSet<String> = snaps
        .iter()
        .flat_map(|s| s.base.iter().chain(s.providers.iter()))
        .cloned()
        .collect();
    for s in snaps {
        s.runtime = s.kind != "app" || s.apps.is_empty() || used.contains(&s.name);
    }
}

pub struct Paths {
    pub mounts: PathBuf,
    pub blobs: PathBuf,
    pub seed: PathBuf,
}

impl Default for Paths {
    fn default() -> Self {
        Paths {
            mounts: PathBuf::from("/snap"),
            blobs: PathBuf::from("/var/lib/snapd/snaps"),
            seed: PathBuf::from("/var/lib/snapd/seed/seed.yaml"),
        }
    }
}

pub fn scan(paths: &Paths) -> Vec<Snap> {
    let Ok(dir) = fs::read_dir(&paths.mounts) else {
        return Vec::new();
    };
    let blobs: Vec<PathBuf> = fs::read_dir(&paths.blobs)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let mut snaps: Vec<Snap> = dir
        .flatten()
        .filter_map(|entry| {
            let yaml = fs::read_to_string(entry.path().join("current/meta/snap.yaml")).ok()?;
            let mut snap = parse(&yaml)?;
            let prefix = format!("{}_", snap.name);
            snap.files = blobs
                .iter()
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".snap"))
                })
                .cloned()
                .collect();
            snap.files.sort();
            snap.current = fs::read_link(entry.path().join("current"))
                .ok()
                .map(|rev| rev.to_string_lossy().into_owned());
            Some(snap)
        })
        .collect();
    snaps.sort_by(|a, b| a.name.cmp(&b.name));
    mark_runtimes(&mut snaps);
    snaps
}

/// Snaps the distribution installed (`seed.yaml`).
pub fn seeded(paths: &Paths) -> HashSet<String> {
    fs::read_to_string(&paths.seed)
        .map(|text| {
            text.lines()
                .filter_map(|l| l.trim().trim_start_matches("- ").strip_prefix("name:"))
                .map(|n| n.trim().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Runtimes no app snap needs any more, directly or through another
/// runtime, in an order `snap remove` accepts (users before what they use).
/// `snapd` and `core` (which snapd itself may fall back on) are never offered.
pub fn unused_runtimes(snaps: &[Snap]) -> Vec<&Snap> {
    let mut remaining: Vec<&Snap> = snaps.iter().collect();
    let mut unused = Vec::new();
    loop {
        let used: HashSet<&str> = remaining
            .iter()
            .flat_map(|s| s.base.iter().chain(s.providers.iter()))
            .map(String::as_str)
            .collect();
        let (free, rest): (Vec<&Snap>, Vec<&Snap>) = remaining.into_iter().partition(|s| {
            s.is_runtime()
                && !used.contains(s.name.as_str())
                && !matches!(s.kind.as_str(), "snapd" | "os" | "kernel" | "gadget")
        });
        if free.is_empty() {
            return unused;
        }
        unused.extend(free);
        remaining = rest;
    }
}

/// The handful of `snap.yaml` fields needed, without a YAML parser: the
/// file is generated by snapcraft with a stable layout.
pub fn parse(yaml: &str) -> Option<Snap> {
    let (mut name, mut title, mut version, mut kind, mut base) = (None, None, None, None, None);
    let mut apps = Vec::new();
    let mut providers = Vec::new();
    let mut section = "";
    for line in yaml.lines() {
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if let Some(provider) = trimmed.strip_prefix("default-provider:") {
            let provider = unquote(provider);
            let provider = provider.split(':').next().unwrap_or(&provider).to_owned();
            if !provider.is_empty() {
                providers.push(provider);
            }
            continue;
        }
        if indent == 0 {
            let Some((key, value)) = trimmed.split_once(':') else {
                continue;
            };
            section = if value.trim().is_empty() { key } else { "" };
            let value = unquote(value);
            match key {
                "name" => name = Some(value),
                "title" => title = Some(value),
                "version" => version = Some(value),
                "type" => kind = Some(value),
                "base" => base = Some(value),
                _ => {}
            }
        } else if indent == 2 && section == "apps" {
            if let Some(app) = trimmed.strip_suffix(':') {
                apps.push(unquote(app));
            }
        }
    }
    let kind = kind.unwrap_or_else(|| "app".to_owned());
    if base.is_none() && kind == "app" {
        base = Some("core".to_owned());
    }
    providers.sort();
    providers.dedup();
    Some(Snap {
        name: name?,
        title,
        version: version.unwrap_or_default(),
        kind,
        base,
        apps,
        providers,
        files: Vec::new(),
        current: None,
        runtime: false,
    })
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '\'' || c == '"').to_owned()
}

/// The snap a snap desktop entry belongs to: `telegram-desktop_telegram-desktop`.
pub fn name_from_desktop_id(id: &str) -> Option<&str> {
    id.split_once('_').map(|(name, _)| name)
}

pub fn data_dir(home: &Path, name: &str) -> PathBuf {
    home.join("snap").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TELEGRAM: &str = "name: telegram-desktop\ntitle: Telegram\nversion: 7.4.4\n\
        summary: x\ndescription: |-\n  Pure instant messaging\n  apps: not this\nbase: core24\n\
        apps:\n  telegram-desktop:\n    command: usr/bin/telegram-desktop\n    plugs:\n    - desktop\n\
        plugs:\n  gnome-46-2404:\n    interface: content\n    default-provider: gnome-46-2404\n\
        \x20 gtk-3-themes:\n    default-provider: gtk-common-themes:gtk-3-themes\n";

    #[test]
    fn parses_snap_yaml() {
        let mut snaps = vec![
            parse(TELEGRAM).unwrap(),
            parse("name: gnome-46-2404\nversion: 1\nbase: core24\napps:\n  monitor:\n    daemon: simple\n").unwrap(),
        ];
        mark_runtimes(&mut snaps);
        let s = &snaps[0];
        assert_eq!(s.name, "telegram-desktop");
        assert_eq!(s.title.as_deref(), Some("Telegram"));
        assert_eq!(s.base.as_deref(), Some("core24"));
        assert_eq!(s.apps, ["telegram-desktop"]);
        assert_eq!(s.providers, ["gnome-46-2404", "gtk-common-themes"]);
        assert!(!s.is_runtime());
        // Used by Telegram, so a runtime despite its service.
        assert!(snaps[1].is_runtime());
        let legacy = parse("name: old\nversion: 1\napps:\n  old:\n    command: x\n").unwrap();
        assert_eq!(legacy.base.as_deref(), Some("core"));
    }

    #[test]
    fn finds_old_revisions() {
        let mut s = parse(TELEGRAM).unwrap();
        s.files = ["/v/telegram-desktop_7190.snap", "/v/telegram-desktop_7201.snap"].map(PathBuf::from).to_vec();
        assert!(s.old_revisions().is_empty(), "current unknown");
        s.current = Some("7201".to_owned());
        assert_eq!(s.old_revisions(), [(&PathBuf::from("/v/telegram-desktop_7190.snap"), "7190")]);
    }

    #[test]
    fn finds_unused_runtimes() {
        let mut snaps = vec![parse(TELEGRAM).unwrap()];
        for yaml in [
            "name: core24\ntype: base\n",
            "name: core18\ntype: base\n",
            "name: gnome-46-2404\nbase: core24\n",
            "name: gnome-3-28-1804\nbase: core18\n",
            "name: gtk-common-themes\nbase: bare\n",
            "name: bare\ntype: base\n",
            "name: snapd\ntype: snapd\n",
        ] {
            snaps.push(parse(yaml).unwrap());
        }
        mark_runtimes(&mut snaps);
        let unused: Vec<&str> = unused_runtimes(&snaps).iter().map(|s| s.name.as_str()).collect();
        // core18 is only used by gnome-3-28-1804, which nothing uses.
        assert_eq!(unused, ["gnome-3-28-1804", "core18"]);
    }
}
