//! File Kit: the work behind every file operation — convert, compress, resize,
//! enhance, remove background, merge, split, PDF↔image, PDF→Word and
//! Office→PDF. No GTK here, so it can be exercised from a test or the CLI as
//! easily as from the Notch panel.

pub mod images;
pub mod office;
pub mod pdf;
pub mod pdfwrite;

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a PNG, JPG or WebP image")]
    NotAnImage,
    #[error("HEIC photos aren't supported yet")]
    NoHeic,
    #[error("File Kit can't write {0}")]
    CannotWrite(&'static str),
    #[error("{0}")]
    Image(#[from] image::ImageError),
    #[error("that PDF couldn't be read: {0}")]
    Pdf(String),
    #[error("needs {0}")]
    NeedsMore(&'static str),
    #[error("{0}")]
    BadInput(String),
    #[error("there are no pages to work with")]
    NoPages,
    #[error("{tool} isn't installed — {install}")]
    Missing { tool: &'static str, program: &'static str, install: &'static str },
    #[error("{0} failed: {1}")]
    Tool(String, String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("couldn't package the document: {0}")]
    Zip(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// What came out: the new file and the sizes before and after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub output: PathBuf,
    pub before: u64,
    pub after: u64,
}

impl Done {
    /// The saving, 0.0–1.0, or `None` when it grew or the sizes are unknown.
    pub fn saving(&self) -> Option<f64> {
        (self.before > 0 && self.after < self.before).then(|| 1.0 - self.after as f64 / self.before as f64)
    }
}

fn done(input: &Path, output: PathBuf) -> Result<Done> {
    // A tool can exit 0 without writing anything; that's a failure, not "0 B".
    if !output.exists() {
        return Err(Error::Tool("File Kit".into(), "no output file was written".into()));
    }
    Ok(Done {
        before: std::fs::metadata(input).map_or(0, |m| m.len()),
        after: std::fs::metadata(&output).map_or(0, |m| m.len()),
        output,
    })
}

/// Several inputs into one output: the sizes before are summed.
fn done_many(inputs: &[PathBuf], output: PathBuf) -> Result<Done> {
    if !output.exists() {
        return Err(Error::Tool("File Kit".into(), "no output file was written".into()));
    }
    Ok(Done {
        before: inputs.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum(),
        after: std::fs::metadata(&output).map_or(0, |m| m.len()),
        output,
    })
}

/// `photo.jpg` → `photo.png`, or with a `tag` saying what was done (for when
/// the format stays) `photo (resized).jpg`; `photo (2).jpg` or
/// `photo (resized 2).jpg` and so on if that's taken. Never overwrites.
pub fn free_path(input: &Path, extension: &str, tag: Option<&str>) -> PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let candidate = |n: u32| -> PathBuf {
        let name = match (tag, n) {
            (None, 1) => format!("{stem}.{extension}"),
            (None, n) => format!("{stem} ({n}).{extension}"),
            (Some(tag), 1) => format!("{stem} ({tag}).{extension}"),
            (Some(tag), n) => format!("{stem} ({tag} {n}).{extension}"),
        };
        input.with_file_name(name)
    };
    (1..).map(candidate).find(|p| p.symlink_metadata().is_err()).expect("a free name")
}

/// `<dir>/<base>.<extension>`, or `<base> (2).<extension>` and so on if
/// that's taken. Never overwrites.
pub fn free_name(dir: &Path, base: &str, extension: &str) -> PathBuf {
    let candidate = |n: u32| match n {
        1 => dir.join(format!("{base}.{extension}")),
        n => dir.join(format!("{base} ({n}).{extension}")),
    };
    (1..).map(candidate).find(|p| p.symlink_metadata().is_err()).expect("a free name")
}

/// A path for Ghostscript's `-sOutputFile`, where `%` starts a page-number
/// template: a literal `%` in a file name has to be doubled.
fn gs_escape(path: &Path) -> String {
    path.display().to_string().replace('%', "%%")
}

/// Joins images into one multi-page PDF (JPG/PNG → PDF), one image per page.
pub fn images_to_pdf(images: &[PathBuf], name_from: &Path, quality: u8, max_side: Option<u32>) -> Result<Done> {
    let pages = pdfwrite::pages_from(images, quality, max_side)?;
    let output = free_path(name_from, "pdf", None);
    pdfwrite::write_pdf(&pages, &output)?;
    done_many(images, output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn images_become_one_pdf_and_free_paths_never_clash() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("one.png");
        let b = dir.path().join("two.jpg");
        RgbaImage::from_pixel(40, 30, Rgba([200, 30, 30, 255])).save(&a).unwrap();
        let rgb = image::RgbImage::from_pixel(30, 40, image::Rgb([30, 120, 200]));
        image::DynamicImage::ImageRgb8(rgb).save(&b).unwrap();

        let done = images_to_pdf(&[a.clone(), b.clone()], &a, 80, None).unwrap();
        assert_eq!(done.output, dir.path().join("one.pdf"));
        assert!(done.after > 0);
        let text = String::from_utf8_lossy(&std::fs::read(&done.output).unwrap()).into_owned();
        assert_eq!(text.matches("/Type /Page ").count(), 2);
    }

    #[test]
    fn a_free_path_is_always_available() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("photo.jpg");
        std::fs::write(&input, b"x").unwrap();
        let first = free_path(&input, "png", None);
        std::fs::write(&first, b"y").unwrap();
        let second = free_path(&input, "png", None);
        assert_ne!(first, second);
        assert!(second.to_string_lossy().contains("(2)"));
    }
}
