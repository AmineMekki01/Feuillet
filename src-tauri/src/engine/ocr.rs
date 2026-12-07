//! Reading the text in scanned pages, and writing it back as an invisible, searchable layer.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{open, Source};
use super::stamp::{draw_over, helvetica, hex, text_width, view, win_ansi_char, FONT};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Pages are drawn at this resolution before being read.
pub const DPI: u32 = 200;

/// One line of recognised text and where it sits on the page as displayed:
/// fractions of the page's width and height, measured from the top-left corner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Where each word of `text` is (left, top, right, bottom, same measure), from the
    /// engines that say so. Empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<[f64; 4]>,
}

/// PaddleOCR (PP-OCRv5 models run by ONNX Runtime). Works on every system.
pub struct Paddle {
    engine: oar_ocr::oarocr::OAROCR,
}

impl Paddle {
    /// Loads the models from `dir` (see scripts/fetch-ocr.mjs).
    pub fn new(dir: &Path) -> Result<Self> {
        start_runtime(dir)?;
        let engine = oar_ocr::oarocr::OAROCRBuilder::new(
            dir.join("pp-ocrv5_mobile_det.onnx"),
            dir.join("latin_pp-ocrv5_mobile_rec.onnx"),
            dir.join("ppocrv5_latin_dict.txt"),
        )
        .build()
        .map_err(|e| Error::Other(format!("Could not load the text recognition models from {}: {e}", dir.display())))?;
        Ok(Paddle { engine })
    }

    pub fn read(&self, image: RgbImage) -> Result<Vec<Line>> {
        let (width, height) = (f64::from(image.width()), f64::from(image.height()));
        let pages = self
            .engine
            .predict(vec![image])
            .map_err(|e| Error::Other(format!("Text recognition failed: {e}")))?;
        let lines = pages
            .into_iter()
            .flat_map(|page| page.text_regions)
            .filter_map(|region| {
                let text = region.text.as_deref()?.trim().to_string();
                let xs = || region.bounding_box.points.iter().map(|p| f64::from(p.x));
                let ys = || region.bounding_box.points.iter().map(|p| f64::from(p.y));
                let (left, right) = (xs().fold(f64::MAX, f64::min), xs().fold(f64::MIN, f64::max));
                let (top, bottom) = (ys().fold(f64::MAX, f64::min), ys().fold(f64::MIN, f64::max));
                (!text.is_empty() && right > left && bottom > top).then(|| Line {
                    text,
                    x: left / width,
                    y: top / height,
                    w: (right - left) / width,
                    h: (bottom - top) / height,
                    words: Vec::new(),
                })
            })
            .collect();
        Ok(in_reading_order(lines))
    }
}

/// Makes ONNX Runtime available. On macOS and Windows it is part of the app already.
/// On Linux it is a library shipped in `dir`, loaded here the first time it is needed.
fn start_runtime(dir: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        static LOADED: std::sync::OnceLock<std::result::Result<(), String>> = std::sync::OnceLock::new();
        LOADED
            .get_or_init(|| {
                // Loading is all we need; the recognition library sets the runtime up itself.
                ort::init_from(dir.join("libonnxruntime.so")).map(drop).map_err(|e| {
                    format!("Could not load the text recognition runtime from {}: {e}", dir.display())
                })
            })
            .clone()
            .map_err(Error::Other)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Whether this system has text recognition of its own that we can use.
pub fn system_available() -> bool {
    #[cfg(target_os = "macos")]
    return true;
    // Windows only has it if a recognition language is installed for this user.
    #[cfg(windows)]
    return windows::Media::Ocr::OcrEngine::TryCreateFromUserProfileLanguages().is_ok();
    #[cfg(not(any(target_os = "macos", windows)))]
    return false;
}

/// The text recognition built into Windows.
#[cfg(windows)]
pub fn read_with_system(image: &RgbImage) -> Result<Vec<Line>> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let failed = |e: windows::core::Error| Error::Other(format!("Text recognition failed: {}", e.message()));
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| Error::Other("Windows has no text recognition language installed".into()))?;

    // Windows refuses images above a certain size; shrink the page to fit if needed.
    let limit = OcrEngine::MaxImageDimension().map_err(failed)?;
    let longest = image.width().max(image.height());
    let image = if longest > limit {
        let scaled = |side: u32| (u64::from(side) * u64::from(limit) / u64::from(longest)).max(1) as u32;
        image::imageops::resize(image, scaled(image.width()), scaled(image.height()), image::imageops::FilterType::Triangle)
    } else {
        image.clone()
    };
    let (width, height) = (image.width(), image.height());

    // The engine wants BGRA pixels in a system buffer.
    let bgra: Vec<u8> = image.pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0], 255]).collect();
    let writer = DataWriter::new().map_err(failed)?;
    writer.WriteBytes(&bgra).map_err(failed)?;
    let buffer = writer.DetachBuffer().map_err(failed)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width as i32, height as i32)
        .map_err(failed)?;

    let found = engine.RecognizeAsync(&bitmap).map_err(failed)?.join().map_err(failed)?;
    let mut lines = Vec::new();
    for line in found.Lines().map_err(failed)? {
        let text = line.Text().map_err(failed)?.to_string();
        // A line has no box of its own: take the area covered by its words.
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut words = Vec::new();
        for word in line.Words().map_err(failed)? {
            let b = word.BoundingRect().map_err(failed)?;
            let (across, down) = (|v: f32| f64::from(v) / f64::from(width), |v: f32| f64::from(v) / f64::from(height));
            words.push([across(b.X), down(b.Y), across(b.X + b.Width), down(b.Y + b.Height)]);
            left = left.min(b.X);
            top = top.min(b.Y);
            right = right.max(b.X + b.Width);
            bottom = bottom.max(b.Y + b.Height);
        }
        if !text.trim().is_empty() && right > left && bottom > top {
            lines.push(Line {
                text: text.trim().to_string(),
                x: f64::from(left) / f64::from(width),
                y: f64::from(top) / f64::from(height),
                w: f64::from(right - left) / f64::from(width),
                h: f64::from(bottom - top) / f64::from(height),
                words,
            });
        }
    }
    Ok(in_reading_order(lines))
}

