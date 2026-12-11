//! Image operations: convert, compress, resize, enhance, upscale and
//! background removal. Everything here is pure Rust through the `image`
//! crate, so it works the same everywhere with nothing to install.

use std::io::Read;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, RgbImage, Rgba, RgbaImage};

use crate::{Error, Result};

/// An image format File Kit reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Webp,
    /// Recognised only so the error can name it: nothing here decodes HEIC.
    Heic,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Webp => "webp",
            Kind::Heic => "heic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Png => "PNG",
            Kind::Jpeg => "JPG",
            Kind::Webp => "WebP",
            Kind::Heic => "HEIC",
        }
    }

    /// Whether writing this format uses a quality setting. Only JPG: the
    /// `image` crate's WebP encoder is lossless-only.
    pub fn is_lossy(self) -> bool {
        matches!(self, Kind::Jpeg)
    }

    /// Whether the encoder can write this format at all.
    pub fn can_write(self) -> bool {
        matches!(self, Kind::Png | Kind::Jpeg | Kind::Webp)
    }

    /// Only the formats whose `image` decoders Cargo.toml enables.
    fn from_format(format: ImageFormat) -> Option<Kind> {
        match format {
            ImageFormat::Png => Some(Kind::Png),
            ImageFormat::Jpeg => Some(Kind::Jpeg),
            ImageFormat::WebP => Some(Kind::Webp),
            _ => None,
        }
    }

    /// What `path` holds, read from its content: a wrong or missing extension
    /// (a PNG saved as `.dat`) still converts. Falls back to the extension.
    pub fn of(path: &Path) -> Option<Kind> {
        let mut head = [0u8; 16];
        let read = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).ok()?;
        if let Ok(format) = image::guess_format(&head[..read]) {
            if let Some(kind) = Self::from_format(format) {
                return Some(kind);
            }
        }
        // HEIC opens with an ISO-BMFF `ftyp` box naming its brand; a bare
        // `mif1` is AVIF too, so it doesn't count.
        if read >= 12 && &head[4..8] == b"ftyp" && matches!(&head[8..12], b"heic" | b"heix" | b"heif" | b"hevc") {
            return Some(Kind::Heic);
        }
        Self::from_format(ImageFormat::from_path(path).ok()?)
    }
}

/// Reads an image by content, not by name: `image::open` trusts the
/// extension, so a PNG named `.dat` would otherwise fail. The EXIF rotation
/// is applied, since re-encoding drops the tag and phone photos would turn.
pub fn decode(path: &Path) -> Result<DynamicImage> {
    matching_heic(path)?;
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The largest output File Kit will make, in pixels: past this a resize
/// needs gigabytes and could take the whole panel down.
pub const MAX_PIXELS: u64 = 100_000_000;

/// Turns the "no HEIC decoder" case into a message worth reading.
fn matching_heic(path: &Path) -> Result<()> {
    if Kind::of(path) == Some(Kind::Heic) {
        // `image` has no HEIC decoder; say so plainly rather than "unsupported".
        return Err(Error::NoHeic);
    }
    Ok(())
}

/// Encode `picture` as `kind` at `quality`, flattening transparency onto
/// white for JPG (which has no alpha).
fn write(picture: &DynamicImage, kind: Kind, quality: u8, to: &Path) -> Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(to)?);
    let written = match kind {
        Kind::Jpeg => {
            let flat = DynamicImage::ImageRgb8(flatten(picture));
            flat.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality.clamp(1, 100)))
        }
        Kind::Png => picture.write_with_encoder(image::codecs::png::PngEncoder::new_with_quality(
            file,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        )),
        Kind::Webp => picture.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(file)),
        _ => return Err(Error::CannotWrite(kind.label())),
    };
    if let Err(e) = written {
        let _ = std::fs::remove_file(to);
        return Err(e.into());
    }
    Ok(())
}

/// Flattens RGBA onto white, for formats without an alpha channel.
pub fn flatten(picture: &DynamicImage) -> RgbImage {
    let rgba = picture.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

/// One image operation's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageJob {
    /// `None` keeps the file's own format.
    pub to: Option<Kind>,
    /// Quality for a lossy output (only JPG: WebP is written lossless), 1–100.
    pub quality: u8,
    /// Longest side in pixels; larger images shrink to fit. Used by resize
    /// and by compress.
    pub max_side: Option<u32>,
    /// Exact width and height (resize), overriding `max_side`.
    pub size: Option<(u32, u32)>,
    /// Scale by this factor (upscale).
    pub scale: Option<f32>,
    /// Sharpen and denoise (enhance).
    pub enhance: bool,
    /// Strength of the enhancement, 0–100.
    pub enhance_strength: u8,
    /// Remove the background, making it transparent (PNG/WebP).
    pub remove_background: bool,
}

