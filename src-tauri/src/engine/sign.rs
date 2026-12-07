//! Placing a picture of a signature on pages.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{inherited, open, Source};
use super::stamp::{draw_over, helvetica, hex, view, win_ansi, FONT};
use image::RgbaImage;
use qpdf::{QPdfDictionary, QPdfObject, QPdfObjectLike, QPdfObjectType, QPdfStream};
use std::collections::HashSet;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Where one copy of the signature goes: a page (0-based) and a box on it as the reader
/// sees the page, in fractions of its width and height from the top-left corner.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Placement {
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What a mark is.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum MarkKind {
    /// `text`, in black. Line breaks start new lines.
    Text,
    /// A tick, as put in a box on a form.
    Check,
    Cross,
}

/// Something written on a page, placed as the reader sees the page.
#[derive(Clone, Debug, Deserialize)]
pub struct Mark {
    pub page: u32,
    pub kind: MarkKind,
    /// In fractions of the page from its top-left corner. For text, where the first line
    /// starts, on the line the letters sit on. For a tick or cross, the top-left corner
    /// of its square.
    pub x: f64,
    pub y: f64,
    /// Letter size, or the side of a tick or cross, in points.
    pub size: f64,
    #[serde(default)]
    pub text: String,
}

/// Lines of text are this far apart, in letter sizes. The window shows them the same.
const LINE_HEIGHT: f64 = 1.2;

/// Writes a copy of `src` with `image` drawn at every placement. Transparent parts of
/// the image let the page show through.
pub fn place_image(src: &Source, image: &RgbaImage, placements: &[Placement], out: &Path) -> Result<()> {
    if placements.is_empty() {
        return Err(Error::Empty);
    }
    fill(src, Some((image, placements)), &[], out)
}

