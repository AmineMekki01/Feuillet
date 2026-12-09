//! Tauri commands: thin wrappers that run engine functions off the main thread.
use crate::engine::assemble::PageRef;
use crate::engine::batch::{run_batch, Done, JobEvent};
use crate::engine::clean::{clean, What};
use crate::engine::compress::{compress, compress_under, Level};
use crate::engine::crop::{reshape, Reshape};
use crate::engine::error::{Error, Result};
use crate::engine::images::{
    convert_image, flatten_white, images_to_pdf as write_images_pdf, load_upright, ConvertOptions, OutFormat, PageSize,
};
use crate::engine::ocr::{self, Engines, Line, NativeEngine};
use crate::engine::output::{free_stem, numbered, unique_path};
use crate::engine::protect::{protect, unlock};
use crate::engine::redact::{chars_of_lines, find, redact, Kind};
use crate::engine::render::{to_jpeg, PageFormat, PdfInfo, Renderer};
use crate::engine::sign::{fill, ink_from_photo, signature_spots, Mark, Placement};
use crate::engine::source::Source;
use crate::engine::stamp::{stamp, Stamp};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::{Channel, Response};
use tauri::State;

pub type SharedRenderer = Arc<Renderer>;

/// Every command does its work here: a plain (non-async) command would run on the
/// main thread and freeze the window.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| Error::Other(format!("Background task failed: {e}")))?
}

#[tauri::command]
pub async fn pdf_info(renderer: State<'_, SharedRenderer>, source: Source) -> Result<PdfInfo> {
    let renderer = renderer.inner().clone();
    blocking(move || renderer.info(&source)).await
}

/// JPEG bytes, sent raw rather than as JSON.
#[tauri::command]
pub async fn render_thumb(renderer: State<'_, SharedRenderer>, source: Source, page: u32, width: u32) -> Result<Response> {
    let renderer = renderer.inner().clone();
    blocking(move || Ok(Response::new(to_jpeg(renderer.page_image(&source, page, width)?, 80)?))).await
}

#[tauri::command]
pub async fn assemble(sources: Vec<Source>, pages: Vec<PageRef>, out: PathBuf) -> Result<()> {
    blocking(move || crate::engine::assemble::assemble(&sources, &pages, &out)).await
}

/// Splits into `parts` (lists of 0-based pages). If files from an earlier split with the
/// same names exist, writes under `stem (2)`, `stem (3)`, ... instead of overwriting.
#[tauri::command]
pub async fn split(source: Source, parts: Vec<Vec<u32>>, out_dir: PathBuf, stem: String) -> Result<Vec<PathBuf>> {
    blocking(move || {
        let count = parts.len();
        let stem = free_stem(&stem, |s| (0..count).any(|i| numbered(&out_dir, s, i, count, "pdf").exists()));
        crate::engine::assemble::split(&source, &parts, &out_dir, &stem)
    })
    .await
}

#[tauri::command]
pub async fn images_to_pdf(images: Vec<PathBuf>, size: PageSize, out: PathBuf) -> Result<()> {
    blocking(move || write_images_pdf(&images, size, &out)).await
}

/// JPEG preview of an image file, upright, fitting a `width` x `width` square.
#[tauri::command]
pub async fn image_thumb(path: PathBuf, width: u32) -> Result<Response> {
    blocking(move || {
        let side = width.clamp(1, 2048);
        let small = flatten_white(&load_upright(&path)?.thumbnail(side, side));
        Ok(Response::new(to_jpeg(image::DynamicImage::ImageRgb8(small).into_rgba8(), 80)?))
    })
    .await
}

/// Width and height of a picture in pixels, as it is shown upright.
#[tauri::command]
pub async fn image_size(path: PathBuf) -> Result<(u32, u32)> {
    blocking(move || {
        let image = load_upright(&path)?;
        Ok((image.width(), image.height()))
    })
    .await
}

/// One picture written to a chosen place: cropped, resized or converted.
#[tauri::command]
pub async fn convert_image_to(path: PathBuf, opts: ConvertOptions, out: PathBuf) -> Result<()> {
    blocking(move || convert_image(&path, opts, &out)).await
}

/// Crops the pages of a PDF, brings them to a paper size, or both.
#[tauri::command]
pub async fn reshape_pdf(source: Source, how: Reshape, out: PathBuf) -> Result<()> {
    blocking(move || reshape(&source, how, &out)).await
}

#[derive(Clone, serde::Serialize)]
pub struct PageProgress {
    done: u32,
    total: u32,
}

