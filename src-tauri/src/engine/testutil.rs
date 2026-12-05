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
