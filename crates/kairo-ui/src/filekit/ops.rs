//! The operations File Kit offers: their identity, the files they accept and
//! how to run them through `kairo-filekit`. The UI in `workspace.rs` reads
//! this to build the right controls and the right primary action.

use std::path::PathBuf;

use kairo_filekit::{images, office, pdf, Done};

/// The three groups of the home screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Pdf,
    Images,
    Documents,
}

impl Category {
    pub const ALL: [Category; 3] = [Category::Pdf, Category::Images, Category::Documents];

    /// The tab label.
    pub fn label(self) -> &'static str {
        match self {
            Category::Pdf => "PDF",
            Category::Images => "Images",
            Category::Documents => "Docs",
        }
    }

    /// The tab and stack name.
    pub fn name(self) -> &'static str {
        match self {
            Category::Pdf => "pdf",
            Category::Images => "images",
            Category::Documents => "docs",
        }
    }

    /// The tab icon.
    pub fn icon(self) -> &'static str {
        match self {
            Category::Pdf => "kairo-fk-pdf",
            Category::Images => "kairo-fk-image",
            Category::Documents => "kairo-fk-docs",
        }
    }

    /// The heading, in the design's voice: "PDF Tools", "Images", "Docs".
    pub fn hero(self) -> &'static str {
        match self {
            Category::Pdf => "PDF Tools",
            Category::Images => "Images",
            Category::Documents => "Docs",
        }
    }

    /// The line under the heading.
    pub fn tagline(self) -> &'static str {
        match self {
            Category::Pdf => "Edit, convert, compress and organize PDFs",
            Category::Images => "Compress, resize and convert your pictures",
            Category::Documents => "Turn office files into clean PDFs",
        }
    }

    pub fn ops(self) -> &'static [&'static str] {
        match self {
            Category::Pdf => &["merge-pdf", "split-pdf", "compress-pdf", "pdf-to-word", "pdf-to-images", "jpg-to-pdf", "png-to-pdf"],
            Category::Images => &["compress-image", "resize-image", "convert-image", "enhance-image", "upscale-image", "remove-background"],
            Category::Documents => &["word-to-pdf", "excel-to-pdf", "ppt-to-pdf"],
        }
    }
}

/// Looks up an operation's spec by id.
pub fn get(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.id == id)
}

/// The `&'static str` id of an operation with this name, for the dev aid.
pub fn id_of(id: &str) -> &'static str {
    SPECS.iter().map(|s| s.id).find(|s| *s == id).unwrap_or("convert-image")
}

/// A control in the settings column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// A 10–100 quality slider.
    Quality,
    /// A lossy output format: JPG / PNG / WebP (index into `FORMATS`).
    Format,
    /// An output format that keeps transparency (index into `ALPHA_FORMATS`).
    AlphaFormat,
    /// Resize mode (index into `RESIZES`) plus the matching inputs.
    Resize,
    /// Enhancement strength 0–100.
    EnhanceStrength,
    /// Upscale factor (index into `SCALES`).
    Scale,
    /// Split mode (index into `SPLITS`) plus a page list.
    SplitMode,
    /// PDF→images output format (index into `IMAGE_OUTS`).
    ImageOut,
}

pub const FORMATS: [&str; 3] = ["JPG", "PNG", "WebP"];
pub const ALPHA_FORMATS: [&str; 2] = ["PNG", "WebP"];
pub const RESIZES: [&str; 3] = ["Custom size", "Percentage", "Longest side"];
pub const SCALES: [&str; 2] = ["2×", "4×"];
pub const SPLITS: [&str; 2] = ["Every page, own file", "Extract pages"];
pub const IMAGE_OUTS: [&str; 2] = ["JPG", "PNG"];

/// The values the user set in the settings column, gathered before running.
#[derive(Debug, Clone)]
pub struct Run {
    pub quality: u8,
    pub format: usize,
    pub resize: usize,
    pub width: u32,
    pub height: u32,
    pub percent: u32,
    /// Longest side in pixels, for "Longest side".
    pub side: u32,
    pub enhance_strength: u8,
    pub scale: usize,
    pub split_mode: usize,
    /// Pages typed or clicked, 1-based.
    pub pages: Vec<u32>,
    pub image_out: usize,
    pub dpi: u32,
}