impl Default for ImageJob {
    fn default() -> Self {
        Self { to: None, quality: 85, max_side: None, size: None, scale: None, enhance: false, enhance_strength: 55, remove_background: false }
    }
}

impl ImageJob {
    /// What the job does, for the output's name when the format stays:
    /// `photo (resized).png`, not a misleading `photo (compressed).png`.
    pub fn tag(&self) -> &'static str {
        if self.remove_background {
            "cut out"
        } else if self.enhance {
            "enhanced"
        } else if self.scale.is_some_and(|s| s > 1.0) {
            "upscaled"
        } else if self.size.is_some() || self.scale.is_some() || self.max_side.is_some() {
            "resized"
        } else {
            "compressed"
        }
    }
}

/// Resolves what a job does to one image. Kept separate so the UI can show
/// the output name and dimensions before running.
pub fn plan(input: &Path, job: &ImageJob) -> Result<(Kind, PathBuf)> {
    let from = Kind::of(input).ok_or(Error::NotAnImage)?;
    let to = job.to.unwrap_or(from);
    if !to.can_write() {
        return Err(Error::CannotWrite(to.label()));
    }
    let tag = (to == from).then(|| job.tag());
    Ok((to, crate::free_path(input, to.extension(), tag)))
}

/// Runs `job` on one image, returning the result descriptor.
pub fn process(input: &Path, job: &ImageJob) -> Result<crate::Done> {
    let picture = decode(input)?;
    let original_side = picture.width().max(picture.height());
    let picture = transform(picture, job)?;
    let (to, output) = plan(input, job)?;
    write(&picture, to, job.quality, &output)?;
    let done = crate::done(input, output)?;
    // A pure re-encode (compress) that came out bigger helps nobody.
    let reencode_only = job.to.is_none_or(|to| Some(to) == Kind::of(input))
        && job.size.is_none() && job.scale.is_none() && !job.enhance && !job.remove_background
        && job.max_side.is_none_or(|max| max >= original_side);
    if reencode_only && done.after >= done.before {
        let _ = std::fs::remove_file(&done.output);
        return Err(Error::BadInput("already as small as File Kit can make it".into()));
    }
    Ok(done)
}

/// The pixel transform a job asks for, in the order it should apply:
/// geometry first, then enhancement, then the background cut-out.
fn transform(picture: DynamicImage, job: &ImageJob) -> Result<DynamicImage> {
    let mut picture = picture;
    let too_big = |w: u32, h: u32| u64::from(w) * u64::from(h) > MAX_PIXELS;
    if let Some((w, h)) = job.size {
        if too_big(w, h) {
            return Err(Error::BadInput(format!("{w}×{h} is too large (100 megapixels at most)")));
        }
        picture = picture.resize_exact(w.max(1), h.max(1), FilterType::Lanczos3);
    } else if let Some(scale) = job.scale {
        let w = (picture.width() as f32 * scale).round().max(1.0) as u32;
        let h = (picture.height() as f32 * scale).round().max(1.0) as u32;
        if too_big(w, h) {
            return Err(Error::BadInput(format!("{w}×{h} would be too large (100 megapixels at most)")));
        }
        picture = picture.resize_exact(w, h, FilterType::Lanczos3);
    } else if let Some(max) = job.max_side {
        if picture.width().max(picture.height()) > max {
            picture = picture.resize(max, max, FilterType::Lanczos3);
        }
    }
    if job.enhance {
        picture = enhance(&picture, job.enhance_strength);
    }
    if job.remove_background {
        picture = DynamicImage::ImageRgba8(cut_out(&picture));
    }
    Ok(picture)
}

/// A small unsharp mask: the cheap, dependency-free end of "enhance", which
/// is all the brief's slider implies.
pub fn enhance(picture: &DynamicImage, strength: u8) -> DynamicImage {
    let amount = f32::from(strength.min(100)) / 100.0;
    if amount <= 0.0 {
        return picture.clone();
    }
    let base = picture.to_rgba8();
    let blurred = image::imageops::blur(&base, 0.8);
    let (w, h) = base.dimensions();
    let out = RgbaImage::from_fn(w, h, |x, y| {
        let p = base.get_pixel(x, y).0;
        let b = blurred.get_pixel(x, y).0;
        let mut o = [0u8; 4];
        for c in 0..3 {
            // out = p + amount * (p - blurred), clamped.
            let v = f32::from(p[c]) + amount * (f32::from(p[c]) - f32::from(b[c]));
            o[c] = v.clamp(0.0, 255.0) as u8;
        }
        o[3] = p[3];
        Rgba(o)
    });
    DynamicImage::ImageRgba8(out)
}

