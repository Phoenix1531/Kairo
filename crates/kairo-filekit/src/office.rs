//! Office documents → PDF through LibreOffice's headless converter, which is
//! the only faithful renderer for `.docx`/`.xlsx`/`.pptx` fonts and layout.
//! It is an optional dependency: when it isn't installed the error says so,
//! and the workspace offers nothing to click rather than failing later.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// The Office formats File Kit converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Word,
    Excel,
    PowerPoint,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Word => "Word",
            Kind::Excel => "Excel",
            Kind::PowerPoint => "PowerPoint",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Word => &["doc", "docx", "odt", "rtf"],
            Kind::Excel => &["xls", "xlsx", "ods", "csv"],
            Kind::PowerPoint => &["ppt", "pptx", "odp"],
        }
    }

    /// Which kind `path` is, by its extension.
    pub fn of(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        [Kind::Word, Kind::Excel, Kind::PowerPoint].into_iter().find(|&kind| kind.extensions().iter().any(|e| *e == ext))
    }
}

/// `soffice`'s path if LibreOffice is installed.
pub fn engine() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    ["soffice", "libreoffice"]
        .iter()
        .flat_map(|name| std::env::split_paths(&path).map(move |dir| dir.join(name)))
        .find(|p| p.is_file())
}

/// Converts one document to PDF, written next to the original.
pub fn to_pdf(input: &Path) -> Result<crate::Done> {
    let Some(engine) = engine() else {
        return Err(Error::Missing { tool: "LibreOffice", program: "soffice", install: "sudo apt install libreoffice" });
    };
    let dir = input.parent().unwrap_or(Path::new("."));
    // LibreOffice writes `<stem>.pdf` into --outdir; give it a private dir so
    // it never overwrites an existing PDF and so we control the final name.
    let staging = tempfile::Builder::new().prefix(".kairo-filekit-").tempdir_in(dir)?;
    // Its own profile, too: with the shared one, a LibreOffice the user has
    // open takes the job over and nothing is written here.
    let profile = tempfile::Builder::new().prefix("kairo-filekit-lo-").tempdir()?;
    let log = std::fs::File::create(profile.path().join("stderr.log"))?;
    let mut child = Command::new(&engine)
        .arg(format!("-env:UserInstallation={}", file_url(profile.path())))
        .arg("--headless")
        .arg("--norestore")
        .arg("--convert-to")
        .arg("pdf")
        .arg("--outdir")
        .arg(staging.path())
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()?;
    // A wedged soffice would hold the worker forever; give up after a while.
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Tool("LibreOffice".into(), format!("gave up after {} seconds", TIMEOUT.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let produced = staging.path().join(format!("{stem}.pdf"));
    if !status.success() || !produced.exists() {
        let message = std::fs::read_to_string(profile.path().join("stderr.log")).unwrap_or_default();
        return Err(Error::Tool("LibreOffice".into(), message.lines().last().unwrap_or("conversion failed").to_owned()));
    }
    let output = crate::free_path(input, "pdf", None);
    std::fs::rename(&produced, &output)?;
    crate::done(input, output)
}

/// How long one document may take to convert.
const TIMEOUT: Duration = Duration::from_secs(180);

/// `path` as a `file://` URL, percent-encoding everything but the safe set.
fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_document_kinds() {
        assert_eq!(Kind::of(Path::new("a.docx")), Some(Kind::Word));
        assert_eq!(Kind::of(Path::new("a.XLSX")), Some(Kind::Excel));
        assert_eq!(Kind::of(Path::new("deck.pptx")), Some(Kind::PowerPoint));
        assert_eq!(Kind::of(Path::new("notes.txt")), None);
    }

    #[test]
    fn profile_urls_are_percent_encoded() {
        assert_eq!(file_url(Path::new("/tmp/a b%c")), "file:///tmp/a%20b%25c");
    }

    #[test]
    fn missing_engine_is_reported_plainly() {
        // On a machine without LibreOffice this is the honest error.
        if engine().is_none() {
            assert!(matches!(
                to_pdf(Path::new("x.docx")),
                Err(Error::Missing { program: "soffice", .. })
            ));
        }
    }
}
