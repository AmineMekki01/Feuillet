use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{inherited, open, Source};
use qpdf::{ObjectStreamMode, QPdf, QPdfDictionary, QPdfObjectLike, QPdfScalar};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// One output page: page `page` (0-based) of `sources[source]`, turned by `rotate`
/// extra degrees (0, 90, 180 or 270).
#[derive(Clone, Debug, Deserialize)]
pub struct PageRef {
    pub source: usize,
    pub page: u32,
    pub rotate: u16,
}

/// Writes `pages`, in order, into one new PDF. Merge, extract, reorder, rotate and
/// delete are all this.
pub fn assemble(sources: &[Source], pages: &[PageRef], out: &Path) -> Result<()> {
    let opened = sources.iter().map(open).collect::<Result<Vec<_>>>()?;
    let inputs: Vec<&Path> = sources.iter().map(|s| s.path.as_path()).collect();
    write_pages(sources, &opened, pages, &inputs, out)
}

/// Attributes a page may inherit from its parents; they must travel with the page.
const INHERITABLE: [&str; 4] = ["/MediaBox", "/CropBox", "/Resources", "/Rotate"];

fn write_pages(sources: &[Source], opened: &[QPdf], pages: &[PageRef], inputs: &[&Path], out: &Path) -> Result<()> {
    if pages.is_empty() {
        return Err(Error::Empty);
    }
    let dest = QPdf::empty();
    for r in pages {
        if r.rotate % 90 != 0 {
            return Err(Error::Other(format!("Rotation must be a multiple of 90, got {}", r.rotate)));
        }
        let (src, pdf) = sources
            .get(r.source)
            .zip(opened.get(r.source))
            .ok_or_else(|| Error::Other(format!("No source file number {}", r.source)))?;
        let page = pdf
            .get_page(r.page)
            .ok_or_else(|| Error::NoSuchPage { path: src.path.clone(), page: r.page })?;
        for key in INHERITABLE {
            if !page.has(key) {
                if let Some(value) = inherited(&page, key) {
                    page.set(key, value);
                }
            }
        }
        // Each output page is a fresh dictionary, so the same source page can appear
        // more than once and each copy can carry its own rotation.
        // ponytail: an annotation's /P still points at the first copy, which keeps one
        // small extra object alive per page; rewrite /P if file size ever matters.
        let copied = QPdfDictionary::from(dest.copy_from_foreign(&page));
        let fresh = dest.new_dictionary();
        for key in copied.keys() {
            if key != "/Parent" {
                if let Some(value) = copied.get(&key) {
                    fresh.set(&key, value);
                }
            }
        }
        let base = fresh.get("/Rotate").map_or(0, |v| QPdfScalar::from(v).as_i64().rem_euclid(360));
        fresh.set("/Rotate", dest.new_integer((base + i64::from(r.rotate)) % 360));
        dest.add_page(fresh.into_indirect(), false)?;
    }
    write_atomic(out, inputs, |tmp| {
        let mut writer = dest.writer();
        writer.preserve_encryption(false).object_stream_mode(ObjectStreamMode::Preserve);
        Ok(writer.write(tmp)?)
    })
}

