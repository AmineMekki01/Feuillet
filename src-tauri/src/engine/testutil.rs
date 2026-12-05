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