impl Default for Run {
    fn default() -> Self {
        Self {
            quality: 80,
            format: 0,
            resize: 0,
            width: 1280,
            height: 720,
            percent: 100,
            side: 1280,
            enhance_strength: 55,
            scale: 0,
            split_mode: 0,
            pages: Vec::new(),
            image_out: 0,
            dpi: 150,
        }
    }
}

/// How an operation consumes its queue.
pub enum RunKind {
    /// One output per input; the UI shows a tick per file.
    Each(fn(&PathBuf, &Run) -> Result<Done, String>),
    /// One output for the whole queue (merge, images→PDF).
    Together(fn(&[PathBuf], &Run) -> Result<Done, String>),
}

/// One operation.
pub struct Spec {
    pub id: &'static str,
    pub label: &'static str,
    pub short: &'static str,
    pub icon: &'static str,
    /// The primary button's text; never a generic "Convert".
    pub cta: &'static str,
    /// The file kinds it takes, e.g. "PDF". Shown as a badge.
    pub accept: &'static str,
    /// What to call the files in the drop zone, e.g. "PDFs".
    pub drop_label: &'static str,
    /// What a join produces, for the "{n} files → one …" line.
    pub join_noun: &'static str,
    /// A `GtkFileFilter`-style list of glob patterns for the picker.
    pub patterns: &'static [&'static str],
    /// Minimum file count.
    pub min: usize,
    /// Extra instruction for multi-file operations.
    pub min_note: &'static str,
    pub fields: &'static [Field],
    pub run: RunKind,
}

impl Spec {
    /// Whether "before → after" is a saving worth showing: only for the
    /// compressors, since a split or a conversion isn't a smaller original.
    pub fn shows_saving(&self) -> bool {
        matches!(self.id, "compress-pdf" | "compress-image")
    }

    /// Whether `path`'s extension matches one of `patterns`, as the picker's
    /// filter would; drops go through this too.
    pub fn accepts(&self, path: &std::path::Path) -> bool {
        let Some(ext) = path.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
        self.patterns.iter().any(|p| p.strip_prefix("*.") == Some(ext.as_str()))
    }
}

/// Pages typed as "1-3, 5": 1-based, ranges inclusive, anything else ignored.
pub fn parse_pages(text: &str) -> Vec<u32> {
    // A cap on a range, so "1-999999999" can't allocate gigabytes.
    const MAX_PAGES: u32 = 10_000;
    let mut pages = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        let (from, to) = part.split_once('-').map_or((part, part), |(a, b)| (a.trim(), b.trim()));
        if let (Ok(from), Ok(to)) = (from.parse::<u32>(), to.parse::<u32>()) {
            pages.extend((from.max(1)..=to.min(MAX_PAGES)).filter(|p| !pages.contains(p)).collect::<Vec<_>>());
        }
    }
    pages
}

/// The output format from a `FORMATS` index.
fn image_kind(index: usize) -> images::Kind {
    match index {
        1 => images::Kind::Png,
        2 => images::Kind::Webp,
        _ => images::Kind::Jpeg,
    }
}

