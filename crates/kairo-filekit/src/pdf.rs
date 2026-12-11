//! PDF operations. Structural work (merge, split, page counts, text) is pure
//! Rust through `lopdf`, so it needs nothing installed. Rasterising and heavy
//! compression shell out to the tools every desktop already has (`gs`), and
//! PDF-to-Word writes a real `.docx` from the text `lopdf` extracts.

use std::path::{Path, PathBuf};
use std::process::Command;

use lopdf::{Document, Object};

use crate::{Error, Result};

fn open(path: &Path) -> Result<Document> {
    Document::load(path).map_err(|e| Error::Pdf(e.to_string()))
}

/// How many pages a PDF has.
pub fn page_count(path: &Path) -> Result<usize> {
    Ok(open(path)?.get_pages().len())
}

/// Joins PDFs into one, in the given order. Follows `lopdf`'s own merge
/// recipe so page numbering, the page tree and the catalog come out correct.
pub fn merge(inputs: &[PathBuf], name_from: &Path) -> Result<crate::Done> {
    if inputs.len() < 2 {
        return Err(Error::NeedsMore("at least two PDFs"));
    }
    // Start from the first document: its catalog, page tree and trailer are
    // already valid, so the rest only have to be appended to it.
    let mut document = open(&inputs[0])?;
    let pages_id = document
        .catalog()
        .and_then(|cat| cat.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|_| Error::Pdf("the first PDF has no page tree".into()))?;
    let mut kids: Vec<Object> = document
        .get_dictionary(pages_id)
        .and_then(|pages| pages.get(b"Kids"))
        .and_then(Object::as_array).cloned()
        .unwrap_or_default();
    // `Kids` may hold intermediate page-tree nodes, so `Count` (the number of
    // leaf pages) comes from the first document's own page list, not `kids`.
    let mut count = document.get_pages().len() as i64;

    let mut max_id = document.objects.keys().map(|(n, _)| *n).max().unwrap_or(0) + 1;
    for path in &inputs[1..] {
        let mut doc = open(path)?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        // The pages first (their /Parent points at our tree), then everything
        // else they reference. Outlines are dropped: they can't merge safely.
        for page_id in doc.get_pages().into_values() {
            if let Ok(mut page) = doc.get_object(page_id).and_then(Object::as_dict).cloned() {
                inherit(&doc, &mut page);
                page.set("Parent", Object::Reference(pages_id));
                document.objects.insert(page_id, Object::Dictionary(page));
                kids.push(Object::Reference(page_id));
                count += 1;
            }
        }
        for (object_id, object) in doc.objects {
            if object.type_name().is_ok_and(|t| matches!(t, b"Outlines" | b"Outline")) {
                continue;
            }
            document.objects.entry(object_id).or_insert(object);
        }
    }

    if let Some(pages) = document.objects.get_mut(&pages_id).and_then(|o| o.as_dict_mut().ok()) {
        pages.set("Kids", kids.clone());
        pages.set("Count", count);
    }
    document.max_id = document.objects.keys().map(|(n, _)| *n).max().unwrap_or(0) + 1;

    let output = crate::free_path(name_from, "pdf", None);
    document.save(&output).map_err(|e| Error::Pdf(e.to_string()))?;
    crate::done_many(inputs, output)
}

/// Copies onto `page` the attributes it inherits from its old page tree, which
/// it loses when moved under another: without them it can render blank.
fn inherit(doc: &Document, page: &mut lopdf::Dictionary) {
    const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
    let mut parent = page.get(b"Parent").and_then(Object::as_reference).ok();
    // Bounded, so a malformed tree that loops can't hang the merge.
    for _ in 0..32 {
        let Some(node) = parent.and_then(|id| doc.get_dictionary(id).ok()) else { break };
        for key in INHERITABLE {
            if !page.has(key) {
                if let Ok(value) = node.get(key) {
                    page.set(key, value.clone());
                }
            }
        }
        parent = node.get(b"Parent").and_then(Object::as_reference).ok();
    }
}

/// A split: which pages to take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Split {
    /// Every page to its own file.
    All,
    /// The given 1-based page numbers into one new PDF, in the document's
    /// own page order.
    Pages(Vec<u32>),
}

/// Splits a PDF.
pub fn split(input: &Path, how: &Split) -> Result<crate::Done> {
    let base = open(input)?;
    let total = base.get_pages().len();
    match how {
        Split::Pages(wanted) => {
            let wanted: Vec<u32> = wanted.iter().copied().filter(|p| *p >= 1 && *p as usize <= total).collect();
            if wanted.is_empty() {
                return Err(Error::BadInput("no pages selected".into()));
            }
            let mut doc = base;
            let drop: Vec<u32> = (1..=total as u32).filter(|n| !wanted.contains(n)).collect();
            doc.delete_pages(&drop);
            // `delete_pages` leaves the removed pages' content and images behind.
            doc.prune_objects();
            doc.renumber_objects();
            let output = crate::free_path(input, "pdf", Some("pages"));
            doc.save(&output).map_err(|e| Error::Pdf(e.to_string()))?;
            crate::done(input, output)
        }
        Split::All => {
            let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = input.parent().unwrap_or(Path::new("."));
            let mut first: Option<PathBuf> = None;
            for n in 1..=total as u32 {
                let mut doc = base.clone();
                let drop: Vec<u32> = (1..=total as u32).filter(|p| *p != n).collect();
                doc.delete_pages(&drop);
                doc.prune_objects();
                doc.renumber_objects();
                let out = crate::free_name(dir, &format!("{stem} - page {n}"), "pdf");
                doc.save(&out).map_err(|e| Error::Pdf(e.to_string()))?;
                first.get_or_insert(out);
            }
            crate::done(input, first.ok_or(Error::NoPages)?)
        }
    }
}

