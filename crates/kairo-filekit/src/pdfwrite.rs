//! A minimal PDF writer: one page per image, each page sized to its picture
//! (fitted to A4, never enlarged). Written here rather than through an
//! external tool, so it needs nothing installed and behaves the same
//! everywhere. PNGs are drawn losslessly (Flate); everything else as a JPEG,
//! where the quality setting applies.

use std::io::Write as _;
use std::path::Path;

use crate::{Error, Result};

/// A4 in points (72 per inch), the largest a page may be.
const A4: (f64, f64) = (595.28, 841.89);

/// How a page's picture is encoded in the PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// JPEG bytes.
    Dct,
    /// zlib-compressed 8-bit RGB rows: lossless.
    Flate,
}

impl Filter {
    fn name(self) -> &'static str {
        match self {
            Filter::Dct => "DCTDecode",
            Filter::Flate => "FlateDecode",
        }
    }
}

/// One page: its pixel size and the encoded picture to draw.
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub filter: Filter,
    pub data: Vec<u8>,
}

/// Encodes every picture in `images` into a page, capping the longest side at
/// `max_side`. A PNG keeps every pixel; anything else is drawn as a JPEG at
/// `quality`.
pub fn pages_from(images: &[std::path::PathBuf], quality: u8, max_side: Option<u32>) -> Result<Vec<Page>> {
    if images.is_empty() {
        return Err(Error::NoPages);
    }
    let mut pages = Vec::with_capacity(images.len());
    for path in images {
        let mut picture = crate::images::decode(path)?;
        if let Some(max) = max_side {
            if picture.width().max(picture.height()) > max {
                picture = picture.resize(max, max, image::imageops::FilterType::Lanczos3);
            }
        }
        let (width, height) = (picture.width(), picture.height());
        if width == 0 || height == 0 {
            return Err(Error::NotAnImage);
        }
        // A page is drawn without alpha, so flatten onto white as the JPG path does.
        let flat = crate::images::flatten(&picture);
        let page = if crate::images::Kind::of(path) == Some(crate::images::Kind::Png) {
            let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            zlib.write_all(flat.as_raw())?;
            Page { width, height, filter: Filter::Flate, data: zlib.finish()? }
        } else {
            let mut jpeg = Vec::new();
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(1, 100));
            image::DynamicImage::ImageRgb8(flat).write_with_encoder(encoder)?;
            Page { width, height, filter: Filter::Dct, data: jpeg }
        };
        pages.push(page);
    }
    Ok(pages)
}

/// Builds a PDF from already-encoded pages and writes it to `output`.
pub fn write_pdf(pages: &[Page], output: &Path) -> Result<()> {
    std::fs::write(output, build(pages))?;
    Ok(())
}

/// A minimal PDF: a catalog, a page tree, and for each image a page, a
/// content stream drawing it, and the picture as an image object.
fn build(pages: &[Page]) -> Vec<u8> {
    let count = pages.len();
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<u64> = vec![0];
    let kids: Vec<String> = (0..count).map(|i| format!("{} 0 R", 3 + 3 * i)).collect();

    offsets.push(out.len() as u64);
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(out.len() as u64);
    let _ = write!(out, "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {count} >>\nendobj\n", kids.join(" "));

    for (i, page) in pages.iter().enumerate() {
        let (num, content, image) = (3 + 3 * i, 4 + 3 * i, 5 + 3 * i);
        let scale = (1.0f64)
            .min(A4.0 / f64::from(page.width))
            .min(A4.1 / f64::from(page.height));
        let (w, h) = (f64::from(page.width) * scale, f64::from(page.height) * scale);

        offsets.push(out.len() as u64);
        let _ = write!(
            out,
            "{num} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] \
             /Resources << /XObject << /Im0 {image} 0 R >> >> /Contents {content} 0 R >>\nendobj\n"
        );
        let stream = format!("q\n{w:.2} 0 0 {h:.2} 0 0 cm\n/Im0 Do\nQ\n");
        offsets.push(out.len() as u64);
        let _ = write!(out, "{content} 0 obj\n<< /Length {} >>\nstream\n", stream.len());
        out.extend_from_slice(stream.as_bytes());
        out.extend_from_slice(b"endstream\nendobj\n");

        offsets.push(out.len() as u64);
        let _ = write!(
            out,
            "{image} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /{} /Length {} >>\nstream\n",
            page.width,
            page.height,
            page.filter.name(),
            page.data.len()
        );
        out.extend_from_slice(&page.data);
        out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_at = out.len() as u64;
    let size = offsets.len();
    let _ = write!(out, "xref\n0 {size}\n0000000000 65535 f \n");
    for &offset in &offsets[1..] {
        let _ = writeln!(out, "{offset:010} 00000 n ");
    }
    let _ = write!(out, "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn builds_a_valid_multipage_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        RgbaImage::from_pixel(40, 30, Rgba([200, 30, 30, 255])).save(&a).unwrap();
        RgbaImage::from_pixel(30, 40, Rgba([30, 120, 200, 255])).save(&b).unwrap();

        let pages = pages_from(&[a, b], 80, None).unwrap();
        let out = dir.path().join("joined.pdf");
        write_pdf(&pages, &out).unwrap();
        let text = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.ends_with("%%EOF\n"));
        assert_eq!(text.matches("/Type /Page ").count(), 2);
        assert_eq!(text.matches("/FlateDecode").count(), 2);
        assert!(text.contains("/Root 1 0 R"));
    }

    #[test]
    fn png_pages_keep_every_pixel_and_jpgs_stay_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        // Sharp, varied pixels: exactly what JPEG would smear.
        let png = dir.path().join("shot.png");
        let picture = image::RgbImage::from_fn(17, 9, |x, y| image::Rgb([(x * 15) as u8, (y * 28) as u8, ((x ^ y) * 9) as u8]));
        picture.save(&png).unwrap();
        let jpg = dir.path().join("photo.jpg");
        image::DynamicImage::ImageRgb8(picture.clone()).save(&jpg).unwrap();

        let out = dir.path().join("mixed.pdf");
        write_pdf(&pages_from(&[png, jpg], 80, None).unwrap(), &out).unwrap();
        let doc = lopdf::Document::load(&out).unwrap();
        let mut filters = Vec::new();
        for object in doc.objects.values() {
            let Ok(stream) = object.as_stream() else { continue };
            if stream.dict.get(b"Subtype").and_then(lopdf::Object::as_name).ok() != Some(b"Image") {
                continue;
            }
            let filter = stream.dict.get(b"Filter").and_then(lopdf::Object::as_name).unwrap().to_vec();
            if filter == b"FlateDecode" {
                assert_eq!(stream.decompressed_content().unwrap(), picture.as_raw().clone(), "lossless");
            }
            filters.push(filter);
        }
        filters.sort();
        assert_eq!(filters, [b"DCTDecode".to_vec(), b"FlateDecode".to_vec()]);
    }
}