/// Saves pages (0-based; empty means all) as PNG or JPEG files. Resolves to the paths.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pdf_to_images(
    renderer: State<'_, SharedRenderer>,
    source: Source,
    pages: Vec<u32>,
    dpi: u32,
    format: PageFormat,
    out_dir: PathBuf,
    stem: String,
    on_progress: Channel<PageProgress>,
) -> Result<Vec<PathBuf>> {
    let renderer = renderer.inner().clone();
    blocking(move || {
        check_folder(&out_dir)?;
        renderer.pages_to_images(&source, &pages, dpi, format, &out_dir, &stem, |done, total| {
            drop(on_progress.send(PageProgress { done, total }))
        })
    })
    .await
}

// ---- Signing ------------------------------------------------------------------------

/// Largest signature picture we accept, per side, in pixels.
const MAX_SIGNATURE_SIDE: u32 = 4000;

/// Saves a copy of the PDF with the marks written on it and, if there is one, the
/// signature picture (PNG bytes) drawn at each placement.
#[tauri::command]
pub async fn sign_pdf(source: Source, image: Option<Vec<u8>>, placements: Vec<Placement>, marks: Vec<Mark>, out: PathBuf) -> Result<()> {
    blocking(move || {
        let picture = match image {
            Some(png) if !placements.is_empty() => {
                let picture = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                    .map_err(|_| Error::Other("The signature could not be read".into()))?
                    .into_rgba8();
                if picture.width() > MAX_SIGNATURE_SIDE || picture.height() > MAX_SIGNATURE_SIDE {
                    return Err(Error::Other("The signature picture is too large".into()));
                }
                Some(picture)
            }
            _ => None,
        };
        fill(&source, picture.as_ref().map(|p| (p, placements.as_slice())), &marks, &out)
    })
    .await
}

/// A photo or scan of a signature, with the paper removed, as PNG bytes.
#[tauri::command]
pub async fn signature_from_image(path: PathBuf) -> Result<Response> {
    blocking(move || {
        // Phone photos are far larger than a signature needs to be.
        let photo = load_upright(&path)?.thumbnail(1600, 1600);
        let mut png = std::io::Cursor::new(Vec::new());
        ink_from_photo(&photo)?
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| Error::Other(format!("Could not prepare the signature: {e}")))?;
        Ok(Response::new(png.into_inner()))
    })
    .await
}

// ---- Redaction ----------------------------------------------------------------------

/// The engine used to read scans and photos here: the system's own where there is one.
fn reader() -> NativeEngine {
    if ocr::system_available() { NativeEngine::System } else { NativeEngine::Paddle }
}

type PageText = Vec<Vec<(char, [f64; 4])>>;
/// Which file a text was read from: path, password, and its date and size so an edited
/// file is read again.
type ReadFrom = (PathBuf, Option<String>, Option<std::time::SystemTime>, u64);

/// The text of the file last searched, so that searching it again with other choices,
/// or after it was read ahead when opened, does not read it a second time.
#[derive(Default)]
pub struct RedactText(std::sync::Mutex<Option<(ReadFrom, Arc<PageText>)>>);
pub type SharedRedactText = Arc<RedactText>;

impl RedactText {
    /// The text of `path`, from memory or through `read`. A second caller waits for the
    /// first one's reading instead of starting its own.
    fn of(&self, path: &Path, password: Option<&str>, read: impl FnOnce() -> Result<PageText>) -> Result<Arc<PageText>> {
        let about = std::fs::metadata(path)?;
        let from: ReadFrom = (path.into(), password.map(Into::into), about.modified().ok(), about.len());
        let mut kept = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, text)) = kept.as_ref().filter(|(known, _)| *known == from) {
            return Ok(text.clone());
        }
        let text = Arc::new(read()?);
        *kept = Some((from, text.clone()));
        Ok(text)
    }
}

/// Areas over everything of the given kinds, and over the given words, in the whole PDF.
/// Pages with no text, such as scans, are read first.
// ponytail: scanned pages are read one after the other with no progress shown, about a
// second each. Report progress over a channel if long scans make the wait a problem.
#[tauri::command]
pub async fn redact_find(
    renderer: State<'_, SharedRenderer>,
    engines: State<'_, SharedEngines>,
    text: State<'_, SharedRedactText>,
    source: Source,
    kinds: Vec<Kind>,
    words: Vec<String>,
) -> Result<Vec<Placement>> {
    let (renderer, engines, text) = (renderer.inner().clone(), engines.inner().clone(), text.inner().clone());
    blocking(move || Ok(find(&pdf_text(&renderer, &engines, &text, &source)?, &kinds, &words))).await
}

/// The text of a PDF with where each letter is. Pages with no text, such as scans, are read.
fn pdf_text(renderer: &Renderer, engines: &Engines, text: &RedactText, source: &Source) -> Result<Arc<PageText>> {
    text.of(&source.path, source.password.as_deref(), || {
        let mut pages = renderer.page_chars(source)?;
        for (index, page) in pages.iter_mut().enumerate() {
            if page.iter().all(|(c, _)| c.is_whitespace()) {
                *page = chars_of_lines(&engines.read(reader(), page_for_reading(renderer, source, index as u32)?)?);
            }
        }
        Ok(pages)
    })
}

