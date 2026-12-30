//! The voice models Kairo can download: Moonshine Tiny and Base (MIT
//! licence) and TinyASR (Apache 2.0 licence, one pack for each group of
//! languages), quantized, from Hugging Face at a pinned revision. Each
//! file is checked against its SHA-256 before it's used.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Error, languages};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Tiny,
    Base,
    /// Telegram's, for the language you speak; the others know only English.
    TinyAsr,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Tiny, Size::Base, Size::TinyAsr];

    /// The name used in the config and the model's folder.
    pub fn as_str(self) -> &'static str {
        match self {
            Size::Tiny => "tiny",
            Size::Base => "base",
            Size::TinyAsr => "tinyasr",
        }
    }

    pub fn parse(s: &str) -> Option<Size> {
        Size::ALL.into_iter().find(|size| size.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Size::Tiny => "Moonshine Tiny",
            Size::Base => "Moonshine Base",
            Size::TinyAsr => "TinyASR",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Size::Tiny => "English, good for short phrases",
            Size::Base => "English, more accurate, still quick",
            Size::TinyAsr => "Telegram's model: over 70 languages, quick and light on memory",
        }
    }

    /// What it needs, for someone who speaks `language`.
    pub fn files(self, language: &str) -> Vec<File> {
        let moonshine = |repo: &str, encoder: (u64, &'static str), decoder: (u64, &'static str)| {
            let file = |name, remote: &str, (size, sha)| {
                File { name, url: format!("https://huggingface.co/onnx-community/{repo}/{remote}"), size, sha }
            };
            vec![
                file("encoder.onnx", "onnx/encoder_model_quantized.onnx", encoder),
                file("decoder.onnx", "onnx/decoder_model_merged_quantized.onnx", decoder),
                file("tokenizer.json", "tokenizer.json", (3_761_754, "7b913404bdd039af4756783218af4440bc07fb7d6d8258d677e34f95b3ec416f")),
            ]
        };
        match self {
            Size::Tiny => moonshine(
                "moonshine-tiny-ONNX/resolve/a6da1241cd305dcd64eab1edbd615f2bb9aabb95",
                (7_937_661, "c6fc4b7bc5af75c0591fd157a1f3829b533d18e9769a888fd95a62e470dd4f4a"),
                (20_243_286, "eed87831c3a6103534aae7d47a5d485025c659a1323901513961c39fe8a1a367"),
            ),
            Size::Base => moonshine(
                "moonshine-base-ONNX/resolve/b1e9b6aae3c3c7298f10c3798393fdf38e8fbbad",
                (20_513_063, "1dd9ab0a7f987113d30affcba5a068d11c8f90fa0223caa3e491ade431ad9751"),
                (42_498_870, "cc9f3cd6698a369c6008b41aa60aa3fb3322e7f03c9bdf19d8e6b7200afca4f3"),
            ),
            Size::TinyAsr => [languages::VAD, languages::language(language).2]
                .map(|(name, size, sha)| File { name, url: format!("{}{name}.gz", languages::FROM), size, sha })
                .into(),
        }
    }

    /// Bytes to download.
    pub fn download_size(self, language: &str) -> u64 {
        self.files(language).iter().map(|f| f.size).sum()
    }

    /// `~/.local/share/kairo/models/moonshine-<size>` or `…/tinyasr`.
    pub fn dir(self) -> Option<PathBuf> {
        let name = match self {
            Size::TinyAsr => self.as_str().to_owned(),
            _ => format!("moonshine-{}", self.as_str()),
        };
        directories::ProjectDirs::from("dev", "kairo", "kairo").map(|d| d.data_dir().join("models").join(name))
    }

    /// Every file is there. (Each got its name only once it was whole and
    /// its checksum matched.)
    pub fn installed(self, language: &str) -> bool {
        self.dir().is_some_and(|dir| self.files(language).iter().all(|f| dir.join(f.name).is_file()))
    }

    /// Downloads whatever is missing, reporting `(done, total)` bytes.
    /// Each file goes to a temporary name and is renamed only once its
    /// checksum matches, so a cut-off download never looks installed.
    pub fn download(self, language: &str, mut progress: impl FnMut(u64, u64)) -> Result<(), Error> {
        let dir = self.dir().ok_or(Error::NoDataDir)?;
        std::fs::create_dir_all(&dir)?;
        let total = self.download_size(language);
        let mut done = 0;
        for file in self.files(language) {
            let path = dir.join(file.name);
            if !path.is_file() {
                let temp = dir.join(format!("{}.part", file.name));
                let result = fetch(&file.url, &temp, |n| progress(done + n, total)).and_then(|hash| {
                    if hash == file.sha { Ok(()) } else { Err(Error::Checksum(file.name.to_owned())) }
                });
                let result = result.and_then(|()| if file.url.ends_with(".gz") { unzip(&temp) } else { Ok(()) });
                if let Err(e) = result {
                    let _ = std::fs::remove_file(&temp);
                    return Err(e);
                }
                std::fs::rename(&temp, &path)?;
            }
            done += file.size;
            progress(done, total);
        }
        Ok(())
    }

    pub fn remove(self) -> Result<(), Error> {
        match self.dir() {
            Some(dir) if dir.exists() => Ok(std::fs::remove_dir_all(dir)?),
            _ => Ok(()),
        }
    }
}