/// How hard to squeeze a PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Smallest,
    Balanced,
    High,
}

/// Compresses a PDF with Ghostscript's presets.
pub fn compress(input: &Path, level: Level) -> Result<crate::Done> {
    let preset = match level {
        Level::Smallest => "/screen",
        Level::Balanced => "/ebook",
        Level::High => "/printer",
    };
    let output = crate::free_path(input, "pdf", Some("compressed"));
    let status = Command::new("gs")
        .args(["-sDEVICE=pdfwrite", "-dCompatibilityLevel=1.5", "-dNOPAUSE", "-dQUIET", "-dBATCH", "-dSAFER"])
        .arg(format!("-dPDFSETTINGS={preset}"))
        .arg(format!("-sOutputFile={}", crate::gs_escape(&output)))
        .arg(input)
        .output();
    let out = match status {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Missing { tool: "ghostscript", program: "gs", install: "sudo apt install ghostscript" })
        }
        Err(e) => return Err(e.into()),
    };
    if !out.status.success() {
        let _ = std::fs::remove_file(&output);
        let message = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Tool("Ghostscript".into(), message.lines().next().unwrap_or("failed").to_owned()));
    }
    crate::done(input, output)
}

/// Rasterises a PDF's pages to images with Ghostscript. `pages` is 1-based
/// and inclusive; `None` means every page.
pub fn to_images(input: &Path, format: crate::images::Kind, pages: Option<Vec<u32>>, dpi: u32) -> Result<crate::Done> {
    let device = match format {
        crate::images::Kind::Png => "png16m",
        crate::images::Kind::Jpeg => "jpeg",
        _ => return Err(Error::BadInput("choose JPG or PNG".into())),
    };
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = input.parent().unwrap_or(Path::new("."));
    let Some(gs) = which("gs") else {
        return Err(Error::Missing { tool: "ghostscript", program: "gs", install: "sudo apt install ghostscript" });
    };
    // Render into a private folder beside the PDF, then move each page to a
    // free name: Ghostscript would overwrite existing `page-1.png`s otherwise.
    let staging = tempfile::Builder::new().prefix(".kairo-filekit-").tempdir_in(dir)?;
    let output_arg = format!("-sOutputFile={}/page-%d.{}", crate::gs_escape(staging.path()), format.extension());
    let mut command = Command::new(gs);
    // `-sDEVICE=jpeg` as one token and the output file last-but-one: on
    // Ghostscript 10 a bare `-sDEVICE jpeg` pair is dropped when other
    // `-sFoo=bar` options follow, and it would print "Unknown device".
    let resolution = format!("-r{dpi}");
    command.args([
        "-dQUIET", "-dSAFER", "-dNOPAUSE", "-dBATCH", "-dTextAlphaBits=4", "-dGraphicsAlphaBits=4",
        &resolution,
        &format!("-sDEVICE={device}"),
        &output_arg,
    ]);
    let mut first_page = 1;
    if let Some(list) = pages.as_ref().filter(|p| !p.is_empty()) {
        // `-dFirstPage`/`-dLastPage` take a contiguous range; a set of pages
        // would need one gs run each, so this covers the common "range" case.
        first_page = *list.iter().min().unwrap();
        let last_page = *list.iter().max().unwrap();
        command.arg(format!("-dFirstPage={first_page}"));
        command.arg(format!("-dLastPage={last_page}"));
    }
    command.arg(input);
    let out = command.output()?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Tool("Ghostscript".into(), msg.lines().next().unwrap_or("failed").to_owned()));
    }
    // Ghostscript numbers its files from 1 whatever the first page was.
    let mut first: Option<PathBuf> = None;
    for i in 1.. {
        let rendered = staging.path().join(format!("page-{i}.{}", format.extension()));
        if !rendered.exists() {
            break;
        }
        let page = first_page + i - 1;
        let target = crate::free_name(dir, &format!("{stem} - page {page}"), format.extension());
        std::fs::rename(&rendered, &target)?;
        first.get_or_insert(target);
    }
    let first = first.ok_or_else(|| Error::Tool("Ghostscript".into(), "no images were produced".into()))?;
    crate::done(input, first)
}