/// Where the PDF asks for a signature: a box for a picture `ratio` times as wide as tall
/// next to each such label.
#[tauri::command]
pub async fn find_signature_spots(
    renderer: State<'_, SharedRenderer>,
    engines: State<'_, SharedEngines>,
    text: State<'_, SharedRedactText>,
    source: Source,
    ratio: f64,
) -> Result<Vec<Placement>> {
    let (renderer, engines, text) = (renderer.inner().clone(), engines.inner().clone(), text.inner().clone());
    blocking(move || {
        let sizes: Vec<(f64, f64)> = renderer.info(&source)?.pages.iter().map(|p| (f64::from(p.width), f64::from(p.height))).collect();
        Ok(signature_spots(&pdf_text(&renderer, &engines, &text, &source)?, &sizes, ratio))
    })
    .await
}

/// The same search in a picture, whose text is read first.
#[tauri::command]
pub async fn redact_find_image(
    engines: State<'_, SharedEngines>,
    text: State<'_, SharedRedactText>,
    path: PathBuf,
    kinds: Vec<Kind>,
    words: Vec<String>,
) -> Result<Vec<Placement>> {
    let (engines, text) = (engines.inner().clone(), text.inner().clone());
    blocking(move || {
        let pages = text.of(&path, None, || {
            Ok(vec![chars_of_lines(&engines.read(reader(), flatten_white(&load_upright(&path)?))?)])
        })?;
        Ok(find(&pages, &kinds, &words))
    })
    .await
}

/// Saves a copy of the PDF where every area is blacked out with nothing underneath.
#[tauri::command]
pub async fn redact_pdf(renderer: State<'_, SharedRenderer>, source: Source, areas: Vec<Placement>, out: PathBuf) -> Result<()> {
    let renderer = renderer.inner().clone();
    blocking(move || redact(&renderer, &source, &areas, &out)).await
}

/// Saves a copy of a picture with every area blacked out.
#[tauri::command]
pub async fn redact_image(path: PathBuf, areas: Vec<Placement>, out: PathBuf) -> Result<()> {
    blocking(move || crate::engine::redact::redact_image(&path, &areas, &out)).await
}

// ---- Text recognition ---------------------------------------------------------------
// The window drives recognition one page at a time, so it can show progress and so the
// Tesseract engine, which runs in the window, fits the same flow.

pub type SharedEngines = Arc<Engines>;

/// Engines this build offers, best first.
#[tauri::command]
pub fn ocr_engines() -> Vec<&'static str> {
    if ocr::system_available() {
        vec!["System", "Paddle", "Tesseract"]
    } else {
        vec!["Paddle", "Tesseract"]
    }
}

fn page_for_reading(renderer: &Renderer, source: &Source, page: u32) -> Result<image::RgbImage> {
    Ok(image::DynamicImage::ImageRgba8(renderer.page_at_dpi(source, page, ocr::DPI)?).into_rgb8())
}

/// Reads one page with an engine that runs on the Rust side.
#[tauri::command]
pub async fn ocr_page(
    renderer: State<'_, SharedRenderer>,
    engines: State<'_, SharedEngines>,
    source: Source,
    page: u32,
    engine: NativeEngine,
) -> Result<Vec<Line>> {
    let (renderer, engines) = (renderer.inner().clone(), engines.inner().clone());
    blocking(move || engines.read(engine, page_for_reading(&renderer, &source, page)?)).await
}