pub const SPECS: &[Spec] = &[
    Spec {
        id: "merge-pdf",
        label: "Merge PDF",
        short: "Combine PDFs",
        icon: "kairo-fk-merge",
        cta: "Merge PDFs",
        accept: "PDF",
        drop_label: "PDFs",
        join_noun: "PDF",
        patterns: &["*.pdf"],
        min: 2,
        min_note: "2 or more PDFs",
        fields: &[],
        run: RunKind::Together(|files, _| pdf::merge(files, &files[0]).map_err(|e| e.to_string())),
    },
    Spec {
        id: "split-pdf",
        label: "Split PDF",
        short: "All pages or ranges",
        icon: "kairo-fk-split",
        cta: "Split PDF",
        accept: "PDF",
        drop_label: "PDFs",
        join_noun: "PDF",
        patterns: &["*.pdf"],
        min: 1,
        min_note: "1 PDF",
        fields: &[Field::SplitMode],
        run: RunKind::Each(|file, run| {
            let how = if run.split_mode == 0 { pdf::Split::All } else { pdf::Split::Pages(run.pages.clone()) };
            pdf::split(file, &how).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "compress-pdf",
        label: "Compress PDF",
        short: "Smaller PDF",
        icon: "kairo-fk-compress-pdf",
        cta: "Compress PDFs",
        accept: "PDF",
        drop_label: "PDFs",
        join_noun: "PDF",
        patterns: &["*.pdf"],
        min: 1,
        min_note: "1 PDF",
        fields: &[Field::Quality],
        run: RunKind::Each(|file, run| {
            let level = match run.quality {
                0..=40 => pdf::Level::Smallest,
                41..=80 => pdf::Level::Balanced,
                _ => pdf::Level::High,
            };
            pdf::compress(file, level).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "pdf-to-word",
        label: "PDF to Word",
        short: "Editable .docx",
        icon: "kairo-fk-to-word",
        cta: "Convert to Word",
        accept: "PDF",
        drop_label: "PDFs",
        join_noun: "PDF",
        patterns: &["*.pdf"],
        min: 1,
        min_note: "1 PDF",
        fields: &[],
        run: RunKind::Each(|file, _| pdf::to_word(file).map_err(|e| e.to_string())),
    },
    Spec {
        id: "pdf-to-images",
        label: "PDF to Images",
        short: "JPG or PNG",
        icon: "kairo-fk-to-images",
        cta: "Create images",
        accept: "PDF",
        drop_label: "PDFs",
        join_noun: "PDF",
        patterns: &["*.pdf"],
        min: 1,
        min_note: "1 PDF",
        fields: &[Field::ImageOut],
        run: RunKind::Each(|file, run| {
            let kind = if run.image_out == 0 { images::Kind::Jpeg } else { images::Kind::Png };
            pdf::to_images(file, kind, None, run.dpi).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "jpg-to-pdf",
        label: "JPG to PDF",
        short: "Images to PDF",
        icon: "kairo-fk-jpg-pdf",
        cta: "Create PDF",
        accept: "JPG",
        drop_label: "JPGs",
        join_noun: "PDF",
        patterns: &["*.jpg", "*.jpeg"],
        min: 1,
        min_note: "1 or more JPGs",
        fields: &[Field::Quality],
        run: RunKind::Together(|files, run| kairo_filekit::images_to_pdf(files, &files[0], run.quality, None).map_err(|e| e.to_string())),
    },
    Spec {
        id: "png-to-pdf",
        label: "PNG to PDF",
        short: "Images to PDF",
        icon: "kairo-fk-png-pdf",
        cta: "Create PDF",
        accept: "PNG",
        drop_label: "PNGs",
        join_noun: "PDF",
        patterns: &["*.png"],
        min: 1,
        min_note: "1 or more PNGs",
        fields: &[],
        run: RunKind::Together(|files, run| kairo_filekit::images_to_pdf(files, &files[0], run.quality, None).map_err(|e| e.to_string())),
    },
    Spec {
        id: "compress-image",
        label: "Compress Image",
        short: "Smaller files",
        icon: "kairo-fk-compress-image",
        cta: "Compress images",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::Quality],
        run: RunKind::Each(|file, run| {
            images::process(file, &images::ImageJob { quality: run.quality, ..Default::default() }).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "resize-image",
        label: "Resize Image",
        short: "Exact dimensions",
        icon: "kairo-fk-resize",
        cta: "Resize images",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::Resize],
        run: RunKind::Each(|file, run| {
            let job = match run.resize {
                1 => images::ImageJob { scale: Some(run.percent as f32 / 100.0), ..Default::default() },
                2 => images::ImageJob { max_side: Some(run.side.max(1)), ..Default::default() },
                _ => images::ImageJob { size: Some((run.width.max(1), run.height.max(1))), ..Default::default() },
            };
            images::process(file, &job).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "convert-image",
        label: "Convert Format",
        short: "JPG · PNG · WebP",
        icon: "kairo-fk-convert-image",
        cta: "Convert images",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::Format, Field::Quality],
        run: RunKind::Each(|file, run| {
            let job = images::ImageJob { to: Some(image_kind(run.format)), quality: run.quality, ..Default::default() };
            images::process(file, &job).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "enhance-image",
        label: "Enhance Image",
        short: "Sharpen and denoise",
        icon: "kairo-fk-enhance",
        cta: "Enhance images",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::EnhanceStrength, Field::Quality],
        run: RunKind::Each(|file, run| {
            let job = images::ImageJob { enhance: true, enhance_strength: run.enhance_strength, quality: run.quality, ..Default::default() };
            images::process(file, &job).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "upscale-image",
        label: "Upscale Image",
        short: "2× or 4×",
        icon: "kairo-fk-upscale",
        cta: "Upscale images",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::Scale, Field::Quality],
        run: RunKind::Each(|file, run| {
            let factor = if run.scale == 1 { 4.0 } else { 2.0 };
            let job = images::ImageJob { scale: Some(factor), quality: run.quality, ..Default::default() };
            images::process(file, &job).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "remove-background",
        label: "Remove Background",
        short: "Transparent cut-out",
        icon: "kairo-fk-remove-bg",
        cta: "Remove background",
        accept: "JPG, PNG, WebP",
        drop_label: "images",
        join_noun: "file",
        patterns: &["*.png", "*.jpg", "*.jpeg", "*.webp"],
        min: 1,
        min_note: "1 or more images",
        fields: &[Field::AlphaFormat],
        run: RunKind::Each(|file, run| {
            let to = if run.format == 1 { images::Kind::Webp } else { images::Kind::Png };
            let job = images::ImageJob { to: Some(to), remove_background: true, ..Default::default() };
            images::process(file, &job).map_err(|e| e.to_string())
        }),
    },
    Spec {
        id: "word-to-pdf",
        label: "Word to PDF",
        short: ".docx to PDF",
        icon: "kairo-fk-word-pdf",
        cta: "Convert to PDF",
        accept: "DOC, DOCX",
        drop_label: "documents",
        join_noun: "file",
        patterns: &["*.doc", "*.docx", "*.odt", "*.rtf"],
        min: 1,
        min_note: "1 or more documents",
        fields: &[],
        run: RunKind::Each(|file, _| office::to_pdf(file).map_err(|e| e.to_string())),
    },
    Spec {
        id: "excel-to-pdf",
        label: "Excel to PDF",
        short: ".xlsx to PDF",
        icon: "kairo-fk-excel-pdf",
        cta: "Convert to PDF",
        accept: "XLS, XLSX, CSV",
        drop_label: "spreadsheets",
        join_noun: "file",
        patterns: &["*.xls", "*.xlsx", "*.ods", "*.csv"],
        min: 1,
        min_note: "1 or more spreadsheets",
        fields: &[],
        run: RunKind::Each(|file, _| office::to_pdf(file).map_err(|e| e.to_string())),
    },
    Spec {
        id: "ppt-to-pdf",
        label: "PowerPoint to PDF",
        short: ".pptx to PDF",
        icon: "kairo-fk-ppt-pdf",
        cta: "Convert to PDF",
        accept: "PPT, PPTX",
        drop_label: "presentations",
        join_noun: "file",
        patterns: &["*.ppt", "*.pptx", "*.odp"],
        min: 1,
        min_note: "1 or more presentations",
        fields: &[],
        run: RunKind::Each(|file, _| office::to_pdf(file).map_err(|e| e.to_string())),
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn png(dir: &std::path::Path, name: &str, w: u32, h: u32, rgb: [u8; 3]) -> PathBuf {
        let path = dir.join(name);
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], 255])).save(&path).unwrap();
        path
    }

    /// Every image operation the UI offers runs through to a real file, so
    /// the wiring between the workspace and `kairo-filekit` can't silently
    /// break.
    #[test]
    fn every_image_operation_produces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = png(dir.path(), "one.png", 240, 160, [200, 60, 60]);
        let b = png(dir.path(), "two.png", 160, 240, [60, 120, 220]);
        let run = Run::default();
        let cases: &[(&str, &[PathBuf])] = &[
            ("jpg-to-pdf", &[a.clone(), b.clone()]),
            ("png-to-pdf", std::slice::from_ref(&a)),
            ("compress-image", std::slice::from_ref(&a)),
            ("resize-image", std::slice::from_ref(&a)),
            ("convert-image", std::slice::from_ref(&a)),
            ("enhance-image", std::slice::from_ref(&a)),
            ("upscale-image", std::slice::from_ref(&a)),
            ("remove-background", std::slice::from_ref(&a)),
        ];
        for (id, files) in cases {
            let spec = get(id).unwrap();
            let result = match &spec.run {
                RunKind::Each(one) => one(&files[0], &run),
                RunKind::Together(together) => together(files, &run),
            };
            let done = result.unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(done.output.exists(), "{id} produced {}", done.output.display());
        }
    }

    /// Merge, split and PDF→images round-trip a PDF built from images.
    #[test]
    fn pdf_operations_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let a = png(dir.path(), "a.png", 120, 80, [10, 20, 30]);
        let b = png(dir.path(), "b.png", 80, 120, [30, 20, 10]);
        let made = kairo_filekit::images_to_pdf(&[a.clone(), b.clone()], &a, 80, None).unwrap();
        assert_eq!(kairo_filekit::pdf::page_count(&made.output).unwrap(), 2);

        // Split into one file per page.
        let split = get("split-pdf").unwrap();
        let mut run = Run { split_mode: 0, ..Default::default() };
        if let RunKind::Each(one) = &split.run {
            assert!(one(&made.output, &run).unwrap().output.exists());
        }

        // Extract page 2 into a new single-page PDF.
        run.split_mode = 1;
        run.pages = vec![2];
        if let RunKind::Each(one) = &split.run {
            let done = one(&made.output, &run).unwrap();
            assert_eq!(kairo_filekit::pdf::page_count(&done.output).unwrap(), 1);
        }

        // PDF to images.
        if let RunKind::Each(one) = &get("pdf-to-images").unwrap().run {
            assert!(one(&made.output, &run).unwrap().output.exists());
        }

        // Couldn't read a PDF's text from an image-only one; that's expected.
        if let RunKind::Each(one) = &get("pdf-to-word").unwrap().run {
            assert!(one(&made.output, &run).is_err());
        }
    }

    #[test]
    fn typed_pages_parse_leniently() {
        assert_eq!(parse_pages("1-3, 5"), vec![1, 2, 3, 5]);
        assert_eq!(parse_pages(" 4 ,2-2, 3-1, x, 0, 2"), vec![4, 2]);
        assert_eq!(parse_pages(""), Vec::<u32>::new());
    }

    #[test]
    fn drops_are_filtered_like_the_picker() {
        let image = get("compress-image").unwrap();
        assert!(image.accepts(std::path::Path::new("/a/Photo.JPG")));
        assert!(!image.accepts(std::path::Path::new("/a/report.docx")));
        assert!(!image.accepts(std::path::Path::new("/a/noext")));
    }

    #[test]
    fn categories_cover_every_operation() {
        let listed: usize = Category::ALL.iter().map(|c| c.ops().len()).sum();
        assert_eq!(listed, SPECS.len(), "every spec is reachable from home");
        for spec in SPECS {
            assert!(Category::ALL.iter().any(|c| c.ops().contains(&spec.id)), "{} missing from home", spec.id);
            assert!(spec.min >= 1);
            assert!(!spec.patterns.is_empty(), "{} has no file filter", spec.id);
        }
    }
}
