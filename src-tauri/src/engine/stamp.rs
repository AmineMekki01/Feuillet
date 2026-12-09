//! Stamping text onto every page: a watermark or page numbers.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{inherited, open, Source};
use qpdf::{QPdf, QPdfArray, QPdfDictionary, QPdfObject, QPdfObjectLike, QPdfObjectType, QPdfScalar};
use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind")]
pub enum Stamp {
    /// Light grey text across the page, corner to corner.
    Watermark { text: String },
    /// A number on every page. `first` is the number the first page gets.
    PageNumbers { position: Position, format: NumberFormat, first: u32 },
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum Position {
    BottomCenter,
    BottomRight,
    BottomLeft,
    TopCenter,
    TopRight,
    TopLeft,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum NumberFormat {
    /// `3`
    Number,
    /// `3 / 10`
    NumberOfTotal,
    /// `Page 3 of 10`
    PageOfTotal,
}

const REFUSED: &str = "Only Latin letters, digits and common punctuation can be stamped";

/// Text as bytes for the built-in fonts (WinAnsi encoding: ASCII, Latin-1, and a few
/// typographic characters).
// ponytail: built-in Helvetica only, so no Arabic, CJK, Cyrillic or emoji. Embed a
// Unicode font when stamping in those scripts is asked for.
pub(super) fn win_ansi(text: &str) -> Result<Vec<u8>> {
    text.chars().map(win_ansi_char).collect::<Option<Vec<u8>>>().ok_or_else(|| Error::Other(REFUSED.into()))
}

/// One character as its WinAnsi byte, or None if the built-in fonts cannot show it.
pub(super) fn win_ansi_char(c: char) -> Option<u8> {
    match c {
        ' '..='~' | '\u{A0}'..='\u{FF}' => Some(c as u8),
        _ => "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ"
            .chars()
            .zip([
                0x80u8, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8E, 0x91, 0x92, 0x93, 0x94,
                0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0x9B, 0x9C, 0x9E, 0x9F,
            ])
            .find_map(|(known, byte)| (known == c).then_some(byte)),
    }
}

/// Helvetica advance widths for ASCII 32 to 126, in thousandths of the font size.
#[rustfmt::skip]
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Width of `text` (already WinAnsi-encoded) in points when set in Helvetica at `size`.
// ponytail: accented and typographic characters are counted as 556 (the width of most
// lowercase letters), so centring is a point or two off for text full of capitals with
// accents. Add the upper half of the width table if that shows.
pub(super) fn text_width(text: &[u8], size: f64) -> f64 {
    let units: u32 = text.iter().map(|&b| u32::from(*HELVETICA.get(usize::from(b).wrapping_sub(32)).unwrap_or(&556))).sum();
    f64::from(units) * size / 1000.0
}

const NUMBER_SIZE: f64 = 10.0;
const MARGIN: f64 = 28.0;
/// Height of Helvetica's capitals and digits, as a share of the font size.
const CAP_HEIGHT: f64 = 0.72;

/// The page as the reader sees it: the matrix that maps "viewer points" (origin at the
/// bottom-left of the displayed page) into the page's own coordinates, and the displayed
/// width and height. Accounts for /Rotate and for page boxes that do not start at 0,0.
pub(super) fn view(page: &QPdfDictionary) -> Result<([f64; 6], f64, f64)> {
    let [x0, y0, x1, y1] = bounds(page)?;
    let (w, h) = (x1 - x0, y1 - y0);
    Ok(match turn(page) {
        90 => ([0.0, 1.0, -1.0, 0.0, x0 + w, y0], h, w),
        180 => ([-1.0, 0.0, 0.0, -1.0, x0 + w, y0 + h], w, h),
        270 => ([0.0, -1.0, 1.0, 0.0, x0, y0 + h], h, w),
        _ => ([1.0, 0.0, 0.0, 1.0, x0, y0], w, h),
    })
}

/// The part of the page that is shown, in the page's own coordinates: left, bottom, right, top.
pub(super) fn bounds(page: &QPdfDictionary) -> Result<[f64; 4]> {
    let bounds = inherited(page, "/CropBox")
        .or_else(|| inherited(page, "/MediaBox"))
        .filter(|b| b.get_type() == QPdfObjectType::Array)
        .map(QPdfArray::from)
        .filter(|b| b.len() == 4)
        .ok_or_else(|| Error::Other("A page has no size".into()))?;
    let at = |i| bounds.get(i).map_or(0.0, |v| QPdfScalar::from(v).as_f64());
    Ok([at(0).min(at(2)), at(1).min(at(3)), at(0).max(at(2)), at(1).max(at(3))])
}

/// How far the page is turned for display, clockwise: 0, 90, 180 or 270.
pub(super) fn turn(page: &QPdfDictionary) -> i64 {
    inherited(page, "/Rotate").map_or(0, |r| QPdfScalar::from(r).as_i64().rem_euclid(360))
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// Drawing commands for `text` at a page-number position, in viewer points.
fn number_ops(text: &[u8], position: Position, vw: f64, vh: f64) -> String {
    let width = text_width(text, NUMBER_SIZE);
    let x = match position {
        Position::BottomLeft | Position::TopLeft => MARGIN,
        Position::BottomCenter | Position::TopCenter => (vw - width) / 2.0,
        Position::BottomRight | Position::TopRight => vw - MARGIN - width,
    };
    let y = match position {
        Position::BottomLeft | Position::BottomCenter | Position::BottomRight => MARGIN,
        Position::TopLeft | Position::TopCenter | Position::TopRight => vh - MARGIN - NUMBER_SIZE * CAP_HEIGHT,
    };
    format!("BT /{FONT} {NUMBER_SIZE} Tf 0 g {x:.2} {y:.2} Td <{}> Tj ET", hex(text))
}

/// Drawing commands for a watermark: centred, along the bottom-left to top-right diagonal.
fn watermark_ops(text: &[u8], vw: f64, vh: f64) -> String {
    let diagonal = vw.hypot(vh);
    let size = (0.7 * diagonal / text_width(text, 1.0).max(0.001)).clamp(20.0, 200.0);
    let width = text_width(text, size);
    let (sin, cos) = vh.atan2(vw).sin_cos();
    // Start so that the middle of the text, at half its height, lands on the page centre.
    let half_height = size * CAP_HEIGHT / 2.0;
    let x = vw / 2.0 - cos * width / 2.0 + sin * half_height;
    let y = vh / 2.0 - sin * width / 2.0 - cos * half_height;
    format!(
        "/{OPACITY} gs BT /{FONT} {size:.2} Tf 0.5 g {cos:.5} {sin:.5} {:.5} {cos:.5} {x:.2} {y:.2} Tm <{}> Tj ET",
        -sin,
        hex(text)
    )
}

// Resource names we add to pages; prefixed so they cannot collide with the document's own.
pub(super) const FONT: &str = "FeuilletStampF";
const OPACITY: &str = "FeuilletStampG";

/// `parent[key]` as a dictionary, created if missing.
fn child(pdf: &QPdf, parent: &QPdfDictionary, key: &str) -> QPdfDictionary {
    match parent.get(key).filter(|v| v.get_type() == QPdfObjectType::Dictionary) {
        Some(existing) => QPdfDictionary::from(existing),
        None => {
            let made = pdf.new_dictionary();
            parent.set(key, &made);
            made
        }
    }
}

/// The built-in Helvetica font as an object pages can refer to.
pub(super) fn helvetica(pdf: &QPdf) -> Result<QPdfObject> {
    Ok(pdf
        .parse_object("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")?
        .into_indirect())
}

/// Adds drawing commands `ops` (written in viewer points, see `view`) on top of a page.
/// `resources` are (category, name, object) entries the commands refer to.
pub(super) fn draw_over(
    pdf: &QPdf,
    page: &QPdfDictionary,
    matrix: [f64; 6],
    ops: &str,
    resources: &[(&str, &str, &QPdfObject)],
) {
    // Resources may be inherited or shared between pages; adding our own names to a
    // shared dictionary is harmless.
    let page_resources = match inherited(page, "/Resources").filter(|r| r.get_type() == QPdfObjectType::Dictionary) {
        Some(existing) => QPdfDictionary::from(existing),
        None => pdf.new_dictionary(),
    };
    page.set("/Resources", &page_resources);
    for (category, name, object) in resources {
        child(pdf, &page_resources, category).set(&format!("/{name}"), *object);
    }

    // Fence the page's own content inside q ... Q so whatever graphics state it leaves
    // behind (a scale, a clip, a colour) cannot affect what is drawn after it.
    let content = pdf.new_array();
    content.push(pdf.new_stream("q\n"));
    match page.get("/Contents") {
        Some(parts) if parts.get_type() == QPdfObjectType::Array => {
            QPdfArray::from(parts).iter().for_each(|part| content.push(part))
        }
        Some(single) => content.push(single),
        None => {}
    }
    let [a, b, c, d, e, f] = matrix;
    content.push(pdf.new_stream(format!("\nQ\nq {a} {b} {c} {d} {e:.3} {f:.3} cm {ops} Q\n")));
    page.set("/Contents", content);
}

/// Writes a copy of `src` with `stamp` drawn on every page.
pub fn stamp(src: &Source, stamp: &Stamp, out: &Path) -> Result<()> {
    let watermark = match stamp {
        Stamp::Watermark { text } if text.trim().is_empty() => {
            return Err(Error::Other("Type the watermark text".into()));
        }
        Stamp::Watermark { text } => Some(win_ansi(text.trim())?),
        Stamp::PageNumbers { .. } => None,
    };
    let pdf = open(src)?;
    let font = helvetica(&pdf)?;
    let opacity = pdf.parse_object("<< /Type /ExtGState /ca 0.25 >>")?.into_indirect();

    let pages = pdf.get_pages()?;
    let count = pages.len() as u64;
    for (index, page) in pages.iter().enumerate() {
        let (matrix, vw, vh) = view(page)?;
        let ops = match (stamp, &watermark) {
            (Stamp::PageNumbers { position, format, first }, _) => {
                let number = u64::from(*first) + index as u64;
                let total = u64::from(*first) + count - 1;
                let text = match format {
                    NumberFormat::Number => number.to_string(),
                    NumberFormat::NumberOfTotal => format!("{number} / {total}"),
                    NumberFormat::PageOfTotal => format!("Page {number} of {total}"),
                };
                number_ops(text.as_bytes(), *position, vw, vh)
            }
            (_, Some(text)) => watermark_ops(text, vw, vh),
            (Stamp::Watermark { .. }, None) => unreachable!("watermark text is encoded above"),
        };

        draw_over(&pdf, page, matrix, &ops, &[("/Font", FONT, &font), ("/ExtGState", OPACITY, &opacity)]);
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::testutil::*;
    use qpdf::{QPdf, QPdfDictionary, QPdfObjectLike};
    use std::ops::Range;

    fn numbers(position: Position) -> Stamp {
        Stamp::PageNumbers { position, format: NumberFormat::Number, first: 1 }
    }

    /// Stamps `src` and returns page `page` drawn at 1 pixel per point.
    fn stamped(src: &Source, stamp_: &Stamp, page: u32) -> image::RgbaImage {
        let out = src.path.with_file_name("stamped.pdf");
        stamp(src, stamp_, &out).unwrap();
        test_renderer().page_at_dpi(&Source::plain(out), page, 72).unwrap()
    }

    /// How many pixels in the box are darker than `below` (0 to 255).
    fn ink(img: &image::RgbaImage, xs: Range<u32>, ys: Range<u32>, below: u8) -> usize {
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| img.get_pixel(x, y).0[..3].iter().all(|&c| c < below))
            .count()
    }

    /// A one-page PDF with the given page dictionary and content stream.
    fn one_page(dir: &Path, name: &str, page: &str, content: &str) -> Source {
        let pdf = QPdf::empty();
        let page = QPdfDictionary::from(pdf.parse_object(page).unwrap().into_indirect());
        page.set("/Contents", pdf.new_stream(content));
        pdf.add_page(&page, false).unwrap();
        let path = dir.join(name);
        pdf.writer().write(&path).unwrap();
        Source::plain(path)
    }

    #[test]
    fn helvetica_widths() {
        assert!((text_width(b"000", 10.0) - 16.68).abs() < 1e-9);
        assert!((text_width(b"i", 10.0) - 2.22).abs() < 1e-9);
        assert!((text_width(b"Page 1 of 10", 10.0) - 56.71).abs() < 1e-9);
        assert_eq!(text_width(b"", 10.0), 0.0);
    }

    #[test]
    fn page_number_text_follows_the_format() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 3));
        let out = dir.path().join("out.pdf");
        for (format, first, expected) in [
            (NumberFormat::Number, 1, "2"),
            (NumberFormat::NumberOfTotal, 1, "2 / 3"),
            (NumberFormat::PageOfTotal, 1, "Page 2 of 3"),
            (NumberFormat::Number, 5, "6"),
            (NumberFormat::PageOfTotal, 5, "Page 6 of 7"),
        ] {
            stamp(&src, &Stamp::PageNumbers { position: Position::BottomCenter, format, first }, &out).unwrap();
            assert_eq!(test_renderer().page_text(&Source::plain(&out), 1).trim(), expected);
        }
        assert_eq!(describe(&out, None), describe(&src.path, None), "pages themselves are unchanged");
    }