/// One output file per entry of `parts`: `out_dir/{stem}-{n}.pdf`, n from 1, zero-padded
/// to the width of `parts.len()`. Returns the paths written.
pub fn split(source: &Source, parts: &[Vec<u32>], out_dir: &Path, stem: &str) -> Result<Vec<PathBuf>> {
    let pdf = open(source)?;
    let count = pdf.get_num_pages()?;
    // Check everything first so a bad part does not leave half the files behind.
    if parts.is_empty() || parts.iter().any(Vec::is_empty) {
        return Err(Error::Empty);
    }
    if let Some(&page) = parts.iter().flatten().find(|&&p| p >= count) {
        return Err(Error::NoSuchPage { path: source.path.clone(), page });
    }
    let width = parts.len().to_string().len();
    let sources = std::slice::from_ref(source);
    let opened = std::slice::from_ref(&pdf);
    let mut written = Vec::with_capacity(parts.len());
    for (i, part) in parts.iter().enumerate() {
        let out = out_dir.join(format!("{stem}-{:0width$}.pdf", i + 1));
        let pages: Vec<PageRef> = part.iter().map(|&page| PageRef { source: 0, page, rotate: 0 }).collect();
        write_pages(sources, opened, &pages, &[&source.path], &out)?;
        written.push(out);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::*;
    use std::fs;

    fn all(source: usize, n: u32) -> Vec<PageRef> {
        (0..n).map(|page| PageRef { source, page, rotate: 0 }).collect()
    }
    fn pick(pages: &[u32]) -> Vec<PageRef> {
        pages.iter().map(|&page| PageRef { source: 0, page, rotate: 0 }).collect()
    }
    fn widths(path: &Path) -> Vec<u32> {
        describe(path, None).into_iter().map(|(w, _)| w).collect()
    }

    #[test]
    fn merge_keeps_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let b = Source::plain(fixture(dir.path(), "b.pdf", 3));
        let out = dir.path().join("out.pdf");
        let pages = [all(0, 2), all(1, 3)].concat();
        assemble(&[a, b], &pages, &out).unwrap();
        assert_eq!(widths(&out), [100, 101, 100, 101, 102]);
    }

    #[test]
    fn reorder_extract_delete() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 5));
        let out = dir.path().join("out.pdf");
        assemble(&[a], &pick(&[4, 0, 2]), &out).unwrap();
        assert_eq!(widths(&out), [104, 100, 102]);
    }

    #[test]
    fn rotate_adds_to_existing() {
        let dir = tempfile::tempdir().unwrap();
        // fixture_inherited pages are already at /Rotate 90; fixture pages have none.
        let turned = Source::plain(fixture_inherited(dir.path(), "t.pdf"));
        let flat = Source::plain(fixture(dir.path(), "f.pdf", 1));
        let out = dir.path().join("out.pdf");
        let pages = [
            PageRef { source: 0, page: 0, rotate: 270 },
            PageRef { source: 1, page: 0, rotate: 90 },
            PageRef { source: 1, page: 0, rotate: 0 },
        ];
        assemble(&[turned, flat], &pages, &out).unwrap();
        assert_eq!(describe(&out, None), [(300, 0), (100, 90), (100, 0)]);
    }

    #[test]
    fn rotation_must_be_a_quarter_turn() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        let r = assemble(&[a], &[PageRef { source: 0, page: 0, rotate: 45 }], &out);
        assert!(matches!(r, Err(Error::Other(_))));
        assert!(!out.exists());
    }

    #[test]
    fn inherited_attributes_survive_copy() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture_inherited(dir.path(), "a.pdf"));
        let out = dir.path().join("out.pdf");
        assemble(&[a], &pick(&[1]), &out).unwrap();
        assert_eq!(describe(&out, None), [(300, 90)]);
    }

    #[test]
    fn same_page_twice_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out.pdf");
        assemble(&[a], &pick(&[0, 0, 1]), &out).unwrap();
        assert_eq!(widths(&out), [100, 100, 101]);
    }

    #[test]
    fn encrypted_without_password() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture_encrypted(dir.path(), "a.pdf", 2, "s3cret"));
        let r = assemble(&[a], &pick(&[0]), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::NeedsPassword(_))), "{r:?}");
    }

    #[test]
    fn encrypted_wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture_encrypted(dir.path(), "a.pdf", 2, "s3cret");
        let a = Source { path, password: Some("nope".into()) };
        let r = assemble(&[a], &pick(&[0]), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::WrongPassword(_))), "{r:?}");
    }

    #[test]
    fn encrypted_right_password_output_is_not_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture_encrypted(dir.path(), "a.pdf", 2, "s3cret");
        let a = Source { path, password: Some("s3cret".into()) };
        let out = dir.path().join("out.pdf");
        assemble(&[a], &pick(&[1, 0]), &out).unwrap();
        assert_eq!(widths(&out), [101, 100]);
    }

    #[test]
    fn not_a_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.pdf");
        fs::write(&path, "hello").unwrap();
        let r = assemble(&[Source::plain(path)], &pick(&[0]), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::NotAPdf(_))), "{r:?}");
    }

    #[test]
    fn truncated_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let whole = fs::read(fixture(dir.path(), "a.pdf", 3)).unwrap();
        let path = dir.path().join("cut.pdf");
        fs::write(&path, &whole[..200]).unwrap();
        let r = assemble(&[Source::plain(path)], &pick(&[0]), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::NotAPdf(_))), "{r:?}");
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let r = assemble(&[Source::plain(dir.path().join("gone.pdf"))], &pick(&[0]), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::Io(_))), "{r:?}");
    }

    #[test]
    fn page_out_of_range() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out.pdf");
        let r = assemble(&[a], &pick(&[9]), &out);
        assert!(matches!(r, Err(Error::NoSuchPage { page: 9, .. })), "{r:?}");
        assert!(!out.exists());
    }

    #[test]
    fn empty_page_list() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out.pdf");
        assert!(matches!(assemble(&[a], &[], &out), Err(Error::Empty)));
        assert!(!out.exists());
    }

    #[test]
    fn output_equal_to_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), "a.pdf", 2);
        let before = fs::read(&path).unwrap();
        let r = assemble(&[Source::plain(&path)], &pick(&[1]), &path);
        assert!(matches!(r, Err(Error::OutputIsInput(_))), "{r:?}");
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn unicode_and_spaces_in_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("dossier é");
        fs::create_dir(&dir).unwrap();
        let a = Source::plain(fixture(&dir, "Relevé été 2026.pdf", 2));
        let out = dir.join("résultat final.pdf");
        assemble(&[a], &pick(&[1, 0]), &out).unwrap();
        assert_eq!(widths(&out), [101, 100]);
    }

    #[test]
    fn split_names_and_contents() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 5));
        let out_dir = dir.path().join("parts");
        fs::create_dir(&out_dir).unwrap();
        let written = split(&a, &[vec![0, 1], vec![2], vec![3, 4]], &out_dir, "doc").unwrap();
        assert_eq!(written, ["doc-1.pdf", "doc-2.pdf", "doc-3.pdf"].map(|n| out_dir.join(n)));
        assert_eq!(widths(&written[0]), [100, 101]);
        assert_eq!(widths(&written[1]), [102]);
        assert_eq!(widths(&written[2]), [103, 104]);
    }

    #[test]
    fn split_pads_numbers_to_the_part_count() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 10));
        let parts: Vec<Vec<u32>> = (0..10).map(|p| vec![p]).collect();
        let written = split(&a, &parts, dir.path(), "doc").unwrap();
        assert_eq!(written[0], dir.path().join("doc-01.pdf"));
        assert_eq!(written[9], dir.path().join("doc-10.pdf"));
    }

    #[test]
    fn split_with_a_bad_part_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let a = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out_dir = dir.path().join("parts");
        fs::create_dir(&out_dir).unwrap();
        let r = split(&a, &[vec![0], vec![7]], &out_dir, "doc");
        assert!(matches!(r, Err(Error::NoSuchPage { page: 7, .. })), "{r:?}");
        assert_eq!(fs::read_dir(&out_dir).unwrap().count(), 0);
    }
}
