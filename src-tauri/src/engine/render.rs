//! Page rendering through PDFium.
use super::error::{Error, Result};
use super::source::Source;
use image::RgbaImage;
use pdfium_render::prelude::*;
use serde::Serialize;
use std::path::Path;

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

    #[test]
    fn unicode_path() {
        let dir = tempfile::tempdir().unwrap();
        let info = test_renderer().info(&Source::plain(fixture(dir.path(), "Relevé été.pdf", 1))).unwrap();
        assert_eq!(info.pages.len(), 1);
    }
}