    #[test]
    fn page_number_sits_where_asked() {
        // Page 0 of the fixture is 100 x 200 pt. Numbers are 10 pt, 28 pt from the edges.
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let bottom = 160..176;
        let top = 26..40;
        for (position, xs, ys) in [
            (Position::BottomCenter, 44..56, bottom.clone()),
            (Position::BottomLeft, 26..36, bottom.clone()),
            (Position::BottomRight, 64..74, bottom.clone()),
            (Position::TopCenter, 44..56, top.clone()),
            (Position::TopLeft, 26..36, top.clone()),
            (Position::TopRight, 64..74, top.clone()),
        ] {
            let img = stamped(&src, &numbers(position), 0);
            let inside = ink(&img, xs.clone(), ys.clone(), 128);
            assert!(inside > 0, "{position:?}: nothing drawn in {xs:?} x {ys:?}");
            assert_eq!(ink(&img, 0..100, 0..200, 128), inside, "{position:?}: ink outside its box");
        }
    }

    #[test]
    fn rotated_page_gets_its_number_at_the_bottom_as_displayed() {
        // 300 x 400 pt turned a quarter: the reader sees 400 x 300.
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_inherited(dir.path(), "a.pdf"));
        let img = stamped(&src, &numbers(Position::BottomCenter), 0);
        assert_eq!((img.width(), img.height()), (400, 300));
        let inside = ink(&img, 194..206, 260..276, 128);
        assert!(inside > 0);
        assert_eq!(ink(&img, 0..400, 0..300, 128), inside);
    }

    #[test]
    fn every_rotation_keeps_the_number_upright_at_bottom_right() {
        let dir = tempfile::tempdir().unwrap();
        for rotate in [0, 90, 180, 270] {
            let src = one_page(dir.path(), "r.pdf", &format!("<< /Type /Page /MediaBox [0 0 100 200] /Rotate {rotate} >>"), "");
            let img = stamped(&src, &numbers(Position::BottomRight), 0);
            let (w, h) = (img.width(), img.height());
            let inside = ink(&img, w - 36..w - 26, h - 40..h - 24, 128);
            assert!(inside > 0, "rotate {rotate}");
            assert_eq!(ink(&img, 0..w, 0..h, 128), inside, "rotate {rotate}");
        }
    }

    #[test]
    fn page_box_that_does_not_start_at_zero() {
        let dir = tempfile::tempdir().unwrap();
        let src = one_page(dir.path(), "o.pdf", "<< /Type /Page /MediaBox [0 0 500 500] /CropBox [150 100 250 300] >>", "");
        let img = stamped(&src, &numbers(Position::BottomCenter), 0);
        assert_eq!((img.width(), img.height()), (100, 200));
        let inside = ink(&img, 44..56, 160..176, 128);
        assert!(inside > 0);
        assert_eq!(ink(&img, 0..100, 0..200, 128), inside);
    }

    #[test]
    fn content_that_leaves_a_scale_behind_does_not_move_the_stamp() {
        let dir = tempfile::tempdir().unwrap();
        // No q/Q around it: everything drawn afterwards would be half size and shifted.
        let src = one_page(dir.path(), "s.pdf", "<< /Type /Page /MediaBox [0 0 100 200] >>", "0.5 0 0 0.5 30 30 cm");
        let img = stamped(&src, &numbers(Position::BottomCenter), 0);
        let inside = ink(&img, 44..56, 160..176, 128);
        assert!(inside > 0);
        assert_eq!(ink(&img, 0..100, 0..200, 128), inside);
    }

    #[test]
    fn existing_content_is_kept_including_split_content_streams() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let page = QPdfDictionary::from(pdf.parse_object("<< /Type /Page /MediaBox [0 0 100 200] >>").unwrap().into_indirect());
        let parts = pdf.new_array();
        parts.push(pdf.new_stream("1 0 0 rg 0 100 50 100 re f"));
        parts.push(pdf.new_stream("0 0 1 rg 50 100 50 100 re f"));
        page.set("/Contents", parts);
        pdf.add_page(&page, false).unwrap();
        let path = dir.path().join("two.pdf");
        pdf.writer().write(&path).unwrap();
        let img = stamped(&Source::plain(path), &numbers(Position::BottomCenter), 0);
        assert_eq!(img.get_pixel(25, 50).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(75, 50).0, [0, 0, 255, 255]);
        assert!(ink(&img, 44..56, 160..176, 128) > 0);
    }

    #[test]
    fn images_on_the_page_still_draw() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_with_jpeg(dir.path(), "a.pdf", 300, 300));
        let p = stamped(&src, &numbers(Position::BottomCenter), 0).get_pixel(100, 60).0;
        assert!(p[0] < 230 && p[1] < 230 && p[2] < 230, "{p:?}");
    }

    #[test]
    fn watermark_is_light_centred_and_readable() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let stamp_ = Stamp::Watermark { text: "DRAFT".into() };
        let img = stamped(&src, &stamp_, 1);
        assert!(ink(&img, 30..70, 60..140, 250) > 50, "nothing in the middle of the page");
        assert_eq!(ink(&img, 0..101, 0..200, 150), 0, "a watermark must stay light");
        for (xs, ys) in [(0..12, 0..12), (89..101, 0..12)] {
            assert_eq!(ink(&img, xs, ys, 250), 0, "top corners off the diagonal stay clear");
        }
        // Runs from bottom-left up to top-right.
        assert!(ink(&img, 0..50, 100..200, 250) > 0 && ink(&img, 50..101, 0..100, 250) > 0);
        let out = dir.path().join("stamped.pdf");
        assert_eq!(test_renderer().page_text(&Source::plain(out), 0).trim(), "DRAFT");
    }

    #[test]
    fn accents_and_typographic_punctuation_are_supported() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        stamp(&src, &Stamp::Watermark { text: "Confidentiel – été 2026 €".into() }, &out).unwrap();
        assert_eq!(test_renderer().page_text(&Source::plain(&out), 0).trim(), "Confidentiel – été 2026 €");
    }

    #[test]
    fn text_outside_the_built_in_font_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        for text in ["مرحبا", "機密", "ok \u{1F600}"] {
            let r = stamp(&src, &Stamp::Watermark { text: text.into() }, &out);
            assert!(
                matches!(&r, Err(Error::Other(m)) if m == "Only Latin letters, digits and common punctuation can be stamped"),
                "{text}: {r:?}"
            );
        }
        assert!(!out.exists());
    }

    #[test]
    fn empty_watermark_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let out = dir.path().join("out.pdf");
        let r = stamp(&src, &Stamp::Watermark { text: "  ".into() }, &out);
        assert!(matches!(&r, Err(Error::Other(m)) if m == "Type the watermark text"), "{r:?}");
        assert!(!out.exists());
    }

    #[test]
    fn stamping_twice_works() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let once = dir.path().join("once.pdf");
        let twice = dir.path().join("twice.pdf");
        stamp(&src, &Stamp::Watermark { text: "DRAFT".into() }, &once).unwrap();
        stamp(&Source::plain(&once), &numbers(Position::BottomCenter), &twice).unwrap();
        let text = test_renderer().page_text(&Source::plain(&twice), 0);
        assert!(text.contains("DRAFT") && text.contains('1'), "{text:?}");
    }

    #[test]
    fn encrypted_input_needs_password_and_input_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let locked = Source::plain(fixture_encrypted(dir.path(), "l.pdf", 1, "s3cret"));
        let r = stamp(&locked, &numbers(Position::BottomCenter), &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::NeedsPassword(_))), "{r:?}");
        let plain = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let r = stamp(&plain, &numbers(Position::BottomCenter), &plain.path);
        assert!(matches!(r, Err(Error::OutputIsInput(_))), "{r:?}");
    }
}