/// The text recognition built into macOS (Apple Vision).
#[cfg(target_os = "macos")]
pub fn read_with_system(image: &RgbImage) -> Result<Vec<Line>> {
    use objc2::rc::Retained;
    use objc2::AnyThread;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSRange, NSString};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    // Vision takes an encoded image; PNG keeps the page exactly as rendered.
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| Error::Other(format!("Could not prepare the page for reading: {e}")))?;
    let data = NSData::with_bytes(png.get_ref());
    let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &NSDictionary::new());

    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&[
        NSString::from_str("en-US"),
        NSString::from_str("fr-FR"),
    ]));
    let as_request: Retained<VNRequest> = Retained::into_super(Retained::into_super(request.clone()));
    handler
        .performRequests_error(&NSArray::from_retained_slice(&[as_request]))
        .map_err(|e| Error::Other(format!("Text recognition failed: {}", e.localizedDescription())))?;

    let lines = request
        .results()
        .map(|found| found.to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|seen| {
            let best = seen.topCandidates(1).firstObject()?;
            let text = best.string().to_string();
            // Vision can say where any part of the line is; ask for each word. It counts
            // positions in UTF-16 units.
            let mut words = Vec::new();
            let mut from = 0;
            for word in text.split_whitespace() {
                let start = from + text[from..].find(word)?;
                from = start + word.len();
                let range = NSRange::new(text[..start].encode_utf16().count(), word.encode_utf16().count());
                let Ok(found) = (unsafe { best.boundingBoxForRange_error(range) }) else {
                    words.clear();
                    break;
                };
                let w = unsafe { found.boundingBox() };
                words.push([w.origin.x, 1.0 - (w.origin.y + w.size.height), w.origin.x + w.size.width, 1.0 - w.origin.y]);
            }
            // Vision measures from the bottom-left corner, in fractions of the image;
            // we measure from the top-left.
            let b = unsafe { seen.boundingBox() };
            (!text.trim().is_empty()).then(|| Line {
                text: text.trim().to_string(),
                x: b.origin.x,
                y: 1.0 - (b.origin.y + b.size.height),
                w: b.size.width,
                h: b.size.height,
                words,
            })
        })
        .collect();
    Ok(in_reading_order(lines))
}

/// The engines that run inside the Rust side of the app. (Tesseract runs in the window.)
#[derive(Clone, Copy, Debug, Deserialize)]
pub enum NativeEngine {
    Paddle,
    System,
}

/// Holds the engines for the life of the app. PaddleOCR's models are loaded on first use.
pub struct Engines {
    models: std::path::PathBuf,
    paddle: std::sync::OnceLock<std::result::Result<Paddle, String>>,
}

impl Engines {
    pub fn new(models: std::path::PathBuf) -> Self {
        Engines { models, paddle: std::sync::OnceLock::new() }
    }