pub struct File {
    /// Its name on disk.
    pub name: &'static str,
    /// Where it comes from; `.gz` is unpacked.
    url: String,
    /// Of the download, with its SHA-256.
    size: u64,
    sha: &'static str,
}

/// Unpacks the gzip file `path` in its place.
fn unzip(path: &Path) -> Result<(), Error> {
    let whole = path.with_extension("whole");
    let mut out = std::fs::File::create(&whole)?;
    let result = std::io::copy(&mut flate2::read::GzDecoder::new(std::fs::File::open(path)?), &mut out).and_then(|_| out.sync_all());
    if let Err(e) = result {
        let _ = std::fs::remove_file(&whole);
        return Err(e.into());
    }
    Ok(std::fs::rename(whole, path)?)
}

/// Streams `url` to `path`; returns the SHA-256 as hex.
fn fetch(url: &str, path: &Path, mut progress: impl FnMut(u64)) -> Result<String, Error> {
    let mut response = ureq::get(url).call().map_err(|e| Error::Download(e.to_string()))?;
    let mut reader = response.body_mut().as_reader();
    let mut out = std::fs::File::create(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| Error::Download(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        done += n as u64;
        progress(done);
    }
    out.sync_all()?;
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_well_formed() {
        for size in Size::ALL {
            assert_eq!(Size::parse(size.as_str()), Some(size));
            for file in size.files("en") {
                assert!(file.size > 1_000_000, "{}", file.name);
                assert_eq!(file.sha.len(), 64);
                assert!(file.sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
                assert!(file.url.starts_with("https://huggingface.co/"));
            }
        }
        assert!(Size::Tiny.download_size("en") < Size::Base.download_size("en"));
        assert_ne!(Size::TinyAsr.files("hi")[1].name, Size::TinyAsr.files("te")[1].name);
    }

    #[test]
    fn unpacks_in_place() {
        let path = std::env::temp_dir().join(format!("kairo-unzip-{}.part", std::process::id()));
        let mut gz = flate2::write::GzEncoder::new(std::fs::File::create(&path).unwrap(), flate2::Compression::fast());
        gz.write_all(b"a model").unwrap();
        gz.finish().unwrap();
        unzip(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a model");
        // Not gzip any more: an error, and nothing left behind.
        assert!(unzip(&path).is_err());
        assert!(!path.with_extension("whole").exists());
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Downloads them for real: `cargo test -p kairo-voice -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_and_verifies() {
        for size in [Size::Base, Size::TinyAsr] {
            let mut last = (0, 0);
            size.download("en", |done, total| last = (done, total)).unwrap();
            assert!(size.installed("en"));
            assert_eq!(last.0, last.1);
        }
    }
}
