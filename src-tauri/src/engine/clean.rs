//! Removing what a PDF carries besides its pages: who wrote it and with what, bookmarks,
//! attached files, comments.
use super::compress::{dictionary, for_each_xobject, name};
use super::error::Result;
use super::output::write_atomic;
use super::source::{open, Source};
use qpdf::{QPdf, QPdfArray, QPdfObjectLike, QPdfObjectType, StreamDecodeLevel};
use serde::Deserialize;
use std::path::Path;

/// What to take out.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct What {
    /// Title, author, software, dates, page previews, and the camera and place stored in photos.
    pub details: bool,
    pub bookmarks: bool,
    /// Attached files and scripts.
    pub attachments: bool,
    /// Notes and highlights. Stamps, drawings and typed text stay, without their author.
    pub comments: bool,
}

/// Writes a copy of `src` without the chosen things. The file is written from scratch,
/// so earlier saved versions inside the original are not carried over either.
// ponytail: hidden layers, text in white or outside the page, and data private to fonts
// or to comment appearances are not looked at. Each would need its own pass.
pub fn clean(src: &Source, what: What, out: &Path) -> Result<()> {
    let pdf = open(src)?;
    if what.details {
        strip_details(&pdf)?;
    }
    if let Some(root) = pdf.get_root() {
        if what.bookmarks {
            root.remove("/Outlines");
            if name(&root, "/PageMode").as_deref() == Some("/UseOutlines") {
                root.remove("/PageMode");
            }
        }
        if what.attachments {
            if let Some(names) = root.get("/Names").and_then(dictionary) {
                names.remove("/EmbeddedFiles");
                names.remove("/JavaScript");
                if names.keys().is_empty() {
                    root.remove("/Names");
                }
            }
            root.remove("/Collection");
            root.remove("/AA");
            let script = |action| name(&action, "/S").as_deref() == Some("/JavaScript");
            if root.get("/OpenAction").and_then(dictionary).is_some_and(script) {
                root.remove("/OpenAction");
            }
        }
    }
    if what.attachments || what.comments {
        strip_annotations(&pdf, what)?;
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

/// Removes the document's description and what programs left behind for themselves.
pub fn strip_details(pdf: &QPdf) -> Result<()> {
    const PRIVATE: [&str; 4] = ["/Metadata", "/PieceInfo", "/LastModified", "/Thumb"];
    if let Some(trailer) = pdf.get_trailer() {
        trailer.remove("/Info");
    }
    if let Some(root) = pdf.get_root() {
        PRIVATE.iter().for_each(|key| root.remove(key));
    }
    for page in pdf.get_pages()? {
        PRIVATE.iter().for_each(|key| page.remove(key));
    }
    for_each_xobject(pdf, &mut |stream, image| {
        let dict = stream.get_dictionary();
        PRIVATE.iter().for_each(|key| dict.remove(key));
        // The filter is a name, or a list holding that one name.
        let filter = dict.get("/Filter").map(|f| match f.get_type() {
            QPdfObjectType::Array if QPdfArray::from(f.clone()).len() == 1 => QPdfArray::from(f).get(0).unwrap(),
            _ => f,
        });
        let jpeg = filter.is_some_and(|f| f.get_type() == QPdfObjectType::Name && f.as_name() == "/DCTDecode");
        if image && jpeg {
            let bare = stream.get_data(StreamDecodeLevel::None).ok().and_then(|data| without_extras(&data));
            if let Some(bare) = bare {
                // Options written as a one-item list go with a filter written the same way.
                let params = dict.get("/DecodeParms").filter(|p| p.get_type() == QPdfObjectType::Dictionary);
                stream.replace_data(bare, pdf.new_name("/DCTDecode"), params.unwrap_or_else(|| pdf.new_null()));
            }
        }
    })
}

/// Sticky notes and marks on the text: they say something about the page without being part of it.
const NOTES: [&str; 9] =
    ["/Text", "/Popup", "/Highlight", "/Underline", "/Squiggly", "/StrikeOut", "/Caret", "/Sound", "/Redact"];

fn strip_annotations(pdf: &QPdf, what: What) -> Result<()> {
    for page in pdf.get_pages()? {
        let Some(all) = page.get("/Annots").filter(|a| a.get_type() == QPdfObjectType::Array) else { continue };
        let kept = pdf.new_array();
        for annotation in QPdfArray::from(all).iter() {
            let dict = dictionary(annotation.clone());
            let kind = dict.as_ref().and_then(|d| name(d, "/Subtype")).unwrap_or_default();
            if (what.attachments && kind == "/FileAttachment") || (what.comments && NOTES.contains(&kind.as_str())) {
                continue;
            }
            // Links and form fields are part of the document. Anything else that stays
            // (a stamp, a drawing, typed text) loses who made it and when.
            if let Some(dict) = dict.filter(|_| what.comments && kind != "/Link" && kind != "/Widget") {
                for key in ["/T", "/M", "/CreationDate", "/Popup", "/RC"] {
                    dict.remove(key);
                }
                // Typed text is drawn from its contents; elsewhere it is a comment.
                if kind != "/FreeText" {
                    dict.remove("/Contents");
                }
            }
            kept.push(annotation);
        }
        if kept.is_empty() {
            page.remove("/Annots");
        } else {
            page.set("/Annots", kept);
        }
    }
    Ok(())
}

/// A JPEG without its camera details (Exif, which can hold the place the photo was
/// taken), editor data and comments. None if there is nothing to remove or the data
/// is not a JPEG we can walk. The picture itself is not touched.
fn without_extras(jpeg: &[u8]) -> Option<Vec<u8>> {
    let mut out = jpeg.get(..2).filter(|soi| *soi == [0xFF, 0xD8])?.to_vec();
    let mut at = 2;
    loop {
        let marker = *jpeg.get(at..at + 2).filter(|m| m[0] == 0xFF)?.last()?;
        // Start of the picture data: the rest is copied as it is.
        if marker == 0xDA {
            out.extend(&jpeg[at..]);
            break;
        }
        let end = at + 2 + usize::from(u16::from_be_bytes(jpeg.get(at + 2..at + 4)?.try_into().ok()?));
        let segment = jpeg.get(at..end)?;
        // APP1 = Exif and XMP, APP13 = Photoshop and IPTC, COM = comment. Colour profiles
        // (APP2) and the Adobe colour marker (APP14) are needed to show the picture right.
        if ![0xE1, 0xED, 0xFE].contains(&marker) {
            out.extend(segment);
        }
        at = end;
    }
    (out.len() < jpeg.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::*;
    use qpdf::{ObjectStreamMode, QPdfDictionary, StreamDataMode};
    use std::path::PathBuf;

    const ALL: What = What { details: true, bookmarks: true, attachments: true, comments: true };

    /// One page carrying a bit of everything, with "Jean Dupont" hidden in each place.
    fn loaded(dir: &Path) -> PathBuf {
        let pdf = QPdf::empty();
        let jpeg = std::fs::read(fixture_jpeg_exif(dir, "photo.jpg", 6)).unwrap();
        let image = jpeg_xobject(&pdf, &jpeg, 40, 20, "/DeviceRGB");
        image.get_dictionary().set("/Metadata", pdf.new_stream("<x>Jean Dupont</x>"));
        add_page_showing(&pdf, &[&image]);
        let object = |text: &str| pdf.parse_object(text).unwrap().into_indirect();
        pdf.get_trailer().unwrap().set("/Info", object("<< /Author (Jean Dupont) /Producer (Word) >>"));
        let root = pdf.get_root().unwrap();
        root.set("/Metadata", pdf.new_stream("<rdf>Jean Dupont</rdf>"));
        root.set("/Outlines", object("<< /Type /Outlines /Count 1 /First << /Title (Jean Dupont) >> >>"));
        root.set("/PageMode", pdf.new_name("/UseOutlines"));
        root.set("/OpenAction", object("<< /S /JavaScript /JS (app.alert\\('Jean Dupont'\\)) >>"));
        root.set(
            "/Names",
            object("<< /EmbeddedFiles << /Names [(Jean Dupont.xlsx) << /Type /Filespec >>] >> /Dests << >> >>"),
        );
        let page = pdf.get_page(0).unwrap();
        page.set("/PieceInfo", object("<< /Editor (Jean Dupont) >>"));
        page.set(
            "/Annots",
            pdf.parse_object(
                "[<< /Subtype /Text /T (Jean Dupont) /Contents (Jean Dupont: check this) >>
                  << /Subtype /Link /Rect [0 0 10 10] /A << /S /URI /URI (https://example.org) >> >>
                  << /Subtype /Stamp /T (Jean Dupont) /Contents (Jean Dupont) /Rect [0 0 10 10] >>
                  << /Subtype /FileAttachment /FS << /F (Jean Dupont.txt) >> >>]",
            )
            .unwrap(),
        );
        let path = dir.join("loaded.pdf");
        pdf.writer().write(&path).unwrap();
        path
    }

    /// The whole file with nothing packed, so a text search sees everything in it.
    fn unpacked(path: &Path) -> Vec<u8> {
        let pdf = open(&Source::plain(path)).unwrap();
        let mut writer = pdf.writer();
        writer.stream_data_mode(StreamDataMode::Uncompress).object_stream_mode(ObjectStreamMode::Disable);
        writer.write_to_memory().unwrap()
    }

    fn mentions(bytes: &[u8], text: &str) -> bool {
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    }

    fn kinds(page: &QPdfDictionary) -> Vec<String> {
        let Some(annots) = page.get("/Annots") else { return vec![] };
        QPdfArray::from(annots).iter().map(|a| name(&QPdfDictionary::from(a), "/Subtype").unwrap()).collect()
    }

    #[test]
    fn everything_hidden_is_gone_and_the_page_stays() {
        let dir = tempfile::tempdir().unwrap();
        let src = loaded(dir.path());
        assert!(mentions(&unpacked(&src), "Jean Dupont") && mentions(&unpacked(&src), "Exif"));
        let out = dir.path().join("out.pdf");
        clean(&Source::plain(&src), ALL, &out).unwrap();

        let bytes = unpacked(&out);
        assert!(!mentions(&bytes, "Jean Dupont"), "the name is still in the file");
        assert!(!mentions(&bytes, "Exif"), "the photo still has its camera details");
        let pdf = open(&Source::plain(&out)).unwrap();
        assert!(!pdf.get_trailer().unwrap().has("/Info"));
        let root = pdf.get_root().unwrap();
        for key in ["/Metadata", "/Outlines", "/PageMode", "/OpenAction"] {
            assert!(!root.has(key), "{key} is still there");
        }
        let names = QPdfDictionary::from(root.get("/Names").unwrap());
        assert!(names.has("/Dests") && !names.has("/EmbeddedFiles"));
        assert_eq!(kinds(&pdf.get_page(0).unwrap()), ["/Link", "/Stamp"]);
        // The page and its picture are as they were.
        assert_eq!(crate::engine::render::test_renderer().info(&Source::plain(&out)).unwrap().pages.len(), 1);
        let mut pictures = 0;
        for_each_xobject(&pdf, &mut |stream, _| {
            let jpeg = stream.get_data(StreamDecodeLevel::None).unwrap();
            assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 40);
            pictures += 1;
        })
        .unwrap();
        assert_eq!(pictures, 1);
    }

    #[test]
    fn only_what_was_asked_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let src = loaded(dir.path());
        let out = dir.path().join("out.pdf");
        let what = What { details: false, bookmarks: true, attachments: false, comments: false };
        clean(&Source::plain(&src), what, &out).unwrap();
        let pdf = open(&Source::plain(&out)).unwrap();
        let root = pdf.get_root().unwrap();
        assert!(!root.has("/Outlines"));
        assert!(pdf.get_trailer().unwrap().has("/Info") && root.has("/Metadata") && root.has("/OpenAction"));
        assert!(QPdfDictionary::from(root.get("/Names").unwrap()).has("/EmbeddedFiles"));
        assert_eq!(kinds(&pdf.get_page(0).unwrap()), ["/Text", "/Link", "/Stamp", "/FileAttachment"]);
        assert!(mentions(&unpacked(&out), "Exif"));
    }

    #[test]
    fn a_page_left_without_comments_has_no_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let page = pdf.parse_object("<< /Type /Page /MediaBox [0 0 100 200] /Annots [<< /Subtype /Highlight >>] >>");
        pdf.add_page(&page.unwrap().into_indirect(), false).unwrap();
        let src = dir.path().join("a.pdf");
        pdf.writer().write(&src).unwrap();
        let out = dir.path().join("out.pdf");
        clean(&Source::plain(&src), ALL, &out).unwrap();
        assert!(!open(&Source::plain(&out)).unwrap().get_page(0).unwrap().has("/Annots"));
    }

    #[test]
    fn a_jpeg_keeps_its_picture_and_colour_data() {
        let dir = tempfile::tempdir().unwrap();
        let jpeg = std::fs::read(fixture_jpeg_exif(dir.path(), "a.jpg", 6)).unwrap();
        let bare = without_extras(&jpeg).unwrap();
        assert!(!mentions(&bare, "Exif") && bare.len() < jpeg.len());
        assert_eq!(image::load_from_memory(&bare).unwrap().to_rgb8(), image::load_from_memory(&jpeg).unwrap().to_rgb8());
        // Nothing left to remove, and data that is not a JPEG, are both left alone.
        assert!(without_extras(&bare).is_none());
        assert!(without_extras(b"not a jpeg").is_none());
        assert!(without_extras(&jpeg[..10]).is_none());
    }

    #[test]
    fn the_original_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let src = loaded(dir.path());
        assert!(clean(&Source::plain(&src), ALL, &src).is_err());
        assert!(mentions(&unpacked(&src), "Jean Dupont"));
    }
}
