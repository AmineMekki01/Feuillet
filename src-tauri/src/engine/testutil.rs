//! Fixture PDFs for tests, built with qpdf itself.
use super::source::{inherited, open, Source};
use qpdf::writer::{EncryptionParams, EncryptionParamsR6};
use qpdf::{QPdf, QPdfArray, QPdfDictionary, QPdfObjectLike, QPdfScalar};
use std::path::{Path, PathBuf};

fn add_page(pdf: &QPdf, dict: &str) {
    let page = pdf.parse_object(dict).unwrap().into_indirect();
    pdf.add_page(&page, false).unwrap();
}

fn build(n: u32) -> QPdf {
    let pdf = QPdf::empty();
    for i in 0..n {
        add_page(&pdf, &format!("<< /Type /Page /MediaBox [0 0 {} 200] >>", 100 + i));
    }
    pdf
}

/// PDF with `n` pages. Page i (0-based) has MediaBox [0 0 100+i 200], so tests
/// tell pages apart by width.
pub fn fixture(dir: &Path, name: &str, n: u32) -> PathBuf {
    let path = dir.join(name);
    build(n).writer().write(&path).unwrap();
    path
}

/// Two pages whose MediaBox [0 0 300 400] and /Rotate 90 live on the parent
/// /Pages node, not on the pages themselves.
pub fn fixture_inherited(dir: &Path, name: &str) -> PathBuf {
    let pdf = QPdf::empty();
    add_page(&pdf, "<< /Type /Page >>");
    add_page(&pdf, "<< /Type /Page >>");
    let pages = QPdfDictionary::from(pdf.get_root().unwrap().get("/Pages").unwrap());
    pages.set("/MediaBox", pdf.parse_object("[0 0 300 400]").unwrap());
    pages.set("/Rotate", pdf.new_integer(90));
    let path = dir.join(name);
    pdf.writer().write(&path).unwrap();
    path
}

pub fn fixture_encrypted(dir: &Path, name: &str, n: u32, password: &str) -> PathBuf {
    let path = dir.join(name);
    build(n)
        .writer()
        .encryption_params(EncryptionParams::R6(EncryptionParamsR6 {
            user_password: password.into(),
            owner_password: password.into(),
            ..Default::default()
        }))
        .write(&path)
        .unwrap();
    path
}

/// (width, rotation) of every page, resolving inherited values.
pub fn describe(path: &Path, password: Option<&str>) -> Vec<(u32, u16)> {
    let pdf = open(&Source { path: path.into(), password: password.map(Into::into) }).unwrap();
    pdf.get_pages()
        .unwrap()
        .iter()
        .map(|page| {
            let media = QPdfArray::from(inherited(page, "/MediaBox").expect("page has no MediaBox"));
            let width = QPdfScalar::from(media.get(2).unwrap()).as_f64() as u32;
            let rotation = inherited(page, "/Rotate").map_or(0, |r| QPdfScalar::from(r).as_i64() as u16);
            (width, rotation)
        })
        .collect()
}

/// A `w` x `h` JPEG of noise at quality 95: large, and it shrinks a lot when recompressed.
pub fn noisy_jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut seed = 0x2545_F491u32;
    let img = image::RgbImage::from_fn(w, h, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
    });
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode_image(&img).unwrap();
    bytes
}

/// An image XObject holding `jpeg` as-is.
pub fn jpeg_xobject(pdf: &QPdf, jpeg: &[u8], w: u32, h: u32, color_space: &str) -> qpdf::QPdfStream {
    let stream = pdf.new_stream(b"");
    stream.replace_data(jpeg, pdf.new_name("/DCTDecode"), pdf.new_null());
    let dict = stream.get_dictionary();
    dict.set("/Type", pdf.new_name("/XObject"));
    dict.set("/Subtype", pdf.new_name("/Image"));
    dict.set("/Width", pdf.new_integer(w.into()));
    dict.set("/Height", pdf.new_integer(h.into()));
    dict.set("/BitsPerComponent", pdf.new_integer(8));
    dict.set("/ColorSpace", pdf.new_name(color_space));
    stream
}

/// Adds a 200 x 200 page whose resources name each of `xobjects` (/X0, /X1, ...).
pub fn add_page_showing(pdf: &QPdf, xobjects: &[&qpdf::QPdfStream]) {
    let names = pdf.new_dictionary();
    for (i, x) in xobjects.iter().enumerate() {
        names.set(&format!("/X{i}"), *x);
    }
    let resources = pdf.new_dictionary();
    resources.set("/XObject", names);
    let page = QPdfDictionary::from(pdf.parse_object("<< /Type /Page /MediaBox [0 0 200 200] >>").unwrap().into_indirect());
    page.set("/Resources", resources);
    page.set("/Contents", pdf.new_stream(b"q 200 0 0 200 0 0 cm /X0 Do Q"));
    pdf.add_page(&page, false).unwrap();
}

