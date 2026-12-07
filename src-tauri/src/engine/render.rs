//! Page rendering through PDFium.
use super::error::{Error, Result};
use super::output::{free_stem, numbered, write_atomic};
use super::source::Source;
use image::RgbaImage;
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub struct Renderer {
    pdfium: Pdfium,
}

#[derive(Debug, Serialize)]
pub struct PdfInfo {
    pub pages: Vec<PageInfo>,
    pub encrypted: bool,
}

/// Size in points as displayed, that is after `rotation` has been applied.
#[derive(Debug, Serialize, PartialEq)]
pub struct PageInfo {
    pub width: f32,
    pub height: f32,
    pub rotation: u16,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum PageFormat {
    Png,
    Jpeg,
}

/// Largest side we will render, so a bad request cannot ask for gigabytes of pixels.
const MAX_SIDE: f32 = 16384.0;

impl Renderer {
    /// Binds to the PDFium library inside `dir`.
    pub fn new(dir: &Path) -> Result<Self> {
        let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(dir))
            .map_err(|e| Error::Other(format!("Could not load PDFium from {}: {e}", dir.display())))?;
        Ok(Renderer { pdfium: Pdfium::new(bindings) })
    }

    // ponytail: reopens the file on every call; keep an LRU of open documents if
    // thumbnails feel slow on large files.
    fn load(&self, src: &Source) -> Result<PdfDocument<'_>> {
        // Tell "file is missing/unreadable" apart from "file is not a PDF".
        std::fs::File::open(&src.path)?;
        self.pdfium.load_pdf_from_file(&src.path, src.password.as_deref()).map_err(|e| match (e, &src.password) {
            (PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError), None) => {
                Error::NeedsPassword(src.path.clone())
            }
            (PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError), Some(_)) => {
                Error::WrongPassword(src.path.clone())
            }
            _ => Error::NotAPdf(src.path.clone()),
        })
    }

    pub fn info(&self, src: &Source) -> Result<PdfInfo> {
        let doc = self.load(src)?;
        let pages = doc
            .pages()
            .iter()
            .map(|page| PageInfo {
                width: page.width().value,
                height: page.height().value,
                rotation: match page.rotation() {
                    Ok(PdfPageRenderRotation::Degrees90) => 90,
                    Ok(PdfPageRenderRotation::Degrees180) => 180,
                    Ok(PdfPageRenderRotation::Degrees270) => 270,
                    _ => 0,
                },
            })
            .collect();
        // We got in with a password; it was needed if we cannot get in without one.
        let encrypted = src.password.is_some()
            && matches!(self.load(&Source { path: src.path.clone(), password: None }), Err(Error::NeedsPassword(_)));
        Ok(PdfInfo { pages, encrypted })
    }

    /// Renders one page `width_px` wide; height follows the page's shape.
    pub fn page_image(&self, src: &Source, page: u32, width_px: u32) -> Result<RgbaImage> {
        self.render(src, page, |width_pt| width_px as f32 / width_pt)
    }

    /// Renders one page at `dpi` (a point is 1/72 inch).
    pub fn page_at_dpi(&self, src: &Source, page: u32, dpi: u32) -> Result<RgbaImage> {
        self.render(src, page, |_| dpi as f32 / 72.0)
    }

    /// Saves pages as image files `out_dir/{stem}-{page}.{png|jpg}` (page numbers 1-based,
    /// zero-padded to the width of the page count). Empty `pages` means every page.
    /// If such files already exist, writes under `stem (2)`, ... instead. `dpi` must be
    /// 72, 150 or 300. Calls `progress(done, total)` after each page. Returns the paths.
    pub fn pages_to_images(
        &self,
        src: &Source,
        pages: &[u32],
        dpi: u32,
        format: PageFormat,
        out_dir: &Path,
        stem: &str,
        mut progress: impl FnMut(u32, u32),
    ) -> Result<Vec<PathBuf>> {
        if ![72, 150, 300].contains(&dpi) {
            return Err(Error::Other("Unsupported DPI".into()));
        }
        // Check every page number first so a bad one does not leave half the files behind.
        let count = self.info(src)?.pages.len();
        let pages: Vec<u32> = if pages.is_empty() { (0..count as u32).collect() } else { pages.to_vec() };
        if let Some(&page) = pages.iter().find(|&&p| p as usize >= count) {
            return Err(Error::NoSuchPage { path: src.path.clone(), page });
        }
        let ext = match format {
            PageFormat::Png => "png",
            PageFormat::Jpeg => "jpg",
        };
        let target = |stem: &str, page: u32| numbered(out_dir, stem, page as usize, count, ext);
        let stem = free_stem(stem, |s| pages.iter().any(|&p| target(s, p).exists()));

        let mut written = Vec::with_capacity(pages.len());
        for (done, &page) in pages.iter().enumerate() {
            let image = self.page_at_dpi(src, page, dpi)?;
            let out = target(&stem, page);
            write_atomic(&out, &[], |tmp| {
                let bytes = match format {
                    PageFormat::Jpeg => to_jpeg(image, 90)?,
                    PageFormat::Png => {
                        let mut bytes = std::io::Cursor::new(Vec::new());
                        image
                            .write_to(&mut bytes, image::ImageFormat::Png)
                            .map_err(|e| Error::Other(format!("Could not encode PNG: {e}")))?;
                        bytes.into_inner()
                    }
                };
                Ok(std::fs::write(tmp, bytes)?)
            })?;
            written.push(out);
            progress(done as u32 + 1, pages.len() as u32);
        }
        Ok(written)
    }

    /// Every character PDFium reads, page by page, with its box (left, top, right, bottom)
    /// as the reader sees the page: fractions of its width and height from the top-left.
    /// Characters with no box of their own, such as line ends, get an empty one.
    pub fn page_chars(&self, src: &Source) -> Result<Vec<Vec<(char, [f64; 4])>>> {
        let doc = self.load(src)?;
        let failed = |e: PdfiumError| Error::Other(format!("Could not read the text: {e}"));
        let mut pages = Vec::new();
        for page in doc.pages().iter() {
            // PDFium maps page points to pixels of a drawing, turning and cropping the
            // page as a viewer would. A drawing this large keeps the rounding negligible.
            let scale = 20000.0 / page.width().value.max(page.height().value).max(1.0);
            let (w, h) = ((page.width().value * scale).round(), (page.height().value * scale).round());
            let config = PdfRenderConfig::new().set_target_size(w as Pixels, h as Pixels);
            let text = page.text().map_err(failed)?;
            let mut chars = Vec::new();
            for c in text.chars().iter() {
                let Some(letter) = c.unicode_char() else { continue };
                let corners = c.loose_bounds().ok().and_then(|b| {
                    let a = page.points_to_pixels(b.left(), b.bottom(), &config).ok()?;
                    let z = page.points_to_pixels(b.right(), b.top(), &config).ok()?;
                    Some((a, z))
                });
                chars.push((letter, match corners {
                    Some(((x0, y0), (x1, y1))) => {
                        let (x0, x1, y0, y1) = (f64::from(x0), f64::from(x1), f64::from(y0), f64::from(y1));
                        let (w, h) = (f64::from(w), f64::from(h));
                        [x0.min(x1) / w, y0.min(y1) / h, x0.max(x1) / w, y0.max(y1) / h]
                    }
                    None => [0.0; 4],
                }));
            }
            pages.push(chars);
        }
        Ok(pages)
    }

    /// The text PDFium reads from one page.
    #[cfg(test)]
    pub fn page_text(&self, src: &Source, page: u32) -> String {
        let doc = self.load(src).unwrap();
        doc.pages().get(page as PdfPageIndex).unwrap().text().unwrap().all()
    }

    /// (left, bottom, right, top) in points of each run of text PDFium finds on a page.
    #[cfg(test)]
    pub fn text_boxes(&self, src: &Source, page: u32) -> Vec<(f32, f32, f32, f32)> {
        let doc = self.load(src).unwrap();
        let page = doc.pages().get(page as PdfPageIndex).unwrap();
        let text = page.text().unwrap();
        text.segments()
            .iter()
            .map(|s| s.bounds())
            .map(|b| (b.left().value, b.bottom().value, b.right().value, b.top().value))
            .collect()
    }

    fn render(&self, src: &Source, page: u32, scale_for_width: impl Fn(f32) -> f32) -> Result<RgbaImage> {
        let doc = self.load(src)?;
        let missing = || Error::NoSuchPage { path: src.path.clone(), page };
        let index = PdfPageIndex::try_from(page).map_err(|_| missing())?;
        if index >= doc.pages().len() {
            return Err(missing());
        }
        let page = doc.pages().get(index).map_err(|_| missing())?;
        let (w, h) = (page.width().value, page.height().value);
        let scale = scale_for_width(w);
        let px = |points: f32| (points * scale).round().clamp(1.0, MAX_SIDE) as Pixels;
        let config = PdfRenderConfig::new().set_target_size(px(w), px(h));
        let failed = |e: PdfiumError| Error::Other(format!("Could not render page {}: {e}", index + 1));
        Ok(page.render_with_config(&config).map_err(failed)?.as_image().map_err(failed)?.into_rgba8())
    }
}

