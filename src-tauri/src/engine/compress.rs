//! Making PDFs smaller by recompressing the photos inside them.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{inherited, open, Source};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ColorType, ImageFormat};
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
}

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
    let bytes_in = std::fs::metadata(&src.path)?.len();
    let pdf = open(src)?;
    let (quality, max_side) = level.settings();
    for_each_image(&pdf, &mut |image| {
        recompress(&pdf, &image, quality, max_side);
    })?;

    let mut bytes_out = bytes_in;
    let mut no_gain = false;
    let result = write_atomic(out, &[&src.path], |tmp| {
        let mut writer = pdf.writer();
        writer.object_stream_mode(ObjectStreamMode::Generate).compress_streams(true);
        writer.write(tmp)?;
        let size = std::fs::metadata(tmp)?.len();
        if size >= bytes_in {
            // Failing here makes write_atomic discard the temp file.
            no_gain = true;
            return Err(Error::Empty);
        }
        bytes_out = size;
        Ok(())
    });
    match result {
        Ok(()) => Ok(Outcome { bytes_in, bytes_out, written: true }),
        Err(_) if no_gain => Ok(Outcome { bytes_in, bytes_out: bytes_in, written: false }),
        Err(e) => Err(e),
    }
}

/// Calls `visit` once for every image XObject reachable from the pages, including
/// images inside form XObjects. (The qpdf crate cannot list all objects, so images are
/// found by walking each page's resources.)
pub fn for_each_image(pdf: &QPdf, visit: &mut dyn FnMut(QPdfStream)) -> Result<()> {
    let mut seen = HashSet::new();
    for page in pdf.get_pages()? {
        if let Some(resources) = inherited(&page, "/Resources") {
            walk(resources, &mut seen, visit);
        }
    }
    Ok(())
}

fn walk(resources: QPdfObject, seen: &mut HashSet<(u32, u32)>, visit: &mut dyn FnMut(QPdfStream)) {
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
            Some("/Image") => visit(stream),
            Some("/Form") => {
                if let Some(inner) = dict.get("/Resources") {
                    walk(inner, seen, visit);
                }
            }
            _ => {}
        }
    }
}

fn dictionary(object: QPdfObject) -> Option<QPdfDictionary> {
    (object.get_type() == QPdfObjectType::Dictionary).then(|| QPdfDictionary::from(object))
}

fn name(dict: &QPdfDictionary, key: &str) -> Option<String> {
    dict.get(key).filter(|v| v.get_type() == QPdfObjectType::Name).map(|v| v.as_name())
}

/// Re-encodes one image smaller, if it is a kind we handle and the result is worth it.
/// Returns None (leaving the image byte-for-byte alone) otherwise.
// ponytail: only plain 8-bit RGB/Gray JPEG images are recompressed. Flate-encoded images
// (screenshots, scans saved as PNG) are untouched; add a Flate -> JPEG path if results
// disappoint on scanned documents.
fn recompress(pdf: &QPdf, image: &QPdfStream, quality: u8, max_side: u32) -> Option<()> {
    let dict = image.get_dictionary();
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
    let bits = dict.get("/BitsPerComponent").map(|b| QPdfScalar::from(b).as_i64());
    let is_mask = dict.get("/ImageMask").is_some_and(|m| m.as_bool());
    if filter != "/DCTDecode" || bits != Some(8) || is_mask || dict.has("/Decode") || dict.has("/DecodeParms") {
        return None;
    }
    let expected = match name(&dict, "/ColorSpace")?.as_str() {
        "/DeviceRGB" => ColorType::Rgb8,
        "/DeviceGray" => ColorType::L8,
        _ => return None,
    };

    let raw = image.get_data(StreamDecodeLevel::None).ok()?;
    let decoded = image::load_from_memory_with_format(&raw, ImageFormat::Jpeg).ok()?;
    if decoded.color() != expected {
        return None;
    }
    let smaller = if decoded.width().max(decoded.height()) > max_side {
        decoded.resize(max_side, max_side, FilterType::Lanczos3)
    } else {
        decoded
    };
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&smaller).ok()?;
    // Re-encoding loses a little quality every time, so only do it for a real saving (10%).
    if bytes.len() * 10 >= raw.len() * 9 {
        return None;
    }
    image.replace_data(&bytes, pdf.new_name("/DCTDecode"), pdf.new_null());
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
}