/// One page showing a `w` x `h` noisy JPEG.
pub fn fixture_with_jpeg(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let pdf = QPdf::empty();
    add_page_showing(&pdf, &[&jpeg_xobject(&pdf, &noisy_jpeg(w, h), w, h, "/DeviceRGB")]);
    let path = dir.join(name);
    pdf.writer().write(&path).unwrap();
    path
}

pub const RED: [u8; 3] = [220, 30, 30];
pub const GREEN: [u8; 3] = [30, 180, 30];
pub const BLUE: [u8; 3] = [30, 30, 220];
pub const YELLOW: [u8; 3] = [230, 220, 30];

/// A 40 x 20 JPEG as stored: red top-left, green top-right, blue bottom-left, yellow
/// bottom-right, tagged with EXIF orientation `orientation` (1 to 8).
pub fn fixture_jpeg_exif(dir: &Path, name: &str, orientation: u8) -> PathBuf {
    let img = image::RgbImage::from_fn(40, 20, |x, y| {
        image::Rgb(match (x < 20, y < 10) {
            (true, true) => RED,
            (false, true) => GREEN,
            (true, false) => BLUE,
            (false, false) => YELLOW,
        })
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&img).unwrap();
    // APP1 segment: "Exif", a little-endian TIFF header, one IFD entry (tag 0x0112 = orientation).
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    exif.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
    let mut bytes = jpeg[..2].to_vec();
    bytes.extend([0xFF, 0xE1]);
    bytes.extend(((exif.len() + 2) as u16).to_be_bytes());
    bytes.extend(exif);
    bytes.extend(&jpeg[2..]);
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A PNG filled with one colour.
pub fn fixture_png(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    image::RgbaImage::from_pixel(w, h, image::Rgba(rgba)).save(&path).unwrap();
    path
}

/// True if two colours are within JPEG-artifact distance of each other.
pub fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 60)
}

/// Seeded noise as raw 8-bit samples (`channels` per pixel).
pub fn noise(w: u32, h: u32, channels: u32) -> Vec<u8> {
    let mut seed = 0x9E37_79B9u32;
    (0..w * h * channels)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect()
}

/// An image XObject holding raw samples, stored Flate-compressed in the file.
pub fn raw_xobject(pdf: &QPdf, samples: &[u8], w: u32, h: u32, bits: u32, color_space: &str) -> qpdf::QPdfStream {
    let stream = pdf.new_stream(samples);
    let dict = stream.get_dictionary();
    dict.set("/Type", pdf.new_name("/XObject"));
    dict.set("/Subtype", pdf.new_name("/Image"));
    dict.set("/Width", pdf.new_integer(w.into()));
    dict.set("/Height", pdf.new_integer(h.into()));
    dict.set("/BitsPerComponent", pdf.new_integer(bits.into()));
    dict.set("/ColorSpace", pdf.parse_object(color_space).unwrap());
    stream
}

/// `[/ICCBased stream]` colour space with `n` channels (profile bytes are a stand-in).
pub fn icc_based(pdf: &QPdf, n: i64) -> qpdf::QPdfArray {
    let profile = pdf.new_stream(b"stand-in profile");
    profile.get_dictionary().set("/N", pdf.new_integer(n));
    let space = pdf.new_array();
    space.push(pdf.new_name("/ICCBased"));
    space.push(&profile);
    space
}

/// A 400 x 400 pt page with black Helvetica text: each entry is (text, size, x, baseline y).
pub fn fixture_text(dir: &Path, name: &str, lines: &[(&str, f64, f64, f64)]) -> PathBuf {
    let pdf = QPdf::empty();
    let page = QPdfDictionary::from(
        pdf.parse_object(
            "<< /Type /Page /MediaBox [0 0 400 400] /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 \
             /BaseFont /Helvetica /Encoding /WinAnsiEncoding >> >> >> >>",
        )
        .unwrap()
        .into_indirect(),
    );
    let content: String =
        lines.iter().map(|(text, size, x, y)| format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")).collect();
    page.set("/Contents", pdf.new_stream(content));
    pdf.add_page(&page, false).unwrap();
    let path = dir.join(name);
    pdf.writer().write(&path).unwrap();
    path
}

/// A real 256 x 128 HEIC file (as an iPhone would write): red top-left, green top-right,
/// blue bottom-left, yellow bottom-right. Copied into `dir` under `name`.
pub fn fixture_heic(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/quadrants.heic"), &path).unwrap();
    path
}