/// One page as a PNG, for the engine that runs in the window.
#[tauri::command]
pub async fn ocr_page_image(renderer: State<'_, SharedRenderer>, source: Source, page: u32) -> Result<Response> {
    let renderer = renderer.inner().clone();
    blocking(move || {
        let mut png = std::io::Cursor::new(Vec::new());
        page_for_reading(&renderer, &source, page)?
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| Error::Other(format!("Could not encode the page: {e}")))?;
        Ok(Response::new(png.into_inner()))
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Saved {
    output: PathBuf,
    bytes_in: u64,
    bytes_out: u64,
}

/// Saves `{name}-searchable.pdf` in `out_dir`: a copy of the PDF with the recognised
/// lines as an invisible text layer. Never overwrites an existing file.
#[tauri::command]
pub async fn ocr_save(source: Source, pages: Vec<Vec<Line>>, out_dir: PathBuf) -> Result<Saved> {
    blocking(move || {
        check_folder(&out_dir)?;
        let output = output_for(&source.path, &out_dir, "-searchable", "pdf");
        ocr::write_text_layer(&source, &pages, &output)?;
        let size = |p: &Path| p.metadata().map_or(0, |m| m.len());
        Ok(Saved { bytes_in: size(&source.path), bytes_out: size(&output), output })
    })
    .await
}

/// Saves the recognised text as `{name}.txt` in `out_dir`. Never overwrites an existing file.
#[tauri::command]
pub async fn ocr_save_text(source: Source, text: String, out_dir: PathBuf) -> Result<PathBuf> {
    blocking(move || {
        check_folder(&out_dir)?;
        let output = output_for(&source.path, &out_dir, "", "txt");
        crate::engine::output::write_atomic(&output, &[], |tmp| Ok(std::fs::write(tmp, text)?))?;
        Ok(output)
    })
    .await
}

// ---- Batch commands -------------------------------------------------------------
// One file after another; a file that fails is reported through `on_event` and the
// rest still run. The command itself fails only if the output folder is unusable.

fn check_folder(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        Ok(())
    } else {
        Err(Error::Other(format!("{} is not a folder", dir.display())))
    }
}

/// `dir/{input's name}{suffix}.{ext}`, numbered if that exists, so nothing is overwritten.
fn output_for(input: &Path, dir: &Path, suffix: &str, ext: &str) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    unique_path(dir, &format!("{stem}{suffix}"), ext)
}

#[tauri::command]
pub async fn protect_batch(
    sources: Vec<Source>,
    password: String,
    out_dir: PathBuf,
    on_event: Channel<JobEvent>,
) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let emit = |e| drop(on_event.send(e));
        run_batch(&sources, |s| &s.path, emit, |s| {
            let out = output_for(&s.path, &out_dir, "-protected", "pdf");
            protect(s, &password, &out)?;
            Ok(Done::Wrote(out))
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn clean_batch(sources: Vec<Source>, what: What, out_dir: PathBuf, on_event: Channel<JobEvent>) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let emit = |e| drop(on_event.send(e));
        run_batch(&sources, |s| &s.path, emit, |s| {
            let out = output_for(&s.path, &out_dir, "-clean", "pdf");
            clean(s, what, &out)?;
            Ok(Done::Wrote(out))
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn unlock_batch(sources: Vec<Source>, out_dir: PathBuf, on_event: Channel<JobEvent>) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let emit = |e| drop(on_event.send(e));
        run_batch(&sources, |s| &s.path, emit, |s| {
            let out = output_for(&s.path, &out_dir, "-unlocked", "pdf");
            unlock(s, &out)?;
            Ok(Done::Wrote(out))
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn compress_batch(
    sources: Vec<Source>,
    level: Level,
    max_bytes: Option<u64>,
    out_dir: PathBuf,
    on_event: Channel<JobEvent>,
) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let emit = |e| drop(on_event.send(e));
        run_batch(&sources, |s| &s.path, emit, |s| {
            let out = output_for(&s.path, &out_dir, "-compressed", "pdf");
            let done = match max_bytes {
                Some(max) => compress_under(s, max, &out)?,
                None => compress(s, level, &out)?,
            };
            Ok(match (done.written, done.missed) {
                (true, true) => Done::WroteBut(out, "Still above the size you asked for. Only photos and scans are reduced, and these are as small as they go; the rest is text, drawings and fonts.".into()),
                (true, false) => Done::Wrote(out),
                (false, _) if max_bytes.is_some_and(|max| done.bytes_in <= max) => {
                    Done::Skipped("Already under that size".into())
                }
                (false, _) => Done::Skipped("Already as small as it gets".into()),
            })
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn convert_images_batch(
    images: Vec<PathBuf>,
    opts: ConvertOptions,
    out_dir: PathBuf,
    on_event: Channel<JobEvent>,
) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let ext = match opts.format {
            OutFormat::Jpeg => "jpg",
            OutFormat::Png => "png",
            OutFormat::Webp => "webp",
        };
        let emit = |e| drop(on_event.send(e));
        run_batch(&images, |p| p.as_path(), emit, |path| {
            // Same name, new extension; numbered if taken, so `a.png` to PNG gives `a (2).png`.
            let out = output_for(path, &out_dir, "", ext);
            convert_image(path, opts, &out)?;
            Ok(Done::Wrote(out))
        });
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn stamp_batch(
    sources: Vec<Source>,
    stamp_with: Stamp,
    out_dir: PathBuf,
    on_event: Channel<JobEvent>,
) -> Result<()> {
    blocking(move || {
        check_folder(&out_dir)?;
        let emit = |e| drop(on_event.send(e));
        run_batch(&sources, |s| &s.path, emit, |s| {
            let out = output_for(&s.path, &out_dir, "-stamped", "pdf");
            stamp(s, &stamp_with, &out)?;
            Ok(Done::Wrote(out))
        });
        Ok(())
    })
    .await
}