    pub fn read(&self, engine: NativeEngine, image: RgbImage) -> Result<Vec<Line>> {
        match engine {
            NativeEngine::Paddle => self
                .paddle
                .get_or_init(|| Paddle::new(&self.models).map_err(|e| e.to_string()))
                .as_ref()
                .map_err(|e| Error::Other(e.clone()))?
                .read(image),
            #[cfg(any(target_os = "macos", windows))]
            NativeEngine::System => read_with_system(&image),
            #[cfg(not(any(target_os = "macos", windows)))]
            NativeEngine::System => Err(Error::Other("This system has no built-in text recognition".into())),
        }
    }
}

/// Top to bottom, then left to right.
fn in_reading_order(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by(|a, b| (a.y + a.h / 2.0, a.x).partial_cmp(&(b.y + b.h / 2.0, b.x)).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

/// Writes a copy of `src` where `pages[i]` is laid over page i as invisible text, so
/// the scan can be searched, selected and copied. Pages beyond `pages` are left as is.
pub fn write_text_layer(src: &Source, pages: &[Vec<Line>], out: &Path) -> Result<()> {
    let pdf = open(src)?;
    let targets = pdf.get_pages()?;
    if pages.len() > targets.len() {
        return Err(Error::NoSuchPage { path: src.path.clone(), page: targets.len() as u32 });
    }
    let font = helvetica(&pdf)?;
    for (page, lines) in targets.iter().zip(pages) {
        let (matrix, vw, vh) = view(page)?;
        let mut ops = String::new();
        for line in lines {
            // ponytail: the built-in font covers Latin scripts only, so other characters
            // are left out of the layer. Embed a Unicode font to keep them.
            let text: Vec<u8> = line.text.chars().filter_map(win_ansi_char).collect();
            let (box_w, box_h) = (line.w * vw, line.h * vh);
            if text.iter().all(|&b| b == b' ') || box_w <= 0.0 || box_h <= 0.0 {
                continue;
            }
            // Letters about 80% of the box height, sitting a fifth of the way up it, then
            // squeezed or stretched sideways so the text spans the box exactly: selecting
            // text in a reader then highlights the right part of the scan.
            let size = (box_h * 0.8).max(1.0);
            let stretch = 100.0 * box_w / text_width(&text, size).max(0.001);
            let x = line.x * vw;
            let baseline = vh - (line.y + line.h) * vh + box_h * 0.2;
            // "3 Tr" is invisible text: there for search and copy, never drawn.
            ops.push_str(&format!(
                "BT 3 Tr /{FONT} {size:.2} Tf {stretch:.2} Tz {x:.2} {baseline:.2} Td <{}> Tj ET\n",
                hex(&text)
            ));
        }
        if !ops.is_empty() {
            draw_over(&pdf, page, matrix, &ops, &[("/Font", FONT, &font)]);
        }
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::testutil::*;

    fn line(text: &str, x: f64, y: f64, w: f64, h: f64) -> Line {
        Line { text: text.into(), x, y, w, h, words: Vec::new() }
    }

    /// The fixture page drawn the way the app draws pages before reading them.
    fn scan(dir: &Path) -> RgbImage {
        let path = fixture_text(dir, "scan.pdf", &[("Invoice number 2026", 28.0, 40.0, 300.0), ("Total due 1450 euros", 20.0, 40.0, 120.0)]);
        image::DynamicImage::ImageRgba8(test_renderer().page_at_dpi(&Source::plain(path), 0, DPI).unwrap()).into_rgb8()
    }

    /// Both lines found, in order, each roughly where it was drawn.
    fn assert_reads_the_scan(lines: &[Line]) {
        let all = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        assert_eq!(lines.len(), 2, "{all}");
        assert_eq!(lines[0].text, "Invoice number 2026", "{all}");
        assert_eq!(lines[1].text, "Total due 1450 euros", "{all}");
        // First line: 28 pt text with its baseline 300 pt up a 400 pt page, starting 40 pt in.
        let first = &lines[0];
        assert!((first.x - 0.10).abs() < 0.03, "{first:?}");
        assert!(first.y > 0.15 && first.y < 0.24 && first.y + first.h > 0.24 && first.y + first.h < 0.30, "{first:?}");
        assert!(first.w > 0.5 && first.w < 0.75, "{first:?}");
        assert!(lines[1].y > 0.6, "{:?}", lines[1]);
    }

    fn paddle() -> &'static Paddle {
        static SHARED: std::sync::OnceLock<Paddle> = std::sync::OnceLock::new();
        SHARED.get_or_init(|| {
            Paddle::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/ocr")).expect("OCR models missing: run `pnpm ocr`")
        })
    }

    #[test]
    fn paddle_reads_printed_text_and_places_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_reads_the_scan(&paddle().read(scan(dir.path())).unwrap());
    }

    #[test]
    fn paddle_finds_nothing_on_a_blank_page() {
        let blank = RgbImage::from_pixel(600, 800, image::Rgb([255, 255, 255]));
        assert_eq!(paddle().read(blank).unwrap(), []);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_engine_reads_printed_text_and_places_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_reads_the_scan(&read_with_system(&scan(dir.path())).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn windows_engine_reads_printed_text_when_a_language_is_installed() {
        if !system_available() {
            eprintln!("skipped: this Windows has no recognition language installed");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let lines = read_with_system(&scan(dir.path())).unwrap();
        let all = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" / ");
        assert!(all.contains("Invoice") && all.contains("2026") && all.contains("1450"), "{all}");
        // The first line was drawn about a fifth of the way down the page.
        assert!(lines[0].y > 0.12 && lines[0].y < 0.30 && lines[0].w > 0.4, "{:?}", lines[0]);
    }

    #[test]
    fn system_engine_is_reported_where_it_exists() {
        if cfg!(target_os = "macos") {
            assert!(system_available());
        }
        if cfg!(target_os = "linux") {
            assert!(!system_available());
        }
    }

    #[test]
    fn reading_order_is_top_to_bottom_then_left_to_right() {
        let lines = in_reading_order(vec![line("c", 0.1, 0.5, 0.1, 0.02), line("b", 0.6, 0.1, 0.1, 0.02), line("a", 0.1, 0.1, 0.1, 0.02)]);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<String>(), "abc");
    }

    #[test]
    fn text_layer_is_readable_invisible_and_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out.pdf");
        // Page 1 is 101 x 200 pt. A line 60% wide, 5% tall, 10% from the left, 20% down.
        write_text_layer(&src, &[vec![], vec![line("Hello world", 0.1, 0.2, 0.6, 0.05)]], &out).unwrap();
        let read = Source::plain(&out);
        assert_eq!(test_renderer().page_text(&read, 0).trim(), "");
        assert_eq!(test_renderer().page_text(&read, 1).trim(), "Hello world");
        let img = test_renderer().page_at_dpi(&read, 1, 72).unwrap();
        assert!(img.pixels().all(|p| p.0 == [255, 255, 255, 255]), "the text layer must not show");
        let boxes = test_renderer().text_boxes(&read, 1);
        let (left, bottom, right, top) = boxes[0];
        assert!((left - 10.1).abs() < 1.5 && (right - 70.7).abs() < 1.5, "{boxes:?}");
        // The line's box runs from 150 to 160 pt up the page.
        assert!(bottom > 148.0 && top < 162.0, "{boxes:?}");
        assert_eq!(describe(&out, None), describe(&src.path, None));
    }

    #[test]
    fn text_layer_follows_a_rotated_page() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_inherited(dir.path(), "a.pdf"));
        let out = dir.path().join("out.pdf");
        write_text_layer(&src, &[vec![line("Sideways scan", 0.1, 0.1, 0.5, 0.06)]], &out).unwrap();
        assert_eq!(test_renderer().page_text(&Source::plain(&out), 0).trim(), "Sideways scan");
    }

    #[test]
    fn several_lines_keep_their_order_and_unsupported_characters_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        let lines = vec![
            line("Première ligne – été", 0.1, 0.1, 0.8, 0.05),
            line("你好", 0.1, 0.3, 0.3, 0.05),
            line("Second 你好 line", 0.1, 0.5, 0.8, 0.05),
        ];
        write_text_layer(&src, &[lines], &out).unwrap();
        let text = test_renderer().page_text(&Source::plain(&out), 0);
        let found: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // (The reader collapses the double space left where the dropped characters were.)
        assert_eq!(found, ["Première ligne – été", "Second line"]);
    }

    #[test]
    fn more_pages_of_text_than_the_file_has_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        let r = write_text_layer(&src, &[vec![], vec![line("x", 0.1, 0.1, 0.1, 0.1)]], &out);
        assert!(matches!(r, Err(Error::NoSuchPage { page: 1, .. })), "{r:?}");
        assert!(!out.exists());
    }

    #[test]
    fn text_layer_needs_the_password_and_never_overwrites_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let locked = Source::plain(fixture_encrypted(dir.path(), "l.pdf", 1, "s3cret"));
        assert!(matches!(write_text_layer(&locked, &[], &dir.path().join("o.pdf")), Err(Error::NeedsPassword(_))));
        let plain = Source::plain(fixture(dir.path(), "a.pdf", 1));
        assert!(matches!(write_text_layer(&plain, &[], &plain.path), Err(Error::OutputIsInput(_))));
    }
}