/// Writes a copy of `src` with the marks written on it and, if given, the signature
/// picture drawn at every placement.
// ponytail: text is drawn on the page. A PDF's own fillable fields are left empty; if a
// field paints its background it hides what is typed over it. Setting the fields' values
// is the upgrade when such forms matter.
pub fn fill(src: &Source, signature: Option<(&RgbaImage, &[Placement])>, marks: &[Mark], out: &Path) -> Result<()> {
    let (image, placements) = match signature {
        Some((image, placements)) if !placements.is_empty() => (Some(image), placements),
        _ => (None, &[][..]),
    };
    if placements.is_empty() && marks.is_empty() {
        return Err(Error::Empty);
    }
    if image.is_some_and(|i| i.width() == 0 || i.height() == 0) {
        return Err(Error::Other("The signature image is empty".into()));
    }
    if placements.iter().any(|p| ![p.x, p.y, p.w, p.h].iter().all(|v| v.is_finite()) || p.w <= 0.0 || p.h <= 0.0) {
        return Err(Error::Other("A signature has no size or position".into()));
    }
    if marks.iter().any(|m| ![m.x, m.y, m.size].iter().all(|v| v.is_finite()) || !(1.0..=500.0).contains(&m.size)) {
        return Err(Error::Other("A text has no size or position".into()));
    }
    let pdf = open(src)?;
    let pages = pdf.get_pages()?;
    let mut touched: Vec<u32> = placements.iter().map(|p| p.page).chain(marks.iter().map(|m| m.page)).collect();
    touched.sort_unstable();
    touched.dedup();
    if let Some(&page) = touched.iter().find(|&&p| p as usize >= pages.len()) {
        return Err(Error::NoSuchPage { path: src.path.clone(), page });
    }

    // The picture is stored once and drawn wherever it is placed. Its colours and its
    // transparency are two separate images in a PDF.
    let picture = image.map(|image| {
        let (width, height) = (image.width(), image.height());
        let describe = |stream: &QPdfStream, space: &str| {
            let dict = stream.get_dictionary();
            dict.set("/Type", pdf.new_name("/XObject"));
            dict.set("/Subtype", pdf.new_name("/Image"));
            dict.set("/Width", pdf.new_integer(width.into()));
            dict.set("/Height", pdf.new_integer(height.into()));
            dict.set("/BitsPerComponent", pdf.new_integer(8));
            dict.set("/ColorSpace", pdf.new_name(space));
        };
        let colours = pdf.new_stream(image.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]).collect::<Vec<u8>>());
        describe(&colours, "/DeviceRGB");
        if image.pixels().any(|p| p.0[3] < 255) {
            let transparency = pdf.new_stream(image.pixels().map(|p| p.0[3]).collect::<Vec<u8>>());
            describe(&transparency, "/DeviceGray");
            colours.get_dictionary().set("/SMask", &transparency);
        }
        QPdfObject::from(colours)
    });

    // A name no target page already uses, so signing a file that was signed before
    // adds a second signature instead of replacing the first one's picture.
    let taken: HashSet<String> = placements
        .iter()
        .filter_map(|p| inherited(&pages[p.page as usize], "/Resources"))
        .filter(|r| r.get_type() == QPdfObjectType::Dictionary)
        .filter_map(|r| QPdfDictionary::from(r).get("/XObject"))
        .filter(|x| x.get_type() == QPdfObjectType::Dictionary)
        .flat_map(|x| QPdfDictionary::from(x).keys())
        .collect();
    let name = (1u32..).map(|n| format!("FeuilletSign{n}")).find(|n| !taken.contains(&format!("/{n}"))).expect("ran out of names");
    let font = helvetica(&pdf)?;

    for index in touched {
        let page = &pages[index as usize];
        let (matrix, vw, vh) = view(page)?;
        let mut ops = String::new();
        for p in placements.iter().filter(|p| p.page == index) {
            // An image fills the unit square; this stretches it over its box.
            let (box_w, box_h) = (p.w * vw, p.h * vh);
            let (x, y) = (p.x * vw, vh - (p.y + p.h) * vh);
            ops += &format!("q {box_w:.3} 0 0 {box_h:.3} {x:.3} {y:.3} cm /{name} Do Q\n");
        }
        let mut writes = false;
        for m in marks.iter().filter(|m| m.page == index) {
            let (x, y, s) = (m.x * vw, vh - m.y * vh, m.size);
            // A pen stroke through points given in tenths of the mark's square.
            let stroke = |points: &[(f64, f64)]| {
                let path: String = points
                    .iter()
                    .enumerate()
                    .map(|(i, (px, py))| format!("{:.2} {:.2} {} ", x + px * s / 10.0, y - s + py * s / 10.0, if i == 0 { 'm' } else { 'l' }))
                    .collect();
                format!("q 0 G {:.2} w 1 J 1 j {path}S Q\n", s * 0.11)
            };
            match m.kind {
                MarkKind::Check => ops += &stroke(&[(1.2, 5.0), (4.0, 1.8), (8.8, 8.6)]),
                MarkKind::Cross => {
                    ops += &stroke(&[(1.6, 1.6), (8.4, 8.4)]);
                    ops += &stroke(&[(1.6, 8.4), (8.4, 1.6)]);
                }
                MarkKind::Text => {
                    for (row, line) in m.text.split('\n').enumerate() {
                        let line = win_ansi(line.trim_end_matches('\r'))?;
                        if !line.is_empty() {
                            let down = y - row as f64 * LINE_HEIGHT * s;
                            ops += &format!("BT /{FONT} {s:.2} Tf 0 g {x:.2} {down:.2} Td <{}> Tj ET\n", hex(&line));
                            writes = true;
                        }
                    }
                }
            }
        }
        let mut resources: Vec<(&str, &str, &QPdfObject)> = Vec::new();
        if let (Some(picture), true) = (&picture, placements.iter().any(|p| p.page == index)) {
            resources.push(("/XObject", &name, picture));
        }
        if writes {
            resources.push(("/Font", FONT, &font));
        }
        draw_over(&pdf, page, matrix, &ops, &resources);
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

/// Where a signature is asked for: a box next to every short label that says so
/// ("Signature", "Sign here"), sized for a picture `ratio` times as wide as it is tall.
/// `pages` is the document's text (see `Renderer::page_chars`) and `sizes` each page's
/// width and height as seen.
// ponytail: goes by the label's words and the empty space around it. It cannot see drawn
// lines or boxes, and knows these words in English and French only, so the result is a
// starting point the user moves or removes.
pub fn signature_spots(pages: &[Vec<(char, [f64; 4])>], sizes: &[(f64, f64)], ratio: f64) -> Vec<Placement> {
    let label = regex::Regex::new(r"(?i)\bsignatures?\b|\bsign here\b|\bsigner ici\b").expect("pattern");
    let mut spots: Vec<Placement> = Vec::new();
    for (page, (chars, &(page_w, page_h))) in pages.iter().zip(sizes).enumerate() {
        let text: String = chars.iter().map(|(c, _)| c).collect();
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let drawn = |b: &[f64; 4]| b[2] > b[0] || b[3] > b[1];
        // Is there any writing in this area?
        let busy = |x0: f64, y0: f64, x1: f64, y1: f64| {
            chars.iter().any(|(c, b)| !c.is_whitespace() && drawn(b) && b[0] < x1 && b[2] > x0 && b[1] < y1 && b[3] > y0)
        };
        for found in label.find_iter(&text) {
            let (from, to) = (starts.partition_point(|&s| s < found.start()), starts.partition_point(|&s| s < found.end()));
            let Some(first) = chars[from..to].iter().map(|(_, b)| b).find(|b| drawn(b)) else { continue };
            let (left, top, bottom) = (first[0], first[1], first[3]);
            let same_row = |b: &[f64; 4]| (b[1] + b[3]) / 2.0 > top && (b[1] + b[3]) / 2.0 < bottom;
            // A label starts its own run of words. In a sentence that mentions a
            // signature, or a heading like "3. Signature", something comes right before.
            let before = chars[..from].iter().rev().take_while(|(c, _)| *c != '\n').find(|(c, b)| !c.is_whitespace() && drawn(b));
            if before.is_some_and(|(_, b)| same_row(b) && left - b[2] < 0.03) {
                continue;
            }
            // The label runs on to the right as long as the words stay close together
            // ("Signature of the holder"). A long run is a sentence, not a label.
            let (mut right, mut letters) = (first[2], 0);
            for (_, b) in chars[from..].iter().take_while(|(c, _)| *c != '\n').filter(|(c, b)| !c.is_whitespace() && drawn(b)) {
                if b[0] - right > 0.03 || !same_row(b) {
                    break;
                }
                right = right.max(b[2]);
                letters += 1;
            }
            if letters > 45 {
                continue;
            }
            if spots.iter().any(|s| s.page == page as u32 && (s.y - top).abs() < 0.08 && (s.x - left).abs() < 0.5) {
                continue; // "Sign here" and "Signature" on the same row ask for one signature.
            }
            let height = |w: f64| w * page_w / (ratio.max(0.1) * page_h);
            // Letters' boxes are taller than the letters, so brushing one is fine.
            let free = |(x, y, w, h): (f64, f64, f64, f64)| !busy(x, y + 0.004, x + w, y + h - 0.004);
            // Under the label, or a little lower when small print sits under it. Failing
            // that, beside the label and across its line, made smaller to fit if need be.
            // Failing that too, under the label all the same.
            // A quarter of the page wide at most, and no taller than a signature line: a
            // signature that is nearly as tall as it is wide would otherwise cover the page.
            let w = 0.25_f64.min(ratio.max(0.1) * 0.06 * page_h / page_w).min(0.97 - left).max(0.04);
            let under = |lower: f64| (left, bottom + 0.006 + lower, w, height(w));
            let beside = |scale: f64| (right + 0.012, bottom - 0.75 * height(w * scale), w * scale, height(w * scale));
            let fits = |&(x, _, w, _): &(f64, f64, f64, f64)| x + w <= 0.97;
            // With no free room anywhere, small and on the line covers the least.
            let (x, y, w, h) = (0..7)
                .map(|step| under(f64::from(step) * 0.01))
                .chain([1.0, 0.75, 0.55, 0.4].map(beside).into_iter().filter(fits))
                .find(|&spot| free(spot))
                .unwrap_or_else(|| Some(beside(0.4)).filter(fits).unwrap_or(under(0.0)));
            spots.push(Placement { page: page as u32, x, y: y.min(1.0 - h).max(0.0), w, h });
        }
    }
    spots
}

/// Turns a photo or scan of a signature on paper into ink on a transparent background:
/// the paper disappears, the pen strokes stay. An image that already has transparency is
/// left as it is. The result is trimmed to the ink.
pub fn ink_from_photo(image: &image::DynamicImage) -> Result<RgbaImage> {
    let mut ink = image.to_rgba8();
    let already_transparent = image.color().has_alpha() && ink.pixels().any(|p| p.0[3] < 255);
    if !already_transparent {
        // Dark is ink, light is paper, and the greys in between fade out, which keeps the
        // soft edges of pen strokes and drops shadows and paper texture.
        const INK: f32 = 120.0;
        const PAPER: f32 = 215.0;
        for pixel in ink.pixels_mut() {
            let [r, g, b, _] = pixel.0;
            let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
            pixel.0[3] = (255.0 * (PAPER - light) / (PAPER - INK)).clamp(0.0, 255.0) as u8;
        }
    }
    // Trim to the ink.
    let marked = || ink.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 0);
    let left = marked().map(|(x, _, _)| x).min().ok_or_else(|| Error::Other("No signature found in this image".into()))?;
    let right = marked().map(|(x, _, _)| x).max().unwrap_or(left);
    let top = marked().map(|(_, y, _)| y).min().unwrap_or(0);
    let bottom = marked().map(|(_, y, _)| y).max().unwrap_or(top);
    Ok(image::imageops::crop_imm(&ink, left, top, right - left + 1, bottom - top + 1).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::testutil::*;
    use image::{DynamicImage, Rgba, RgbImage};
    use qpdf::QPdf;

    fn solid(rgba: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(40, 20, Rgba(rgba))
    }
    fn at(page: u32, x: f64, y: f64, w: f64, h: f64) -> Placement {
        Placement { page, x, y, w, h }
    }
    fn px(img: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
        let p = img.get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    }
    /// The page as drawn after signing, at 1 pixel per point.
    fn signed(src: &Source, image: &RgbaImage, placements: &[Placement], page: u32) -> RgbaImage {
        let out = src.path.with_file_name("signed.pdf");
        place_image(src, image, placements, &out).unwrap();
        test_renderer().page_at_dpi(&Source::plain(out), page, 72).unwrap()
    }
    /// A 100 x 200 pt page filled with one colour.
    fn coloured_page(dir: &Path, rgb: &str, page_extra: &str) -> Source {
        let pdf = QPdf::empty();
        let page = QPdfDictionary::from(
            pdf.parse_object(&format!("<< /Type /Page /MediaBox [0 0 100 200] {page_extra} >>")).unwrap().into_indirect(),
        );
        page.set("/Contents", pdf.new_stream(format!("{rgb} rg 0 0 100 200 re f")));
        pdf.add_page(&page, false).unwrap();
        let path = dir.join("page.pdf");
        pdf.writer().write(&path).unwrap();
        Source::plain(path)
    }

    fn mark(kind: MarkKind, x: f64, y: f64, size: f64, text: &str) -> Mark {
        Mark { page: 0, kind, x, y, size, text: text.into() }
    }
    /// A 400 x 400 pt page with nothing on it but what `marks` write, at 1 pixel per point.
    fn written(dir: &Path, marks: &[Mark]) -> (Source, RgbaImage) {
        let src = Source::plain(fixture_text(dir, "form.pdf", &[]));
        let out = Source::plain(dir.join("filled.pdf"));
        fill(&src, None, marks, &out.path).unwrap();
        let page = test_renderer().page_at_dpi(&out, 0, 72).unwrap();
        (out, page)
    }
    fn dark(img: &RgbaImage, x: u32, y: u32) -> bool {
        img.get_pixel(x, y).0[0] < 110
    }

    #[test]
    fn text_is_written_where_it_was_typed() {
        let dir = tempfile::tempdir().unwrap();
        // Starts 100 pt from the left, sitting on the line 80 pt from the top.
        let (out, _) = written(dir.path(), &[mark(MarkKind::Text, 0.25, 0.2, 20.0, "Jean Dupont\nné à Lyon")]);
        assert_eq!(test_renderer().page_text(&out, 0).trim().replace("\r\n", "|"), "Jean Dupont|né à Lyon");
        let boxes = test_renderer().text_boxes(&out, 0);
        let (left, bottom, _, top) = boxes[0];
        // PDF measures from the bottom: the first line sits at 400 - 80 = 320.
        assert!((left - 100.0).abs() < 2.0 && bottom > 314.0 && bottom < 321.0 && top > 330.0 && top < 342.0, "{boxes:?}");
        // The second line is one line height (1.2 x 20 pt) lower.
        let second = boxes.last().unwrap();
        assert!((second.0 - 100.0).abs() < 2.0 && second.1 > 290.0 && second.1 < 297.0, "{boxes:?}");
    }

    #[test]
    fn a_tick_and_a_cross_are_drawn_in_their_squares() {
        let dir = tempfile::tempdir().unwrap();
        // Two 40 pt squares: a tick with its corner at (100, 100), a cross at (200, 100).
        let (out, page) = written(dir.path(), &[mark(MarkKind::Check, 0.25, 0.25, 40.0, ""), mark(MarkKind::Cross, 0.5, 0.25, 40.0, "")]);
        assert_eq!(test_renderer().page_text(&out, 0).trim(), "", "neither is text");
        // The tick turns near the bottom at four tenths across, and ends top right.
        assert!(dark(&page, 116, 132) && dark(&page, 134, 107), "tick");
        assert!(!dark(&page, 104, 104) && !dark(&page, 136, 136), "tick corners stay clear");
        // The cross passes through the middle and the corners, not the middle of its sides.
        assert!(dark(&page, 220, 120) && dark(&page, 208, 108) && dark(&page, 232, 108), "cross");
        assert!(!dark(&page, 220, 104) && !dark(&page, 204, 120), "cross sides stay clear");
        // Nothing spills outside the squares.
        assert!((90..250).all(|x| !dark(&page, x, 96) && !dark(&page, x, 144)));
    }

    #[test]
    fn marks_follow_a_turned_page_and_go_with_a_signature() {
        let dir = tempfile::tempdir().unwrap();
        // 300 x 400 turned a quarter: seen 400 wide and 300 tall.
        let src = Source::plain(fixture_inherited(dir.path(), "turned.pdf"));
        let out = Source::plain(dir.path().join("out.pdf"));
        let tick = Mark { page: 0, kind: MarkKind::Check, x: 0.75, y: 0.0, size: 40.0, text: String::new() };
        fill(&src, Some((&solid([200, 0, 0, 255]), &[at(0, 0.0, 0.5, 0.25, 0.25)])), &[tick], &out.path).unwrap();
        let page = test_renderer().page_at_dpi(&out, 0, 72).unwrap();
        assert_eq!((page.width(), page.height()), (400, 300));
        assert!(dark(&page, 316, 32), "tick in the top-right part, as seen");
        assert_eq!(px(&page, 50, 190), [200, 0, 0], "signature lower left, as seen");
        assert_eq!(px(&page, 200, 150), [255, 255, 255]);
    }

    #[test]
    fn refuses_what_it_cannot_write() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_text(dir.path(), "form.pdf", &[]));
        let out = dir.path().join("out.pdf");
        assert!(matches!(fill(&src, None, &[], &out), Err(Error::Empty)));
        assert!(matches!(fill(&src, Some((&solid([0, 0, 0, 255]), &[])), &[], &out), Err(Error::Empty)));
        let arabic = fill(&src, None, &[mark(MarkKind::Text, 0.1, 0.1, 12.0, "مرحبا")], &out);
        assert!(matches!(arabic, Err(Error::Other(m)) if m.contains("Latin")));
        assert!(fill(&src, None, &[mark(MarkKind::Text, 0.1, 0.1, 0.0, "a")], &out).is_err());
        let far = Mark { page: 3, ..mark(MarkKind::Text, 0.1, 0.1, 12.0, "a") };
        assert!(matches!(fill(&src, None, &[far], &out), Err(Error::NoSuchPage { page: 3, .. })));
        assert!(!out.exists());
    }

    /// Text set in a row of letters 0.01 wide and 0.02 tall, from (x, y).
    fn typed(text: &str, x: f64, y: f64) -> Vec<(char, [f64; 4])> {
        let mut row: Vec<_> = text.chars().enumerate().map(|(i, c)| (c, [x + i as f64 * 0.01, y, x + (i + 1) as f64 * 0.01, y + 0.02])).collect();
        row.push(('\n', [0.0; 4]));
        row
    }

    #[test]
    fn finds_where_a_signature_is_asked_for() {
        const A4: (f64, f64) = (595.0, 842.0);
        // Alone with room under it: the signature goes under the label.
        let page = [typed("Fait à Lyon", 0.1, 0.5), typed("Signature", 0.6, 0.5)].concat();
        let spots = signature_spots(&[page], &[A4], 3.0);
        assert_eq!(spots.len(), 1);
        let s = &spots[0];
        assert!((s.x - 0.6).abs() < 1e-9 && s.y > 0.52 && s.y < 0.54 && (s.w - 0.25).abs() < 1e-9, "{s:?}");
        // Three times as wide as tall, on a page that is taller than wide.
        assert!((s.w * A4.0 / (s.h * A4.1) - 3.0).abs() < 1e-6, "{s:?}");

        // Writing under it and room beside it: the signature goes beside, on its line.
        let page = [typed("Signature of holder:", 0.1, 0.5), typed("Date", 0.7, 0.5), typed("General instructions", 0.1, 0.53), typed("More of them", 0.1, 0.56), typed("And more", 0.1, 0.59)].concat();
        let spots = signature_spots(&[page], &[A4], 3.0);
        assert_eq!(spots.len(), 1);
        let s = &spots[0];
        assert!(s.x > 0.3 && s.x < 0.32 && s.y < 0.5 && s.y + s.h > 0.52 && s.y + s.h < 0.54 && s.x + s.w < 0.7, "{s:?}");

        // Small print under the label, then room: the signature goes under the small print.
        let page = [typed("Signature", 0.6, 0.5), typed("name and stamp", 0.6, 0.522)].concat();
        let s = &signature_spots(&[page], &[A4], 3.0)[0];
        assert!((s.x - 0.6).abs() < 1e-9 && s.y > 0.54 && s.y < 0.57, "{s:?}");
    }

    #[test]
    fn a_tall_signature_is_kept_small() {
        const A4: (f64, f64) = (595.0, 842.0);
        // Nearly square, where a wide one would get a quarter of the page.
        let s = &signature_spots(&[typed("Signature", 0.6, 0.5)], &[A4], 1.3)[0];
        assert!(s.h <= 0.0601 && s.w < 0.12, "{s:?}");
        // Text all around: small and on the line, not across the paragraphs below.
        let page = [typed("Signature of holder:", 0.1, 0.5), typed("x", 0.5, 0.5)].into_iter().chain((1..12).map(|i| typed("Instructions that fill the whole width of the page here", 0.1, 0.5 + 0.02 * f64::from(i)))).chain((1..6).map(|i| typed("Instructions that fill the whole width of the page here", 0.1, 0.5 - 0.02 * f64::from(i)))).collect::<Vec<_>>().concat();
        let s = &signature_spots(&[page], &[A4], 1.3)[0];
        assert!(s.x > 0.3 && s.h < 0.03 && s.y < 0.52 && s.y + s.h > 0.5, "{s:?}");
    }

    #[test]
    fn a_sentence_about_signatures_is_not_a_place_to_sign() {
        let prose = typed("The requester may rely on the signature of the person named above unless told otherwise", 0.05, 0.3);
        let late = typed("Please add your name and a signature", 0.05, 0.4);
        let starts = typed("Signature requirements are set out in the instructions on page three", 0.05, 0.45);
        let heading = typed("3. Signature", 0.05, 0.5);
        assert!(signature_spots(&[[prose, late, starts, heading].concat()], &[(612.0, 792.0)], 3.0).is_empty());
        // Two labels on one row ask for one signature; another page gets its own.
        let row = [typed("Sign here", 0.05, 0.6), typed("Signature of U.S. person", 0.2, 0.6)].concat();
        let spots = signature_spots(&[row, typed("SIGNATURE", 0.1, 0.8)], &[(612.0, 792.0), (612.0, 792.0)], 3.0);
        assert_eq!(spots.iter().map(|s| s.page).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn image_lands_in_its_box() {
        let dir = tempfile::tempdir().unwrap();
        // Page 0 of the fixture is 100 x 200 pt. Box: 40 pt wide, 20 pt tall, at (50, 100).
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let img = signed(&src, &solid([200, 0, 0, 255]), &[at(0, 0.5, 0.5, 0.4, 0.1)], 0);
        assert_eq!(px(&img, 70, 110), [200, 0, 0]);
        assert_eq!(px(&img, 52, 102), [200, 0, 0]);
        assert_eq!(px(&img, 88, 118), [200, 0, 0]);
        for (x, y) in [(46, 110), (93, 110), (70, 96), (70, 123)] {
            assert_eq!(px(&img, x, y), [255, 255, 255], "({x},{y}) is outside the box");
        }
    }

    #[test]
    fn transparent_parts_show_the_page_underneath() {
        let dir = tempfile::tempdir().unwrap();
        let src = coloured_page(dir.path(), "0 0 1", "");
        // Left half clear, right half black ink.
        let ink = RgbaImage::from_fn(40, 20, |x, _| if x < 20 { Rgba([0, 0, 0, 0]) } else { Rgba([0, 0, 0, 255]) });
        let img = signed(&src, &ink, &[at(0, 0.2, 0.4, 0.6, 0.15)], 0);
        assert_eq!(px(&img, 30, 95), [0, 0, 255], "page shows through the clear half");
        assert_eq!(px(&img, 70, 95), [0, 0, 0], "ink covers the page");
    }

    #[test]
    fn half_transparent_ink_blends() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let img = signed(&src, &solid([0, 0, 0, 128]), &[at(0, 0.2, 0.4, 0.6, 0.15)], 0);
        let p = px(&img, 50, 95);
        assert!(p.iter().all(|c| (115..=140).contains(c)), "{p:?}");
    }

    #[test]
    fn picture_is_upright_and_not_mirrored() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        // Red top-left, green top-right, blue bottom-left, yellow bottom-right.
        let quads = RgbaImage::from_fn(40, 20, |x, y| {
            let c = match (x < 20, y < 10) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                (false, false) => YELLOW,
            };
            Rgba([c[0], c[1], c[2], 255])
        });
        let img = signed(&src, &quads, &[at(0, 0.1, 0.2, 0.8, 0.2)], 0);
        // Box covers x 10..90, y 40..80.
        assert_eq!(px(&img, 30, 50), RED);
        assert_eq!(px(&img, 70, 50), GREEN);
        assert_eq!(px(&img, 30, 70), BLUE);
        assert_eq!(px(&img, 70, 70), YELLOW);
    }

    #[test]
    fn rotated_page_gets_the_signature_where_the_reader_put_it() {
        let dir = tempfile::tempdir().unwrap();
        for rotate in [90, 180, 270] {
            let src = coloured_page(dir.path(), "1 1 1", &format!("/Rotate {rotate}"));
            let quads = RgbaImage::from_fn(40, 20, |x, _| if x < 20 { Rgba([200, 0, 0, 255]) } else { Rgba([0, 0, 200, 255]) });
            let img = signed(&src, &quads, &[at(0, 0.5, 0.5, 0.4, 0.2)], 0);
            let (w, h) = (img.width() as f64, img.height() as f64);
            let pick = |fx: f64, fy: f64| px(&img, (fx * w) as u32, (fy * h) as u32);
            assert_eq!(pick(0.55, 0.6), [200, 0, 0], "rotate {rotate}: left half of the box");
            assert_eq!(pick(0.85, 0.6), [0, 0, 200], "rotate {rotate}: right half of the box");
            assert_eq!(pick(0.25, 0.25), [255, 255, 255], "rotate {rotate}: elsewhere");
        }
    }

    #[test]
    fn several_placements_on_several_pages() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 3));
        let out = dir.path().join("out.pdf");
        let stamp = solid([0, 150, 0, 255]);
        place_image(&src, &stamp, &[at(0, 0.1, 0.1, 0.3, 0.05), at(0, 0.5, 0.8, 0.3, 0.05), at(2, 0.1, 0.1, 0.3, 0.05)], &out).unwrap();
        let r = test_renderer();
        let page0 = r.page_at_dpi(&Source::plain(&out), 0, 72).unwrap();
        assert_eq!(px(&page0, 20, 25), [0, 150, 0]);
        assert_eq!(px(&page0, 60, 165), [0, 150, 0]);
        let page1 = r.page_at_dpi(&Source::plain(&out), 1, 72).unwrap();
        assert!(page1.pixels().all(|p| p.0 == [255, 255, 255, 255]), "page 1 was not signed");
        assert_eq!(px(&r.page_at_dpi(&Source::plain(&out), 2, 72).unwrap(), 20, 25), [0, 150, 0]);
        assert_eq!(describe(&out, None), describe(&src.path, None));
    }

    #[test]
    fn signing_a_signed_file_keeps_the_first_signature() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 1));
        let once = dir.path().join("once.pdf");
        let twice = dir.path().join("twice.pdf");
        place_image(&src, &solid([200, 0, 0, 255]), &[at(0, 0.1, 0.1, 0.3, 0.05)], &once).unwrap();
        place_image(&Source::plain(&once), &solid([0, 0, 200, 255]), &[at(0, 0.5, 0.8, 0.3, 0.05)], &twice).unwrap();
        let img = test_renderer().page_at_dpi(&Source::plain(&twice), 0, 72).unwrap();
        assert_eq!(px(&img, 20, 25), [200, 0, 0], "first signature still red");
        assert_eq!(px(&img, 60, 165), [0, 0, 200], "second signature blue");
    }

    #[test]
    fn existing_page_content_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture_text(dir.path(), "t.pdf", &[("Agreement between the parties", 14.0, 40.0, 300.0)]));
        let out = dir.path().join("out.pdf");
        place_image(&src, &solid([0, 0, 0, 255]), &[at(0, 0.6, 0.8, 0.3, 0.08)], &out).unwrap();
        assert_eq!(test_renderer().page_text(&Source::plain(&out), 0).trim(), "Agreement between the parties");
    }

    #[test]
    fn bad_requests_are_refused_and_write_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 2));
        let out = dir.path().join("out.pdf");
        let img = solid([0, 0, 0, 255]);
        assert!(matches!(place_image(&src, &img, &[], &out), Err(Error::Empty)));
        let r = place_image(&src, &img, &[at(5, 0.1, 0.1, 0.2, 0.1)], &out);
        assert!(matches!(r, Err(Error::NoSuchPage { page: 5, .. })), "{r:?}");
        for bad in [at(0, 0.1, 0.1, 0.0, 0.1), at(0, 0.1, 0.1, 0.2, -0.1), at(0, f64::NAN, 0.1, 0.2, 0.1)] {
            assert!(matches!(place_image(&src, &img, &[bad], &out), Err(Error::Other(_))));
        }
        assert!(matches!(place_image(&src, &RgbaImage::new(0, 0), &[at(0, 0.1, 0.1, 0.2, 0.1)], &out), Err(Error::Other(_))));
        assert!(!out.exists());
        assert!(matches!(place_image(&src, &img, &[at(0, 0.1, 0.1, 0.2, 0.1)], &src.path), Err(Error::OutputIsInput(_))));
        let locked = Source::plain(fixture_encrypted(dir.path(), "l.pdf", 1, "s3cret"));
        assert!(matches!(place_image(&locked, &img, &[at(0, 0.1, 0.1, 0.2, 0.1)], &out), Err(Error::NeedsPassword(_))));
    }

    #[test]
    fn paper_disappears_and_ink_stays() {
        // A photo of a signature: off-white paper, a dark pen stroke across the middle.
        let photo = RgbImage::from_fn(120, 80, |x, y| {
            if (30..90).contains(&x) && (35..45).contains(&y) {
                image::Rgb([20, 20, 60])
            } else {
                image::Rgb([235, 232, 225])
            }
        });
        let ink = ink_from_photo(&DynamicImage::ImageRgb8(photo)).unwrap();
        // Trimmed to the stroke.
        assert_eq!((ink.width(), ink.height()), (60, 10));
        assert!(ink.pixels().all(|p| p.0[3] == 255 && p.0[0] < 40), "{:?}", ink.get_pixel(5, 5));
    }

    #[test]
    fn grey_shadows_on_the_paper_fade_out() {
        let photo = RgbImage::from_fn(60, 20, |x, _| match x {
            0..20 => image::Rgb([10, 10, 10]),
            20..40 => image::Rgb([180, 180, 180]),
            _ => image::Rgb([240, 240, 240]),
        });
        let ink = ink_from_photo(&DynamicImage::ImageRgb8(photo)).unwrap();
        assert_eq!(ink.get_pixel(5, 5).0[3], 255);
        let shadow = ink.get_pixel(30, 5).0[3];
        assert!(shadow > 0 && shadow < 200, "{shadow}");
        assert_eq!(ink.width(), 40, "pure paper on the right is trimmed away");
    }

    #[test]
    fn image_with_its_own_transparency_is_only_trimmed() {
        let png = RgbaImage::from_fn(50, 30, |x, y| {
            if (10..20).contains(&x) && (5..25).contains(&y) { Rgba([250, 250, 250, 255]) } else { Rgba([0, 0, 0, 0]) }
        });
        let ink = ink_from_photo(&DynamicImage::ImageRgba8(png)).unwrap();
        assert_eq!((ink.width(), ink.height()), (10, 20));
        assert_eq!(ink.get_pixel(3, 3).0, [250, 250, 250, 255], "a light colour is kept when the file is already transparent");
    }

    #[test]
    fn a_blank_photo_is_refused() {
        let blank = RgbImage::from_pixel(50, 30, image::Rgb([250, 250, 250]));
        let r = ink_from_photo(&DynamicImage::ImageRgb8(blank));
        assert!(matches!(&r, Err(Error::Other(m)) if m == "No signature found in this image"), "{r:?}");
    }
}
