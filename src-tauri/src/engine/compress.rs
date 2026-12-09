//! Making PDFs smaller by recompressing the photos and scans inside them.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{inherited, open, Source};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, GrayImage, ImageFormat, RgbImage};
use qpdf::{
    ObjectStreamMode, QPdf, QPdfArray, QPdfDictionary, QPdfObject, QPdfObjectLike, QPdfObjectType, QPdfScalar,
    QPdfStream, StreamDecodeLevel,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum Level {
    /// JPEG quality 80, longest side at most 2400 px.
    Light,
    /// Quality 65, 1600 px.
    Balanced,
    /// Quality 45, 1000 px.
    Strong,
}

#[derive(Debug)]
pub struct Outcome {
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub written: bool,
    /// A size was asked for and even the strongest setting stays above it.
    pub missed: bool,
}

/// (JPEG quality, longest side) from barely visible to rough, for reaching a size.
const LADDER: [(u8, u32); 9] =
    [(85, 3000), (80, 2400), (72, 2000), (65, 1600), (55, 1300), (45, 1000), (38, 800), (30, 600), (25, 450)];

impl Level {
    /// (JPEG quality, longest side in pixels)
    fn settings(self) -> (u8, u32) {
        match self {
            Level::Light => (80, 2400),
            Level::Balanced => (65, 1600),
            Level::Strong => (45, 1000),
        }
    }
}

/// Writes `out` only if the result is smaller than the input. Otherwise `written` is
/// false, `bytes_out == bytes_in`, and nothing is created.
pub fn compress(src: &Source, level: Level, out: &Path) -> Result<Outcome> {
    save_smaller(src, out, |tmp| shrink_to(src, level.settings(), tmp))
}

/// Like `compress`, with the gentlest setting that brings the file under `max_bytes`.
/// If none does, the smallest result is written and `missed` is set. A file already
/// under the size is left alone.
// ponytail: every setting tried reads and recompresses the whole file again (four
// times at most). Keeping decoded images between tries would cost a lot of memory.
pub fn compress_under(src: &Source, max_bytes: u64, out: &Path) -> Result<Outcome> {
    let bytes_in = std::fs::metadata(&src.path)?.len();
    if bytes_in <= max_bytes {
        return Ok(Outcome { bytes_in, bytes_out: bytes_in, written: false, missed: false });
    }
    let mut outcome = save_smaller(src, out, |tmp| {
        // Stronger settings give smaller files, so halving finds the first that fits.
        let (mut gentle, mut rough) = (0, LADDER.len() - 1);
        let mut last = None;
        while gentle < rough {
            let middle = (gentle + rough) / 2;
            let size = shrink_to(src, LADDER[middle], tmp)?;
            last = Some((middle, size));
            if size <= max_bytes {
                rough = middle;
            } else {
                gentle = middle + 1;
            }
        }
        match last {
            Some((step, size)) if step == gentle => Ok(size),
            _ => shrink_to(src, LADDER[gentle], tmp),
        }
    })?;
    outcome.missed = outcome.bytes_out > max_bytes;
    Ok(outcome)
}

/// Writes `src` to `to` with its images recompressed, and returns the size written.
fn shrink_to(src: &Source, (quality, max_side): (u8, u32), to: &Path) -> Result<u64> {
    let pdf = open(src)?;
    for_each_image(&pdf, &mut |image| {
        recompress(&pdf, &image, quality, max_side);
    })?;
    let mut writer = pdf.writer();
    writer.object_stream_mode(ObjectStreamMode::Generate).compress_streams(true);
    writer.write(to)?;
    Ok(std::fs::metadata(to)?.len())
}

/// Keeps what `write` produced only if it is smaller than the input.
fn save_smaller(src: &Source, out: &Path, write: impl FnOnce(&Path) -> Result<u64>) -> Result<Outcome> {
    let bytes_in = std::fs::metadata(&src.path)?.len();
    let mut bytes_out = bytes_in;
    let mut no_gain = false;
    let result = write_atomic(out, &[&src.path], |tmp| {
        let size = write(tmp)?;
        if size >= bytes_in {
            // Failing here makes write_atomic discard the temp file.
            no_gain = true;
            return Err(Error::Empty);
        }
        bytes_out = size;
        Ok(())
    });
    match result {
        Ok(()) => Ok(Outcome { bytes_in, bytes_out, written: true, missed: false }),
        Err(_) if no_gain => Ok(Outcome { bytes_in, bytes_out: bytes_in, written: false, missed: false }),
        Err(e) => Err(e),
    }
}

/// Calls `visit` once for every image XObject reachable from the pages, including
/// images inside form XObjects. (The qpdf crate cannot list all objects, so images are
/// found by walking each page's resources.)
pub fn for_each_image(pdf: &QPdf, visit: &mut dyn FnMut(QPdfStream)) -> Result<()> {
    for_each_xobject(pdf, &mut |stream, image| {
        if image {
            visit(stream)
        }
    })
}

/// Like `for_each_image`, but form XObjects are visited too. The flag says "is an image".
pub fn for_each_xobject(pdf: &QPdf, visit: &mut dyn FnMut(QPdfStream, bool)) -> Result<()> {
    let mut seen = HashSet::new();
    for page in pdf.get_pages()? {
        if let Some(resources) = inherited(&page, "/Resources") {
            walk(resources, &mut seen, visit);
        }
    }
    Ok(())
}

fn walk(resources: QPdfObject, seen: &mut HashSet<(u32, u32)>, visit: &mut dyn FnMut(QPdfStream, bool)) {
    let Some(xobjects) = dictionary(resources).and_then(|r| r.get("/XObject")).and_then(dictionary) else {
        return;
    };
    for key in xobjects.keys() {
        let Some(object) = xobjects.get(&key) else { continue };
        // Shared images are handled once; this also stops forms that refer to themselves.
        if object.get_type() != QPdfObjectType::Stream || !seen.insert((object.get_id(), object.get_generation())) {
            continue;
        }
        let stream = QPdfStream::from(object);
        let dict = stream.get_dictionary();
        match name(&dict, "/Subtype").as_deref() {
            Some("/Image") => visit(stream, true),
            Some("/Form") => {
                visit(stream, false);
                if let Some(inner) = dict.get("/Resources") {
                    walk(inner, seen, visit);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn dictionary(object: QPdfObject) -> Option<QPdfDictionary> {
    (object.get_type() == QPdfObjectType::Dictionary).then(|| QPdfDictionary::from(object))
}

pub(super) fn name(dict: &QPdfDictionary, key: &str) -> Option<String> {
    dict.get(key).filter(|v| v.get_type() == QPdfObjectType::Name).map(|v| v.as_name())
}

/// Images larger than this are skipped rather than decoded into memory.
const MAX_PIXELS: u64 = 100_000_000;

/// 1 for grey, 3 for RGB, None for anything else. `[/ICCBased profile]` counts by the
/// profile's channel count; the entry itself is never changed.
fn channels(dict: &QPdfDictionary) -> Option<u64> {
    let space = dict.get("/ColorSpace")?;
    match space.get_type() {
        QPdfObjectType::Name => match space.as_name().as_str() {
            "/DeviceRGB" => Some(3),
            "/DeviceGray" => Some(1),
            _ => None,
        },
        QPdfObjectType::Array => {
            let parts = QPdfArray::from(space);
            let kind = parts.get(0).filter(|k| parts.len() == 2 && k.get_type() == QPdfObjectType::Name)?;
            let profile = parts.get(1).filter(|p| p.get_type() == QPdfObjectType::Stream)?;
            let n = QPdfStream::from(profile).get_dictionary().get("/N").map(|n| QPdfScalar::from(n).as_i64())?;
            (kind.as_name() == "/ICCBased" && (n == 1 || n == 3)).then_some(n as u64)
        }
        _ => None,
    }
}

/// Re-encodes one image as a smaller JPEG, if it is a kind we handle and the result is
/// worth it. Returns None (leaving the image byte-for-byte alone) otherwise.
///
/// Handled: 8-bit grey or RGB images stored as JPEG or as Flate (how scanners and
/// screenshots usually end up in a PDF). Left alone: 1-bit and indexed images, CMYK,
/// masks, and images with a /Decode array.
fn recompress(pdf: &QPdf, image: &QPdfStream, quality: u8, max_side: u32) -> Option<()> {
    let dict = image.get_dictionary();
    let int = |key: &str| dict.get(key).map(|v| QPdfScalar::from(v).as_i64());
    let filter = dict.get("/Filter")?;
    let filter = match filter.get_type() {
        QPdfObjectType::Name => filter.as_name(),
        QPdfObjectType::Array => {
            let filters = QPdfArray::from(filter);
            let only = filters.get(0).filter(|f| filters.len() == 1 && f.get_type() == QPdfObjectType::Name)?;
            only.as_name()
        }
        _ => return None,
    };
    let is_mask = dict.get("/ImageMask").is_some_and(|m| m.as_bool());
    if int("/BitsPerComponent") != Some(8) || is_mask || dict.has("/Decode") {
        return None;
    }
    let channels = channels(&dict)?;
    let stored = image.get_data(StreamDecodeLevel::None).ok()?;

    let decoded = match filter.as_str() {
        "/DCTDecode" if !dict.has("/DecodeParms") => {
            let decoded = image::load_from_memory_with_format(&stored, ImageFormat::Jpeg).ok()?;
            let expected = if channels == 1 { ColorType::L8 } else { ColorType::Rgb8 };
            (decoded.color() == expected).then_some(decoded)?
        }
        "/FlateDecode" => {
            let width = u32::try_from(int("/Width")?).ok()?;
            let height = u32::try_from(int("/Height")?).ok()?;
            if u64::from(width) * u64::from(height) > MAX_PIXELS {
                return None;
            }
            // qpdf undoes the Flate compression (and any PNG predictor) for us.
            let samples = image.get_data(StreamDecodeLevel::Generalized).ok()?.to_vec();
            if samples.len() as u64 != u64::from(width) * u64::from(height) * channels {
                return None;
            }
            if channels == 1 {
                DynamicImage::ImageLuma8(GrayImage::from_raw(width, height, samples)?)
            } else {
                DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, samples)?)
            }
        }
        _ => return None,
    };

    let smaller = if decoded.width().max(decoded.height()) > max_side {
        decoded.resize(max_side, max_side, FilterType::Lanczos3)
    } else {
        decoded
    };
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&smaller).ok()?;
    // Re-encoding loses a little quality every time, so only do it for a real saving
    // (10%). This also keeps flat graphics lossless, where a JPEG would be bigger.
    if bytes.len() * 10 >= stored.len() * 9 {
        return None;
    }
    image.replace_data(&bytes, pdf.new_name("/DCTDecode"), pdf.new_null());
    dict.remove("/DecodeParms");
    dict.set("/Width", pdf.new_integer(smaller.width().into()));
    dict.set("/Height", pdf.new_integer(smaller.height().into()));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::source::open;
    use crate::engine::testutil::*;
    use std::fs;

    /// (object id, /Width, /Height, raw stream bytes) of every image in the file.
    fn images(path: &Path) -> Vec<(u32, i64, i64, Vec<u8>)> {
        let pdf = open(&Source::plain(path)).unwrap();
        let mut seen = Vec::new();
        for_each_image(&pdf, &mut |image| {
            let dict = image.get_dictionary();
            let int = |key| QPdfScalar::from(dict.get(key).unwrap()).as_i64();
            seen.push((image.get_id(), int("/Width"), int("/Height"), image.get_data(StreamDecodeLevel::None).unwrap().to_vec()));
        })
        .unwrap();
        seen
    }

    fn save(pdf: &QPdf, dir: &Path, name: &str) -> Source {
        let path = dir.join(name);
        pdf.writer().write(&path).unwrap();
        Source::plain(path)
    }

    #[test]
    fn large_jpeg_shrinks_and_is_downscaled() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 3000, 2000));
        let out = dir.path().join("out.pdf");
        let done = compress(&src, Level::Balanced, &out).unwrap();
        assert!(done.written);
        assert_eq!(done.bytes_in, fs::metadata(&src.path).unwrap().len());
        assert_eq!(done.bytes_out, fs::metadata(&out).unwrap().len());
        assert!(done.bytes_out < done.bytes_in / 2, "{done:?}");
        let found = images(&out);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].1, found[0].2), (1600, 1067));
        let decoded = image::load_from_memory_with_format(&found[0].3, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1600, 1067));
    }

    #[test]
    fn small_image_is_not_upscaled() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 400, 300));
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        let found = images(&out);
        assert_eq!((found[0].1, found[0].2), (400, 300));
    }

    #[test]
    fn stronger_level_is_smaller() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 1200, 800));
        let light = compress(&src, Level::Light, &dir.path().join("light.pdf")).unwrap();
        let strong = compress(&src, Level::Strong, &dir.path().join("strong.pdf")).unwrap();
        assert!(strong.bytes_out < light.bytes_out, "{light:?} {strong:?}");
    }

    #[test]
    fn a_size_is_reached_with_the_gentlest_setting_that_fits() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 1500, 1000));
        let light = compress(&src, Level::Light, &dir.path().join("light.pdf")).unwrap().bytes_out;
        let strong = compress(&src, Level::Strong, &dir.path().join("strong.pdf")).unwrap().bytes_out;
        let target = (light + strong) / 2;
        let out = dir.path().join("out.pdf");
        let done = compress_under(&src, target, &out).unwrap();
        assert!(done.written && !done.missed, "{done:?}");
        assert_eq!(done.bytes_out, fs::metadata(&out).unwrap().len());
        assert!(done.bytes_out <= target && done.bytes_out > strong, "{done:?} target {target} strong {strong}");
        // The next gentler setting would not have fitted.
        let step = LADDER.iter().position(|&s| shrink_to(&src, s, &dir.path().join("t.pdf")).unwrap() == done.bytes_out).unwrap();
        assert!(shrink_to(&src, LADDER[step - 1], &dir.path().join("t.pdf")).unwrap() > target);
    }

    #[test]
    fn an_impossible_size_gives_the_smallest_file_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 1200, 800));
        let out = dir.path().join("out.pdf");
        let done = compress_under(&src, 10, &out).unwrap();
        assert!(done.written && done.missed, "{done:?}");
        assert_eq!(done.bytes_out, shrink_to(&src, LADDER[LADDER.len() - 1], &dir.path().join("t.pdf")).unwrap());
        assert_eq!(done.bytes_out, fs::metadata(&out).unwrap().len());
    }

    #[test]
    fn a_file_already_under_the_size_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 300, 200));
        let out = dir.path().join("out.pdf");
        let done = compress_under(&src, u64::MAX, &out).unwrap();
        assert!(!done.written && !done.missed && !out.exists());
    }

    #[test]
    fn nothing_is_written_when_there_is_no_gain() {
        let dir = tempfile::tempdir().unwrap();
        // First pass packs the file as tightly as we can; a second pass has nothing left to do.
        let once = dir.path().join("once.pdf");
        assert!(compress(&Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 600, 400)), Level::Balanced, &once).unwrap().written);
        let twice = dir.path().join("twice.pdf");
        let done = compress(&Source::plain(&once), Level::Balanced, &twice).unwrap();
        assert!(!done.written, "{done:?}");
        assert_eq!(done.bytes_out, done.bytes_in);
        assert!(!twice.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no temp file left behind");
    }

    #[test]
    fn page_count_and_sizes_survive() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let image = jpeg_xobject(&pdf, &noisy_jpeg(900, 600), 900, 600, "/DeviceRGB");
        add_page_showing(&pdf, &[&image]);
        add_page_showing(&pdf, &[]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        assert_eq!(describe(&out, None), describe(&src.path, None));
        assert_eq!(describe(&out, None).len(), 2);
    }

    #[test]
    fn image_used_on_two_pages_is_processed_once() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let shared = jpeg_xobject(&pdf, &noisy_jpeg(900, 600), 900, 600, "/DeviceRGB");
        add_page_showing(&pdf, &[&shared]);
        add_page_showing(&pdf, &[&shared]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let mut visits = 0;
        for_each_image(&open(&src).unwrap(), &mut |_| visits += 1).unwrap();
        assert_eq!(visits, 1);
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        assert_eq!(images(&out).len(), 1, "both pages still share one image object");
    }

    #[test]
    fn images_inside_form_xobjects_are_compressed() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let image = jpeg_xobject(&pdf, &noisy_jpeg(2000, 1000), 2000, 1000, "/DeviceRGB");
        let form = pdf.new_stream(b"q 200 0 0 200 0 0 cm /Inner Do Q");
        let form_dict = form.get_dictionary();
        form_dict.set("/Type", pdf.new_name("/XObject"));
        form_dict.set("/Subtype", pdf.new_name("/Form"));
        form_dict.set("/BBox", pdf.parse_object("[0 0 200 200]").unwrap());
        let inner = pdf.new_dictionary();
        inner.set("/Inner", &image);
        let resources = pdf.new_dictionary();
        resources.set("/XObject", inner);
        form_dict.set("/Resources", resources);
        add_page_showing(&pdf, &[&form]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Balanced, &out).unwrap().written);
        let found = images(&out);
        assert_eq!((found[0].1, found[0].2), (1600, 800));
    }

    #[test]
    fn images_we_do_not_understand_are_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let photo = jpeg_xobject(&pdf, &noisy_jpeg(900, 600), 900, 600, "/DeviceRGB");
        // Claims CMYK: we must not touch it, whatever its bytes are.
        let cmyk_bytes = noisy_jpeg(300, 200);
        let cmyk = jpeg_xobject(&pdf, &cmyk_bytes, 300, 200, "/DeviceCMYK");
        add_page_showing(&pdf, &[&photo, &cmyk]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        let found = images(&out);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|(_, w, h, bytes)| (*w, *h) == (300, 200) && *bytes == cmyk_bytes));
    }

    #[test]
    fn encrypted_input_needs_password() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_encrypted(dir.path(), "a.pdf", 1, "s3cret"));
        let r = compress(&src, Level::Balanced, &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::NeedsPassword(_))), "{r:?}");
    }

    #[test]
    fn compressed_pdf_still_renders() {
        // An independent reader (PDFium) can draw the recompressed image.
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 2000, 2000));
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        let img = crate::engine::render::test_renderer().page_image(&Source::plain(&out), 0, 100).unwrap();
        // Noise averages to grey; a failed image draw would leave the page white.
        let p = img.get_pixel(50, 50).0;
        assert!(p[0] < 230 && p[1] < 230 && p[2] < 230, "{p:?}");
    }

    /// (filter name, /Width, /Height, /ColorSpace as written) of the only image in the file.
    fn only_image(path: &Path) -> (String, i64, i64, String) {
        let pdf = open(&Source::plain(path)).unwrap();
        let mut seen = Vec::new();
        for_each_image(&pdf, &mut |image| {
            let dict = image.get_dictionary();
            let int = |key| QPdfScalar::from(dict.get(key).unwrap()).as_i64();
            let filter = dict.get("/Filter").map_or(String::new(), |f| f.to_string());
            seen.push((filter, int("/Width"), int("/Height"), dict.get("/ColorSpace").unwrap().to_string()));
        })
        .unwrap();
        assert_eq!(seen.len(), 1);
        seen.remove(0)
    }

    #[test]
    fn scanned_colour_image_becomes_a_smaller_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        add_page_showing(&pdf, &[&raw_xobject(&pdf, &noise(2000, 1500, 3), 2000, 1500, 8, "/DeviceRGB")]);
        let src = save(&pdf, dir.path(), "scan.pdf");
        let out = dir.path().join("out.pdf");
        let done = compress(&src, Level::Balanced, &out).unwrap();
        assert!(done.written && done.bytes_out < done.bytes_in / 2, "{done:?}");
        let (filter, w, h, space) = only_image(&out);
        assert_eq!((filter.as_str(), w, h, space.as_str()), ("/DCTDecode", 1600, 1200, "/DeviceRGB"));
        let p = crate::engine::render::test_renderer().page_image(&Source::plain(&out), 0, 100).unwrap().get_pixel(50, 50).0;
        assert!(p[0] < 230 && p[1] < 230 && p[2] < 230, "image no longer draws: {p:?}");
    }

    #[test]
    fn scanned_grey_image_becomes_a_smaller_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        add_page_showing(&pdf, &[&raw_xobject(&pdf, &noise(1200, 900, 1), 1200, 900, 8, "/DeviceGray")]);
        let src = save(&pdf, dir.path(), "scan.pdf");
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Strong, &out).unwrap().written);
        let (filter, w, h, space) = only_image(&out);
        assert_eq!((filter.as_str(), w, h, space.as_str()), ("/DCTDecode", 1000, 750, "/DeviceGray"));
    }

    #[test]
    fn colour_managed_jpeg_is_recompressed_and_keeps_its_colour_space() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let image = jpeg_xobject(&pdf, &noisy_jpeg(2000, 1000), 2000, 1000, "/DeviceRGB");
        image.get_dictionary().set("/ColorSpace", icc_based(&pdf, 3));
        add_page_showing(&pdf, &[&image]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let out = dir.path().join("out.pdf");
        assert!(compress(&src, Level::Balanced, &out).unwrap().written);
        let (filter, w, h, space) = only_image(&out);
        assert_eq!((filter.as_str(), w, h), ("/DCTDecode", 1600, 800));
        assert!(space.contains("/ICCBased"), "{space}");
    }

    #[test]
    fn colour_space_with_the_wrong_channel_count_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let image = jpeg_xobject(&pdf, &noisy_jpeg(2000, 1000), 2000, 1000, "/DeviceRGB");
        image.get_dictionary().set("/ColorSpace", icc_based(&pdf, 4));
        add_page_showing(&pdf, &[&image]);
        let src = save(&pdf, dir.path(), "a.pdf");
        let out = dir.path().join("out.pdf");
        compress(&src, Level::Strong, &out).unwrap();
        let checked = if out.exists() { out } else { src.path.clone() };
        assert_eq!(only_image(&checked).1, 2000);
    }

    #[test]
    fn flat_colour_graphic_stays_lossless() {
        // One colour compresses to almost nothing as Flate; a JPEG would be bigger.
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        add_page_showing(&pdf, &[&raw_xobject(&pdf, &vec![200u8; 300 * 300 * 3], 300, 300, 8, "/DeviceRGB")]);
        let src = save(&pdf, dir.path(), "flat.pdf");
        let out = dir.path().join("out.pdf");
        compress(&src, Level::Strong, &out).unwrap();
        let checked = if out.exists() { out } else { src.path.clone() };
        assert_eq!(only_image(&checked).0, "/FlateDecode");
    }

    #[test]
    fn one_bit_image_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        add_page_showing(&pdf, &[&raw_xobject(&pdf, &noise(100, 800, 1), 800, 800, 1, "/DeviceGray")]);
        let src = save(&pdf, dir.path(), "bw.pdf");
        let out = dir.path().join("out.pdf");
        compress(&src, Level::Strong, &out).unwrap();
        let checked = if out.exists() { out } else { src.path.clone() };
        let (filter, w, ..) = only_image(&checked);
        assert_eq!((filter.as_str(), w), ("/FlateDecode", 800));
    }

    #[test]
    fn sample_data_of_the_wrong_length_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        // Claims 1000 x 1000 RGB but holds far fewer bytes.
        add_page_showing(&pdf, &[&raw_xobject(&pdf, &noise(100, 100, 3), 1000, 1000, 8, "/DeviceRGB")]);
        let src = save(&pdf, dir.path(), "odd.pdf");
        let out = dir.path().join("out.pdf");
        compress(&src, Level::Strong, &out).unwrap();
        let checked = if out.exists() { out } else { src.path.clone() };
        assert_eq!(only_image(&checked).0, "/FlateDecode");
    }
}
