//! The file converter: images between PNG, JPG and WebP (resized and
//! compressed if asked), and smaller PDFs through Ghostscript. Results go
//! next to the original under a new name; nothing is overwritten.

use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat, imageops::FilterType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    /// Lossless: the only WebP the image crate writes.
    Webp,
}

impl ImageKind {
    pub fn extension(self) -> &'static str {
        match self {
            ImageKind::Png => "png",
            ImageKind::Jpeg => "jpg",
            ImageKind::Webp => "webp",
        }
    }

    pub fn of(path: &Path) -> Option<ImageKind> {
        match ImageFormat::from_path(path).ok()? {
            ImageFormat::Png => Some(ImageKind::Png),
            ImageFormat::Jpeg => Some(ImageKind::Jpeg),
            ImageFormat::WebP => Some(ImageKind::Webp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageJob {
    /// `None` keeps the file's own format.
    pub to: Option<ImageKind>,
    /// JPG quality, 1–100.
    pub quality: u8,
    /// Longest side in pixels; larger images shrink to fit, smaller stay.
    pub max_side: Option<u32>,
}

/// How hard to squeeze a PDF (Ghostscript's presets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfLevel {
    /// 72 dpi images: for reading on screen.
    Smallest,
    /// 150 dpi: still prints fine.
    Balanced,
    /// 300 dpi: print quality.
    High,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a PNG, JPG or WebP image")]
    NotAnImage,
    #[error("{0}")]
    Image(#[from] image::ImageError),
    #[error("Ghostscript isn't installed (sudo apt install ghostscript)")]
    NoGhostscript,
    #[error("Ghostscript failed: {0}")]
    Ghostscript(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// What came out: the new file, and the sizes before and after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub output: PathBuf,
    pub before: u64,
    pub after: u64,
}

pub fn image(input: &Path, job: &ImageJob) -> Result<Done, Error> {
    let from = ImageKind::of(input).ok_or(Error::NotAnImage)?;
    let to = job.to.unwrap_or(from);
    let mut picture = image::open(input)?;
    if let Some(max) = job.max_side {
        if picture.width().max(picture.height()) > max {
            picture = picture.resize(max, max, FilterType::Lanczos3);
        }
    }
    let output = free_path(input, to.extension(), to == from);
    let file = std::io::BufWriter::new(std::fs::File::create(&output)?);
    let written = match to {
        ImageKind::Jpeg => {
            // JPG has no transparency: flatten onto white.
            let flat = DynamicImage::ImageRgb8(flatten(&picture));
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, job.quality.clamp(1, 100));
            flat.write_with_encoder(encoder)
        }
        ImageKind::Png => picture.write_with_encoder(image::codecs::png::PngEncoder::new_with_quality(
            file,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        )),
        ImageKind::Webp => picture.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(file)),
    };
    if let Err(e) = written {
        let _ = std::fs::remove_file(&output);
        return Err(e.into());
    }
    done(input, output)
}

fn flatten(picture: &DynamicImage) -> image::RgbImage {
    let rgba = picture.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

pub fn pdf(input: &Path, level: PdfLevel) -> Result<Done, Error> {
    let preset = match level {
        PdfLevel::Smallest => "/screen",
        PdfLevel::Balanced => "/ebook",
        PdfLevel::High => "/printer",
    };
    let output = free_path(input, "pdf", true);
    let status = std::process::Command::new("gs")
        .args(["-sDEVICE=pdfwrite", "-dCompatibilityLevel=1.5", "-dNOPAUSE", "-dQUIET", "-dBATCH", "-dSAFER"])
        .arg(format!("-dPDFSETTINGS={preset}"))
        .arg(format!("-sOutputFile={}", output.display()))
        .arg(input)
        .output();
    let out = match status {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NoGhostscript),
        Err(e) => return Err(e.into()),
    };
    if !out.status.success() {
        let _ = std::fs::remove_file(&output);
        let message = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Ghostscript(message.lines().next().unwrap_or("unknown error").to_owned()));
    }
    done(input, output)
}

fn done(input: &Path, output: PathBuf) -> Result<Done, Error> {
    Ok(Done { before: std::fs::metadata(input)?.len(), after: std::fs::metadata(&output)?.len(), output })
}

/// `photo.jpg` → `photo.png`, or `photo (compressed).jpg` when the format
/// stays; `photo (compressed 2).jpg` and so on if that's taken.
fn free_path(input: &Path, extension: &str, same_format: bool) -> PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let candidate = |n: u32| -> PathBuf {
        let name = match (same_format, n) {
            (false, 1) => format!("{stem}.{extension}"),
            (false, n) => format!("{stem} ({n}).{extension}"),
            (true, 1) => format!("{stem} (compressed).{extension}"),
            (true, n) => format!("{stem} (compressed {n}).{extension}"),
        };
        input.with_file_name(name)
    };
    (1..).map(candidate).find(|p| p.symlink_metadata().is_err()).expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_images_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("shot.png");
        let picture = image::RgbaImage::from_fn(400, 200, |x, y| image::Rgba([x as u8, y as u8, 90, if x < 20 { 0 } else { 255 }]));
        picture.save(&png).unwrap();

        let jpg = image(&png, &ImageJob { to: Some(ImageKind::Jpeg), quality: 80, max_side: Some(100) }).unwrap();
        assert_eq!(jpg.output, dir.path().join("shot.jpg"));
        let back = image::open(&jpg.output).unwrap();
        assert_eq!((back.width(), back.height()), (100, 50));
        // Transparent pixels became white, not black.
        assert!(back.to_rgb8().get_pixel(0, 0).0[2] > 200);

        let again = image(&png, &ImageJob { to: Some(ImageKind::Jpeg), quality: 80, max_side: None }).unwrap();
        assert_eq!(again.output, dir.path().join("shot (2).jpg"));
        let same = image(&png, &ImageJob { to: None, quality: 80, max_side: None }).unwrap();
        assert_eq!(same.output, dir.path().join("shot (compressed).png"));
        let webp = image(&png, &ImageJob { to: Some(ImageKind::Webp), quality: 80, max_side: None }).unwrap();
        assert!(image::open(webp.output).is_ok());
        assert!(matches!(
            image(&dir.path().join("x.txt"), &ImageJob { to: None, quality: 80, max_side: None }),
            Err(Error::NotAnImage)
        ));
    }

    #[test]
    fn compresses_pdfs() {
        if std::process::Command::new("gs").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("doc.pdf");
        // A one-page PDF, written by Ghostscript itself.
        let ok = std::process::Command::new("gs")
            .args(["-sDEVICE=pdfwrite", "-dNOPAUSE", "-dBATCH", "-dQUIET", "-dSAFER"])
            .arg(format!("-sOutputFile={}", input.display()))
            .args(["-c", "showpage"])
            .status()
            .unwrap();
        assert!(ok.success());
        let done = pdf(&input, PdfLevel::Balanced).unwrap();
        assert_eq!(done.output, dir.path().join("doc (compressed).pdf"));
        assert!(done.after > 0);
    }
}