/// Extracts a PDF's text into a real `.docx` (a zip of Word XML).
pub fn to_word(input: &Path) -> Result<crate::Done> {
    let doc = open(input)?;
    let numbers: Vec<u32> = doc.get_pages().keys().copied().collect();
    let text = doc.extract_text(&numbers).map_err(|e| Error::Pdf(e.to_string()))?;
    if text.trim().is_empty() {
        return Err(Error::BadInput("this PDF has no selectable text (is it a scan?)".into()));
    }
    let output = crate::free_path(input, "docx", None);
    write_docx(&output, &text)?;
    crate::done(input, output)
}

/// `program`'s full path if it's on `$PATH`.
fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(program)).find(|p| p.is_file())
}

/// Writes `text` as a minimal Word document: the smallest `.docx` Word and
/// LibreOffice both open, one paragraph per line.
fn write_docx(path: &Path, text: &str) -> Result<()> {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for line in text.lines() {
        body.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
        body.push_str(&xml_escape(line));
        body.push_str("</w:t></w:r></w:p>");
    }
    body.push_str("</w:body></w:document>");
    // A `.docx` is a zip; any write error becomes one readable message.
    let packaging = || -> std::result::Result<(), Box<dyn std::error::Error>> {
        use std::io::Write as _;
        let file = std::fs::File::create(path)?;
        let mut zip = zip::ZipWriter::new(file);
        let opts: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("[Content_Types].xml", opts)?;
        zip.write_all(CONTENT_TYPES.as_bytes())?;
        zip.start_file("_rels/.rels", opts)?;
        zip.write_all(RELS.as_bytes())?;
        zip.start_file("word/document.xml", opts)?;
        zip.write_all(body.as_bytes())?;
        zip.finish()?;
        Ok(())
    };
    packaging().map_err(|e| Error::Zip(e.to_string()))
}

/// Escapes `text` for XML, dropping the control characters (form feeds and
/// the like, common in extracted PDF text) that XML 1.0 forbids: Word won't
/// open a document containing them.
fn xml_escape(text: &str) -> String {
    text.chars()
        .filter(|&c| c >= ' ' || c == '\t')
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A small multi-page PDF written by our own writer, so the tests need
    /// no fixtures on disk.
    fn sample_pdf(path: &Path, pages: usize) {
        let mut pager = Vec::new();
        for i in 0..pages {
            let mut jpeg = Vec::new();
            let img = image::RgbImage::from_pixel(20, 20, image::Rgb([i as u8 * 30 + 40, 60, 90]));
            image::DynamicImage::ImageRgb8(img)
                .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80))
                .unwrap();
            pager.push(crate::pdfwrite::Page { width: 20, height: 20, filter: crate::pdfwrite::Filter::Dct, data: jpeg });
        }
        crate::pdfwrite::write_pdf(&pager, path).unwrap();
    }

    #[test]
    fn merges_and_counts_pages() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.pdf");
        let b = dir.path().join("b.pdf");
        sample_pdf(&a, 2);
        sample_pdf(&b, 3);
        let done = merge(&[a.clone(), b.clone()], &a).unwrap();
        assert_eq!(page_count(&a).unwrap(), 2);
        assert_eq!(page_count(&b).unwrap(), 3);
        assert_eq!(page_count(&done.output).unwrap(), 5);
        assert!(matches!(merge(&[a], &b), Err(Error::NeedsMore(_))));
    }

    #[test]
    fn extracts_selected_pages() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("doc.pdf");
        sample_pdf(&input, 6);
        let done = split(&input, &Split::Pages(vec![2, 4])).unwrap();
        assert_eq!(page_count(&done.output).unwrap(), 2);
        assert_eq!(done.output, dir.path().join("doc (pages).pdf"));
        // Out-of-range pages are ignored, not fatal.
        assert!(matches!(split(&input, &Split::Pages(vec![99])), Err(Error::BadInput(_))));
    }

    #[test]
    fn splits_every_page() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("doc.pdf");
        sample_pdf(&input, 3);
        split(&input, &Split::All).unwrap();
        for n in 1..=3 {
            assert!(dir.path().join(format!("doc - page {n}.pdf")).exists(), "page {n}");
        }
    }

    #[test]
    fn writes_a_docx_from_text() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.docx");
        write_docx(&out, "Hello & world\nSecond\x0c line\x00").unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..2], b"PK", "it's a zip");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut doc = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut doc).unwrap();
        assert!(doc.contains("Hello &amp; world"));
        assert!(doc.contains("Second line</w:t>"), "control characters dropped");
    }

    #[test]
    fn merged_pages_keep_what_they_inherited() {
        use lopdf::dictionary;
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.pdf");
        sample_pdf(&a, 1);
        // A page whose MediaBox lives on its page tree, not on the page.
        let b = dir.path().join("b.pdf");
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let content = doc.add_object(lopdf::Stream::new(dictionary! {}, Vec::new()));
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => content });
        let media: Vec<Object> = vec![0.into(), 0.into(), 200.into(), 100.into()];
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1, "MediaBox" => media }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(&b).unwrap();

        let done = merge(&[a, b], &dir.path().join("m.pdf")).unwrap();
        let merged = open(&done.output).unwrap();
        let last = *merged.get_pages().values().last().unwrap();
        assert!(merged.get_dictionary(last).unwrap().has(b"MediaBox"));
    }
}

