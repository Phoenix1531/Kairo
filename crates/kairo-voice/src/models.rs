//! The voice models Kairo can download: Moonshine Tiny and Base (MIT
//! licence), quantized, from Hugging Face at a pinned revision. Each
//! file is checked against its SHA-256 before it's used.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Tiny,
    Base,
}

impl Size {
    pub const ALL: [Size; 2] = [Size::Tiny, Size::Base];

    /// The name used in the config and the model's folder.
    pub fn as_str(self) -> &'static str {
        match self {
            Size::Tiny => "tiny",
            Size::Base => "base",
        }
    }

    pub fn parse(s: &str) -> Option<Size> {
        Size::ALL.into_iter().find(|size| size.as_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Size::Tiny => "Tiny",
            Size::Base => "Base",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Size::Tiny => "Fastest, good for short phrases",
            Size::Base => "More accurate, still quick",
        }
    }

    fn revision(self) -> (&'static str, &'static str) {
        match self {
            Size::Tiny => ("moonshine-tiny-ONNX", "a6da1241cd305dcd64eab1edbd615f2bb9aabb95"),
            Size::Base => ("moonshine-base-ONNX", "b1e9b6aae3c3c7298f10c3798393fdf38e8fbbad"),
        }
    }

    /// Each file's size and SHA-256, in [`FILES`] order.
    fn checksums(self) -> [(u64, &'static str); 3] {
        const TOKENIZER: (u64, &str) = (3_761_754, "7b913404bdd039af4756783218af4440bc07fb7d6d8258d677e34f95b3ec416f");
        match self {
            Size::Tiny => [
                (7_937_661, "c6fc4b7bc5af75c0591fd157a1f3829b533d18e9769a888fd95a62e470dd4f4a"),
                (20_243_286, "eed87831c3a6103534aae7d47a5d485025c659a1323901513961c39fe8a1a367"),
                TOKENIZER,
            ],
            Size::Base => [
                (20_513_063, "1dd9ab0a7f987113d30affcba5a068d11c8f90fa0223caa3e491ade431ad9751"),
                (42_498_870, "cc9f3cd6698a369c6008b41aa60aa3fb3322e7f03c9bdf19d8e6b7200afca4f3"),
                TOKENIZER,
            ],
        }
    }

    /// Bytes to download.
    pub fn download_size(self) -> u64 {
        self.checksums().iter().map(|(size, _)| size).sum()
    }

    /// `~/.local/share/kairo/models/moonshine-<size>`.
    pub fn dir(self) -> Option<PathBuf> {
        directories::ProjectDirs::from("dev", "kairo", "kairo")
            .map(|d| d.data_dir().join("models").join(format!("moonshine-{}", self.as_str())))
    }

    /// Every file is there at its full size (the checksum was checked when
    /// it was downloaded).
    pub fn installed(self) -> bool {
        let Some(dir) = self.dir() else { return false };
        FILES.iter().zip(self.checksums()).all(|(file, (size, _))| std::fs::metadata(dir.join(file.name)).is_ok_and(|m| m.len() == size))
    }

    fn url(self, file: &File) -> String {
        let (repo, revision) = self.revision();
        format!("https://huggingface.co/onnx-community/{repo}/resolve/{revision}/{}", file.remote)
    }

    /// Downloads whatever is missing, reporting `(done, total)` bytes.
    /// Each file goes to a temporary name and is renamed only once its
    /// checksum matches, so a cut-off download never looks installed.
    pub fn download(self, mut progress: impl FnMut(u64, u64)) -> Result<(), Error> {
        let dir = self.dir().ok_or(Error::NoDataDir)?;
        std::fs::create_dir_all(&dir)?;
        let total = self.download_size();
        let mut done = 0;
        for (file, (size, sha)) in FILES.iter().zip(self.checksums()) {
            let path = dir.join(file.name);
            if std::fs::metadata(&path).is_ok_and(|m| m.len() == size) {
                done += size;
                progress(done, total);
                continue;
            }
            let temp = path.with_extension("part");
            let result = fetch(&self.url(file), &temp, |n| progress(done + n, total)).and_then(|hash| {
                if hash == sha { Ok(()) } else { Err(Error::Checksum(file.name.to_owned())) }
            });
            if let Err(e) = result {
                let _ = std::fs::remove_file(&temp);
                return Err(e);
            }
            std::fs::rename(&temp, &path)?;
            done += size;
        }
        progress(total, total);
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
    /// Its path in the Hugging Face repository.
    remote: &'static str,
}

/// Encoder, decoder, tokenizer: what [`crate::moonshine::Model::load`] reads.
pub const FILES: [File; 3] = [
    File { name: "encoder.onnx", remote: "onnx/encoder_model_quantized.onnx" },
    File { name: "decoder.onnx", remote: "onnx/decoder_model_merged_quantized.onnx" },
    File { name: "tokenizer.json", remote: "tokenizer.json" },
];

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
            for (file, (bytes, sha)) in FILES.iter().zip(size.checksums()) {
                assert!(bytes > 1_000_000, "{}", file.name);
                assert_eq!(sha.len(), 64);
                assert!(sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
                assert!(size.url(file).starts_with("https://huggingface.co/onnx-community/moonshine-"));
            }
        }
        assert!(Size::Tiny.download_size() < Size::Base.download_size());
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Downloads Base for real: `cargo test -p kairo-voice -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_and_verifies_base() {
        let mut last = (0, 0);
        Size::Base.download(|done, total| last = (done, total)).unwrap();
        assert!(Size::Base.installed());
        assert_eq!(last.0, last.1);
    }
}