/// JPEG bytes for a rendered page (pages are opaque, so dropping alpha loses nothing).
pub fn to_jpeg(img: RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let rgb = image::DynamicImage::ImageRgba8(img).into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(&rgb)
        .map_err(|e| Error::Other(format!("Could not encode JPEG: {e}")))?;
    Ok(bytes)
}

/// PDFium can only be bound once per process, so tests share one renderer
/// (the app does the same through Tauri state).
#[cfg(test)]
pub fn test_renderer() -> &'static Renderer {
    static SHARED: std::sync::OnceLock<Renderer> = std::sync::OnceLock::new();
    SHARED.get_or_init(|| {
        let dir = std::env::var_os("PDFIUM_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/pdfium"));
        Renderer::new(&dir).expect("PDFium library missing: run `pnpm pdfium`")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::*;

    #[test]
    fn info_reports_sizes_and_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let info = test_renderer().info(&Source::plain(fixture(dir.path(), "a.pdf", 3))).unwrap();
        assert_eq!(info.pages.len(), 3);
        assert_eq!(info.pages[1], PageInfo { width: 101.0, height: 200.0, rotation: 0 });
        assert!(!info.encrypted);
    }

    #[test]
    fn info_on_inherited_fixture_is_as_displayed() {
        let dir = tempfile::tempdir().unwrap();
        let info = test_renderer().info(&Source::plain(fixture_inherited(dir.path(), "a.pdf"))).unwrap();
        // MediaBox 300 x 400 turned a quarter: shown 400 wide.
        assert_eq!(info.pages[0], PageInfo { width: 400.0, height: 300.0, rotation: 90 });
    }

    #[test]
    fn thumb_has_requested_width_and_aspect() {
        let dir = tempfile::tempdir().unwrap();
        let img = test_renderer().page_image(&Source::plain(fixture(dir.path(), "a.pdf", 1)), 0, 50).unwrap();
        assert_eq!((img.width(), img.height()), (50, 100));
        // An empty page renders as opaque white, not transparent.
        assert_eq!(img.get_pixel(25, 50).0, [255, 255, 255, 255]);
    }

    #[test]
    fn dpi_scales_from_points() {
        let dir = tempfile::tempdir().unwrap();
        let img = test_renderer().page_at_dpi(&Source::plain(fixture(dir.path(), "a.pdf", 1)), 0, 144).unwrap();
        assert_eq!((img.width(), img.height()), (200, 400));
    }

    #[test]
    fn encrypted_needs_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture_encrypted(dir.path(), "a.pdf", 2, "s3cret");
        let r = test_renderer().info(&Source::plain(&path));
        assert!(matches!(r, Err(Error::NeedsPassword(_))), "{r:?}");
        let r = test_renderer().info(&Source { path, password: Some("nope".into()) });
        assert!(matches!(r, Err(Error::WrongPassword(_))), "{r:?}");
    }

    #[test]
    fn encrypted_with_password_renders() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source { path: fixture_encrypted(dir.path(), "a.pdf", 2, "s3cret"), password: Some("s3cret".into()) };
        let r = test_renderer();
        let info = r.info(&src).unwrap();
        assert!(info.encrypted);
        assert_eq!(info.pages.len(), 2);
        assert_eq!(r.page_image(&src, 1, 101).unwrap().width(), 101);
    }

    #[test]
    fn page_out_of_range() {
        let dir = tempfile::tempdir().unwrap();
        let r = test_renderer().page_image(&Source::plain(fixture(dir.path(), "a.pdf", 2)), 5, 50);
        assert!(matches!(r, Err(Error::NoSuchPage { page: 5, .. })), "{r:?}");
    }

    #[test]
    fn not_a_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pdf");
        std::fs::write(&path, "hello").unwrap();
        let r = test_renderer().info(&Source::plain(path));
        assert!(matches!(r, Err(Error::NotAPdf(_))), "{r:?}");
    }

    #[test]
    fn to_jpeg_round_trips_size() {
        let jpeg = to_jpeg(RgbaImage::from_pixel(30, 20, image::Rgba([255, 0, 0, 255])), 80).unwrap();
        let back = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (30, 20));
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn pages_to_images_names_files_and_scales_by_dpi() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 12));
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let mut seen = Vec::new();
        let written = test_renderer()
            .pages_to_images(&src, &[], 150, PageFormat::Png, &out, "doc", |done, total| seen.push((done, total)))
            .unwrap();
        assert_eq!(written.len(), 12);
        assert_eq!(names(&written)[0], "doc-01.png");
        assert_eq!(names(&written)[11], "doc-12.png");
        // 100 x 200 pt at 150 dpi.
        assert_eq!(image::image_dimensions(&written[0]).unwrap(), (208, 417));
        assert_eq!(image::ImageReader::open(&written[0]).unwrap().with_guessed_format().unwrap().format(), Some(image::ImageFormat::Png));
        assert_eq!(seen.first(), Some(&(1, 12)));
        assert_eq!(seen.last(), Some(&(12, 12)));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 12, "no temp files left");
    }

    #[test]
    fn pages_to_images_selected_pages_as_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 12));
        let written = test_renderer().pages_to_images(&src, &[0, 11], 72, PageFormat::Jpeg, dir.path(), "doc", |_, _| {}).unwrap();
        assert_eq!(names(&written), ["doc-01.jpg", "doc-12.jpg"]);
        assert_eq!(image::image_dimensions(&written[1]).unwrap(), (111, 200));
        assert_eq!(image::ImageReader::open(&written[1]).unwrap().with_guessed_format().unwrap().format(), Some(image::ImageFormat::Jpeg));
    }

    #[test]
    fn pages_to_images_does_not_overwrite_an_earlier_run() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let r = test_renderer();
        let first = r.pages_to_images(&src, &[1], 72, PageFormat::Png, dir.path(), "doc", |_, _| {}).unwrap();
        let second = r.pages_to_images(&src, &[], 72, PageFormat::Png, dir.path(), "doc", |_, _| {}).unwrap();
        assert_eq!(names(&first), ["doc-2.png"]);
        assert_eq!(names(&second), ["doc (2)-1.png", "doc (2)-2.png"]);
    }

    #[test]
    fn pages_to_images_rejects_odd_dpi_and_missing_pages_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        let r = test_renderer().pages_to_images(&src, &[], 144, PageFormat::Png, &out, "doc", |_, _| {});
        assert!(matches!(r, Err(Error::Other(m)) if m == "Unsupported DPI"));
        let r = test_renderer().pages_to_images(&src, &[0, 7], 72, PageFormat::Png, &out, "doc", |_, _| {});
        assert!(matches!(r, Err(Error::NoSuchPage { page: 7, .. })), "{r:?}");
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    }

    #[test]
    fn unicode_path() {
        let dir = tempfile::tempdir().unwrap();
        let info = test_renderer().info(&Source::plain(fixture(dir.path(), "Relevé été.pdf", 1))).unwrap();
        assert_eq!(info.pages.len(), 1);
    }
}