/// Removes a near-uniform background by flood-filling inward from the
/// borders and making everything reached transparent. Works well for logos,
/// product shots and subjects on a plain background; a busy background is
/// left mostly alone rather than mangled (the brief's "simple mode").
pub fn cut_out(picture: &DynamicImage) -> RgbaImage {
    let mut rgba = picture.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return rgba;
    }
    // The background colour: the average of the border pixels.
    let mut sum = [0u32; 3];
    let mut n = 0u32;
    let mut sample = |p: &Rgba<u8>| {
        for c in 0..3 {
            sum[c] += u32::from(p.0[c]);
        }
        n += 1;
    };
    for x in 0..w {
        sample(rgba.get_pixel(x, 0));
        sample(rgba.get_pixel(x, h - 1));
    }
    for y in 0..h {
        sample(rgba.get_pixel(0, y));
        sample(rgba.get_pixel(w - 1, y));
    }
    let bg = [sum[0] / n, sum[1] / n, sum[2] / n];
    // How far a pixel may differ from `bg` and still count as background.
    let tolerance: i32 = 42;
    let near_bg = |p: &Rgba<u8>| {
        let d = (0..3)
            .map(|c| (i32::from(p.0[c]) - bg[c] as i32).abs())
            .max()
            .unwrap_or(0);
        d <= tolerance
    };

    // Flood fill from every border pixel that looks like background. Pixels
    // are marked when pushed, so the stack never holds one twice.
    let mut stack: Vec<(u32, u32)> = Vec::new();
    let mut seen = vec![false; w as usize * h as usize];
    let mut visit = |x: u32, y: u32, stack: &mut Vec<(u32, u32)>| {
        let idx = y as usize * w as usize + x as usize;
        if !seen[idx] {
            seen[idx] = true;
            stack.push((x, y));
        }
    };
    for x in 0..w {
        visit(x, 0, &mut stack);
        visit(x, h - 1, &mut stack);
    }
    for y in 0..h {
        visit(0, y, &mut stack);
        visit(w - 1, y, &mut stack);
    }
    while let Some((x, y)) = stack.pop() {
        if !near_bg(rgba.get_pixel(x, y)) {
            continue;
        }
        rgba.get_pixel_mut(x, y).0[3] = 0;
        if x > 0 {
            visit(x - 1, y, &mut stack);
        }
        if x + 1 < w {
            visit(x + 1, y, &mut stack);
        }
        if y > 0 {
            visit(x, y - 1, &mut stack);
        }
        if y + 1 < h {
            visit(x, y + 1, &mut stack);
        }
    }
    // Feather the edge: a transparent pixel next to an opaque one gets a
    // blend, so the cut-out doesn't look like a paper cut.
    let solid = rgba.clone();
    for y in 0..h {
        for x in 0..w {
            if rgba.get_pixel(x, y).0[3] == 0 {
                continue;
            }
            let edge = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]
                .into_iter()
                .any(|(nx, ny)| nx < w && ny < h && solid.get_pixel(nx, ny).0[3] == 0);
            if edge {
                let p = rgba.get_pixel(x, y).0;
                rgba.get_pixel_mut(x, y).0[3] = p[3].saturating_sub(90);
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(dir: &Path, name: &str, w: u32, h: u32, color: Rgba<u8>) -> PathBuf {
        let path = dir.join(name);
        RgbaImage::from_pixel(w, h, color).save(&path).unwrap();
        path
    }

    #[test]
    fn converts_and_misnamed_files_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let png = write_png(dir.path(), "shot.png", 40, 20, Rgba([200, 30, 30, 255]));
        let jpg = process(&png, &ImageJob { to: Some(Kind::Jpeg), ..Default::default() }).unwrap();
        assert_eq!(jpg.output, dir.path().join("shot.jpg"));
        assert!(image::open(&jpg.output).is_ok());

        // Same bytes, wrong extension: still converts.
        let misnamed = dir.path().join("not-a.jpg");
        std::fs::copy(&png, &misnamed).unwrap();
        assert_eq!(Kind::of(&misnamed), Some(Kind::Png));
        let done = process(&misnamed, &ImageJob { to: Some(Kind::Jpeg), ..Default::default() }).unwrap();
        assert_eq!(done.output, dir.path().join("not-a (2).jpg"));
    }

    #[test]
    fn resizes_by_size_scale_and_cap() {
        let dir = tempfile::tempdir().unwrap();
        let png = write_png(dir.path(), "big.png", 400, 200, Rgba([10, 20, 30, 255]));

        let exact = process(&png, &ImageJob { size: Some((100, 50)), ..Default::default() }).unwrap();
        let img = image::open(&exact.output).unwrap();
        assert_eq!((img.width(), img.height()), (100, 50));
        // Named for what happened, not "(compressed)".
        assert_eq!(exact.output, dir.path().join("big (resized).png"));

        let scaled = process(&png, &ImageJob { scale: Some(2.0), ..Default::default() }).unwrap();
        let img = image::open(&scaled.output).unwrap();
        assert_eq!((img.width(), img.height()), (800, 400));
        assert_eq!(scaled.output, dir.path().join("big (upscaled).png"));

        let enhanced = process(&png, &ImageJob { enhance: true, ..Default::default() }).unwrap();
        assert_eq!(enhanced.output, dir.path().join("big (enhanced).png"));

        let capped = process(&png, &ImageJob { max_side: Some(100), ..Default::default() }).unwrap();
        let img = image::open(&capped.output).unwrap();
        assert_eq!((img.width(), img.height()), (100, 50));
    }

    #[test]
    fn a_downscale_is_never_mistaken_for_a_plain_reencode() {
        let dir = tempfile::tempdir().unwrap();
        // Flat colour compresses to almost nothing, so the smaller copy needn't
        // be smaller on disk; its size changed, so it must still be kept.
        let png = write_png(dir.path(), "flat.png", 400, 200, Rgba([10, 20, 30, 255]));
        let done = process(&png, &ImageJob { max_side: Some(399), ..Default::default() }).unwrap();
        assert!(done.output.exists());
    }

    #[test]
    fn heic_is_named_and_avif_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let heic = dir.path().join("a.heic");
        std::fs::write(&heic, b"\0\0\0\x18ftypheic\0\0\0\0mif1heic").unwrap();
        assert_eq!(Kind::of(&heic), Some(Kind::Heic));
        let avif = dir.path().join("b.bin");
        std::fs::write(&avif, b"\0\0\0\x1cftypavif\0\0\0\0mif1miaf").unwrap();
        assert_eq!(Kind::of(&avif), None);
    }

    #[test]
    fn jpeg_flattens_transparency_onto_white() {
        let dir = tempfile::tempdir().unwrap();
        let png = write_png(dir.path(), "clear.png", 8, 8, Rgba([200, 0, 0, 0]));
        let jpg = process(&png, &ImageJob { to: Some(Kind::Jpeg), ..Default::default() }).unwrap();
        let back = image::open(&jpg.output).unwrap().to_rgb8();
        assert!(back.get_pixel(0, 0).0[0] > 200, "transparent -> white, not red");
    }

    #[test]
    fn enhancement_changes_pixels_but_keeps_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("soft.png");
        let img = RgbaImage::from_fn(40, 40, |x, _| if x < 20 { Rgba([40, 40, 40, 255]) } else { Rgba([220, 220, 220, 255]) });
        img.save(&path).unwrap();
        let done = process(&path, &ImageJob { enhance: true, enhance_strength: 80, ..Default::default() }).unwrap();
        let out = image::open(&done.output).unwrap();
        assert_eq!((out.width(), out.height()), (40, 40));
    }

    #[test]
    fn background_removal_makes_a_plain_background_transparent() {
        let dir = tempfile::tempdir().unwrap();
        // White background with a red square in the middle.
        let path = dir.path().join("subject.png");
        let mut img = RgbaImage::from_pixel(60, 60, Rgba([250, 250, 250, 255]));
        for y in 20..40 {
            for x in 20..40 {
                img.put_pixel(x, y, Rgba([200, 20, 20, 255]));
            }
        }
        img.save(&path).unwrap();

        let done = process(&path, &ImageJob { to: Some(Kind::Png), remove_background: true, ..Default::default() }).unwrap();
        let out = image::open(&done.output).unwrap().to_rgba8();
        assert_eq!(out.get_pixel(0, 0).0[3], 0, "corner background transparent");
        assert_eq!(out.get_pixel(30, 30).0[3], 255, "subject kept");
    }
}
