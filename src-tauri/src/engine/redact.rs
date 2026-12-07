//! Hiding parts of pages for good, and finding what to hide.
use super::error::{Error, Result};
use super::images::{flatten_white, load_upright};
use super::output::write_atomic;
use super::render::{to_jpeg, Renderer};
use super::sign::Placement;
use super::source::{open, Source};
use super::stamp::view;
use image::RgbaImage;
use regex::Regex;
use serde::Deserialize;
use std::path::Path;

/// Sharp enough to read small print, and to run text recognition on afterwards.
const DPI: u32 = 200;

/// Writes a copy of `src` where every area is a black box with nothing underneath.
///
/// A page with an area is replaced by a picture of itself with the boxes painted in, so
/// the text, images, links and comments it had are not in the new file at all. Other
/// pages are kept as they are.
// ponytail: the whole page becomes a picture, so its text is no longer selectable (text
// recognition brings that back). Removing only the covered text and image pixels would
// keep the rest of the page as text, at the price of parsing every content stream.
pub fn redact(renderer: &Renderer, src: &Source, areas: &[Placement], out: &Path) -> Result<()> {
    check(areas)?;
    let pdf = open(src)?;
    let pages = pdf.get_pages()?;
    if let Some(missing) = areas.iter().find(|a| a.page as usize >= pages.len()) {
        return Err(Error::NoSuchPage { path: src.path.clone(), page: missing.page });
    }
    let mut affected: Vec<u32> = areas.iter().map(|a| a.page).collect();
    affected.sort_unstable();
    affected.dedup();
    for index in affected {
        let mut picture = renderer.page_at_dpi(src, index, DPI)?;
        let (w, h) = (picture.width(), picture.height());
        black_out(&mut picture, areas.iter().filter(|a| a.page == index));
        let image = pdf.new_stream(b"");
        image.replace_data(to_jpeg(picture, 85)?, pdf.new_name("/DCTDecode"), pdf.new_null());
        let about = image.get_dictionary();
        about.set("/Type", pdf.new_name("/XObject"));
        about.set("/Subtype", pdf.new_name("/Image"));
        about.set("/Width", pdf.new_integer(w.into()));
        about.set("/Height", pdf.new_integer(h.into()));
        about.set("/BitsPerComponent", pdf.new_integer(8));
        about.set("/ColorSpace", pdf.new_name("/DeviceRGB"));

        // Everything the page had goes: content, fonts, links, comments, form fields.
        let page = &pages[index as usize];
        let (_, vw, vh) = view(page)?;
        for key in page.keys() {
            if key != "/Type" && key != "/Parent" {
                page.remove(&key);
            }
        }
        // The picture is already upright and cropped. Set explicitly, so values on the
        // parent node cannot turn or resize it.
        page.set("/MediaBox", pdf.parse_object(&format!("[0 0 {vw:.3} {vh:.3}]"))?);
        page.set("/Rotate", pdf.new_integer(0));
        let xobjects = pdf.new_dictionary();
        xobjects.set("/Im0", &image);
        let resources = pdf.new_dictionary();
        resources.set("/XObject", xobjects);
        page.set("/Resources", resources);
        page.set("/Contents", pdf.new_stream(format!("q {vw:.3} 0 0 {vh:.3} 0 0 cm /Im0 Do Q")));
    }
    // These hold a second copy of page text (for screen readers) and of form values.
    if let Some(root) = pdf.get_root() {
        for key in ["/StructTreeRoot", "/MarkInfo", "/AcroForm"] {
            root.remove(key);
        }
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

fn check(areas: &[Placement]) -> Result<()> {
    if areas.is_empty() {
        return Err(Error::Empty);
    }
    if areas.iter().any(|a| ![a.x, a.y, a.w, a.h].iter().all(|v| v.is_finite()) || a.w <= 0.0 || a.h <= 0.0) {
        return Err(Error::Other("An area has no size or position".into()));
    }
    Ok(())
}

/// Paints every area black.
fn black_out<'a>(picture: &mut RgbaImage, areas: impl Iterator<Item = &'a Placement>) {
    let (w, h) = (picture.width(), picture.height());
    // Rounded outwards: a box never covers less than what was asked.
    let edge = |fraction: f64, side: u32, up: bool| {
        let at = fraction * f64::from(side);
        (if up { at.ceil() } else { at.floor() }).clamp(0.0, f64::from(side)) as u32
    };
    for area in areas {
        for y in edge(area.y, h, false)..edge(area.y + area.h, h, true) {
            for x in edge(area.x, w, false)..edge(area.x + area.w, w, true) {
                picture.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
}

/// Writes a copy of the picture `src` with every area black (`page` is ignored). The copy
/// is upright and carries none of the original's hidden details, such as where and when a
/// photo was taken. It is a JPEG if `out` ends in .jpg or .jpeg, a PNG otherwise.
pub fn redact_image(src: &Path, areas: &[Placement], out: &Path) -> Result<()> {
    check(areas)?;
    let mut picture = load_upright(src)?.into_rgba8();
    black_out(&mut picture, areas.iter());
    let jpeg = out.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg"].contains(&e.to_ascii_lowercase().as_str()));
    write_atomic(out, &[src], |tmp| {
        if jpeg {
            // JPEG has no transparency: show the picture over white.
            let flat = flatten_white(&image::DynamicImage::ImageRgba8(picture));
            Ok(std::fs::write(tmp, to_jpeg(image::DynamicImage::ImageRgb8(flat).into_rgba8(), 92)?)?)
        } else {
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).map_err(|e| Error::Other(format!("Could not write the image: {e}")))?;
            Ok(std::fs::write(tmp, png.into_inner())?)
        }
    })
}

/// What can be looked for automatically.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Kind {
    /// IBAN, and the French RIB.
    Bank,
    Card,
    Email,
    Phone,
    /// The French social security number.
    SocialSecurity,
}

/// An optional space, as numbers are printed in groups.
const GAP: &str = r"[ \u{a0}]?";

/// Letters and digits only.
fn compact(text: &str) -> Vec<u8> {
    text.bytes().filter(u8::is_ascii_alphanumeric).collect()
}

/// The remainder of a long number by 97, taking letters as 10 to 35.
fn mod97(digits: impl Iterator<Item = u8>) -> u32 {
    digits.fold(0, |rest, c| match c {
        b'0'..=b'9' => (rest * 10 + u32::from(c - b'0')) % 97,
        _ => (rest * 100 + u32::from(c.to_ascii_uppercase() - b'A') + 10) % 97,
    })
}

/// How much of a candidate IBAN is one: all of it, or less when the words that follow
/// on the line were picked up too ("... 189 BIC AGRIFRPP"). None if there is no IBAN.
fn iban(found: &str) -> Option<usize> {
    let ends = found.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).chain([found.len()]);
    let mut ends: Vec<usize> = ends.collect();
    ends.reverse();
    ends.into_iter().find(|&end| {
        let code = compact(&found[..end]);
        code.len() >= 15 && mod97(code[4..].iter().chain(&code[..4]).copied()) == 1
    })
}

/// French bank details: bank, branch, account and a two-digit key that must agree.
fn rib(found: &str) -> bool {
    let code = compact(found);
    // Letters in the account number count as digits, by this table.
    let digit = |c: u8| match c {
        b'0'..=b'9' => u64::from(c - b'0'),
        b'A'..=b'I' => u64::from(c - b'A') + 1,
        b'J'..=b'R' => u64::from(c - b'J') + 1,
        _ => u64::from(c.saturating_sub(b'S')) + 2,
    };
    let number = |part: &[u8]| part.iter().fold(0u64, |n, &c| n * 10 + digit(c));
    code.len() == 23
        && 97 - (89 * number(&code[..5]) + 15 * number(&code[5..10]) + 3 * number(&code[10..21])) % 97 == number(&code[21..])
}

/// The check every payment card number passes.
fn luhn(found: &str) -> bool {
    let digits = compact(found);
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &c)| {
            let d = u32::from(c - b'0');
            if i % 2 == 1 { (d * 2) % 10 + (d * 2) / 10 } else { d }
        })
        .sum();
    sum % 10 == 0 && digits.iter().any(|&d| d != digits[0])
}

/// French social security number: 13 characters and a key that must agree.
fn social_security(found: &str) -> bool {
    let code = String::from_utf8(compact(found)).unwrap_or_default();
    // Corsica is written 2A and 2B and counted as 19 and 18.
    let code = if code.get(5..7) == Some("2A") { code.replacen("2A", "19", 1) } else { code.replacen("2B", "18", 1) };
    match (code.get(..13).and_then(|n| n.parse::<u64>().ok()), code.get(13..).and_then(|k| k.parse::<u64>().ok())) {
        (Some(number), Some(key)) => 97 - number % 97 == key,
        _ => false,
    }
}

/// The patterns for one kind, each with the check that says how much of a match to keep.
fn patterns(kind: Kind) -> Vec<(String, fn(&str) -> Option<usize>)> {
    fn all(found: &str) -> Option<usize> {
        Some(found.len())
    }
    fn when(check: fn(&str) -> bool, found: &str) -> Option<usize> {
        check(found).then_some(found.len())
    }
    match kind {
        Kind::Bank => vec![
            (format!(r"\b[A-Z]{{2}}\d{{2}}(?:{GAP}[A-Z0-9]){{11,30}}\b"), iban),
            (format!(r"\b\d{{5}}{GAP}\d{{5}}{GAP}[A-Z0-9]{{11}}{GAP}\d{{2}}\b"), |f| when(rib, f)),
        ],
        Kind::Card => vec![(r"\b\d(?:[ \u{a0}-]?\d){12,18}\b".into(), |f| when(luhn, f))],
        Kind::SocialSecurity => vec![(
            format!(r"\b[12]{GAP}\d{{2}}{GAP}(?:0[1-9]|1[0-2]|[2-9]\d){GAP}(?:\d{{2}}|2[AB]){GAP}\d{{3}}{GAP}\d{{3}}{GAP}\d{{2}}\b"),
            |f| when(social_security, f),
        )],
        Kind::Email => vec![(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}".into(), all)],
        Kind::Phone => vec![
            // International: +33 6 12 34 56 78, 0033 (0)6 12 34 56 78
            (r"(?:\+|\b00)[1-9]\d{0,2}(?:[ \u{a0}.-]?\(0\))?(?:[ \u{a0}.-]?\d){6,12}\b".into(), all),
            // French: 06 12 34 56 78
            (r"\b0[1-9](?:[ \u{a0}.-]?\d{2}){4}\b".into(), all),
            // North American: (555) 123-4567, 555-123-4567
            (r"(?:\(\d{3}\)|\b\d{3})[ .-]\d{3}[ .-]\d{4}\b".into(), all),
        ],
    }
}

/// Finds what to hide in the text of a document (see `Renderer::page_chars`): everything
/// of the given kinds, and every occurrence of the given words or phrases as whole words,
/// whatever the capitals. Returns one area per line of each find.
// ponytail: text only, and a number broken over two lines is missed. Scanned pages have
// no text until text recognition has been run on them.
pub fn find(pages: &[Vec<(char, [f64; 4])>], kinds: &[Kind], words: &[String]) -> Vec<Placement> {
    let mut searches: Vec<(Regex, fn(&str) -> Option<usize>)> = Vec::new();
    // Most telling first: a match inside an earlier one is dropped, so the digits of an
    // IBAN are not reported again as a phone number.
    for kind in [Kind::Bank, Kind::Card, Kind::SocialSecurity, Kind::Email, Kind::Phone] {
        if kinds.contains(&kind) {
            searches.extend(patterns(kind).into_iter().map(|(p, check)| (Regex::new(&p).expect("pattern"), check)));
        }
    }
    for word in words {
        let parts: Vec<String> = word.split_whitespace().map(regex::escape).collect();
        if !parts.is_empty() {
            // Whole words: "ann" is not found inside "channel".
            let edge = |c: Option<char>| if c.is_some_and(char::is_alphanumeric) { r"\b" } else { "" };
            let (first, last) = (edge(word.trim().chars().next()), edge(word.trim().chars().last()));
            let any_capitals = format!("(?i){first}{}{last}", parts.join(r"\s+"));
            searches.push((Regex::new(&any_capitals).expect("escaped text"), |f| Some(f.len())));
        }
    }

    let mut areas = Vec::new();
    for (page, chars) in pages.iter().enumerate() {
        let text: String = chars.iter().map(|(c, _)| c).collect();
        // Where each character starts in `text`, to get from a match back to its boxes.
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let mut taken: Vec<(usize, usize)> = Vec::new();
        for (search, check) in &searches {
            for found in search.find_iter(&text) {
                let Some(length) = check(found.as_str()) else { continue };
                let (from, to) = (found.start(), found.start() + length);
                if taken.iter().any(|&(a, b)| from < b && a < to) {
                    continue;
                }
                taken.push((from, to));
                let letters = &chars[starts.partition_point(|&s| s < from)..starts.partition_point(|&s| s < to)];
                areas.extend(lines(letters).into_iter().map(|[x0, y0, x1, y1]| {
                    // A little more than the letters, so nothing peeks out at the edges.
                    let (pad_x, pad_y) = (0.003, (y1 - y0) * 0.12);
                    let (x0, y0) = ((x0 - pad_x).max(0.0), (y0 - pad_y).max(0.0));
                    let (x1, y1) = ((x1 + pad_x).min(1.0), (y1 + pad_y).min(1.0));
                    Placement { page: page as u32, x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
                }));
            }
        }
    }
    areas
}

/// One box (left, top, right, bottom) around the letters of each line.
fn lines(letters: &[(char, [f64; 4])]) -> Vec<[f64; 4]> {
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for (c, b) in letters {
        if c.is_whitespace() || (b[2] <= b[0] && b[3] <= b[1]) {
            continue;
        }
        let middle = (b[1] + b[3]) / 2.0;
        match boxes.last_mut() {
            Some(line) if middle > line[1] && middle < line[3] => {
                *line = [line[0].min(b[0]), line[1].min(b[1]), line[2].max(b[2]), line[3].max(b[3])];
            }
            _ => boxes.push(*b),
        }
    }
    boxes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::testutil::*;

    /// One page with `text` on one line, each character 0.01 wide.
    fn typed(text: &str) -> Vec<Vec<(char, [f64; 4])>> {
        vec![text.chars().enumerate().map(|(i, c)| (c, [i as f64 * 0.01, 0.5, (i + 1) as f64 * 0.01, 0.52])).collect()]
    }
    /// The text under each area found.
    fn found(text: &str, kinds: &[Kind], words: &[&str]) -> Vec<String> {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        find(&typed(text), kinds, &words)
            .iter()
            .map(|a| {
                let (from, to) = (((a.x + 0.003) * 100.0).round() as usize, ((a.x + a.w - 0.003) * 100.0).round() as usize);
                text.chars().skip(from).take(to - from).collect()
            })
            .collect()
    }

    #[test]
    fn finds_ibans_and_only_real_ones() {
        let text = "Pay to FR76 3000 6000 0112 3456 7890 189 BIC AGRIFRPP or DE89370400440532013000, not FR76 3000 6000 0112 3456 7890 188.";
        assert_eq!(found(text, &[Kind::Bank], &[]), ["FR76 3000 6000 0112 3456 7890 189", "DE89370400440532013000"]);
    }

    #[test]
    fn finds_a_french_rib_by_its_key() {
        assert_eq!(found("RIB 30006 00001 12345678901 89 ok", &[Kind::Bank], &[]), ["30006 00001 12345678901 89"]);
        assert!(found("RIB 30006 00001 12345678901 88 ok", &[Kind::Bank], &[]).is_empty());
    }

    #[test]
    fn finds_card_numbers_that_pass_the_check() {
        assert_eq!(found("Card 4111 1111 1111 1111 exp 12/27", &[Kind::Card], &[]), ["4111 1111 1111 1111"]);
        assert!(found("Order 4111 1111 1111 1112", &[Kind::Card], &[]).is_empty());
    }

    #[test]
    fn finds_emails_phones_and_social_security_numbers() {
        assert_eq!(found("Write to jean.dupont@example.fr.", &[Kind::Email], &[]), ["jean.dupont@example.fr"]);
        assert_eq!(
            found("Tel 06 12 34 56 78, +33 6 12 34 56 78 or (555) 123-4567. Ref 2024.", &[Kind::Phone], &[]),
            ["+33 6 12 34 56 78", "06 12 34 56 78", "(555) 123-4567"]
        );
        assert_eq!(found("No 2 55 08 14 168 025 38 here", &[Kind::SocialSecurity], &[]), ["2 55 08 14 168 025 38"]);
        assert!(found("No 2 55 08 14 168 025 39 here", &[Kind::SocialSecurity], &[]).is_empty());
    }

    #[test]
    fn a_number_is_reported_once() {
        let text = "FR76 3000 6000 0112 3456 7890 189";
        assert_eq!(found(text, &[Kind::Phone, Kind::Card, Kind::Bank], &[]).len(), 1);
    }

    #[test]
    fn finds_words_whatever_the_capitals_and_nothing_when_nothing_is_asked() {
        assert_eq!(found("Mr Jean  DUPONT and jean dupont (a.b)", &[], &["jean dupont", "(A.B)", "  "]), ["Jean  DUPONT", "jean dupont", "(a.b)"]);
        assert_eq!(found("Ann is in the channel with ANN.", &[], &["ann"]), ["Ann", "ANN"]);
        assert!(found("jean.dupont@example.fr 06 12 34 56 78", &[], &[]).is_empty());
    }

    #[test]
    fn a_find_over_two_lines_gets_a_box_per_line() {
        let mut pages = typed("ab cd");
        for letter in &mut pages[0][3..] {
            letter.1[1] += 0.1;
            letter.1[3] += 0.1;
        }
        assert_eq!(find(&pages, &[], &["ab cd".into()]).len(), 2);
    }

    /// A 400 x 400 page: a secret near the top, something harmless near the bottom.
    fn letter(dir: &Path) -> Source {
        Source::plain(fixture_text(dir, "a.pdf", &[("IBAN FR76 3000 6000 0112 3456 7890 189", 12.0, 40.0, 300.0), ("Kind regards", 12.0, 40.0, 100.0)]))
    }

    #[test]
    fn finds_text_where_it_is_on_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let chars = test_renderer().page_chars(&letter(dir.path())).unwrap();
        let areas = find(&chars, &[Kind::Bank], &[]);
        assert_eq!(areas.len(), 1);
        let a = &areas[0];
        // Starts after "IBAN " (about 34 pt at this size) and sits on the line at y = 300.
        assert!((a.x * 400.0 - 74.0).abs() < 4.0, "{a:?}");
        assert!(a.w * 400.0 > 150.0 && a.w * 400.0 < 220.0, "{a:?}");
        assert!(a.y * 400.0 < 92.0 && (a.y + a.h) * 400.0 > 100.0, "{a:?}");
    }

    #[test]
    fn redacted_text_is_gone_from_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let src = letter(dir.path());
        let r = test_renderer();
        let areas = find(&r.page_chars(&src).unwrap(), &[Kind::Bank], &[]);
        let out = dir.path().join("out.pdf");
        redact(r, &src, &areas, &out).unwrap();

        let done = Source::plain(&out);
        assert_eq!(r.page_text(&done, 0).trim(), "");
        // Nothing of the old page is left anywhere in the file, not even unused.
        let mut writer = open(&done).unwrap().writer();
        let plain = writer.stream_data_mode(qpdf::StreamDataMode::Uncompress).write_to_memory().unwrap();
        let has = |needle: &[u8]| plain.windows(needle.len()).any(|w| w == needle);
        assert!(!has(b"FR76") && !has(b"Helvetica") && !has(b"Kind regards"));
        let before = open(&src).unwrap().writer().stream_data_mode(qpdf::StreamDataMode::Uncompress).write_to_memory().unwrap();
        assert!(before.windows(4).any(|w| w == b"FR76"), "the check above can see such text");

        // Black where the number was, the rest of the page still there.
        let page = r.page_at_dpi(&done, 0, 72).unwrap();
        assert_eq!((page.width(), page.height()), (400, 400));
        let a = &areas[0];
        let middle = page.get_pixel(((a.x + a.w / 2.0) * 400.0) as u32, ((a.y + a.h / 2.0) * 400.0) as u32).0;
        assert!(middle[..3].iter().all(|&v| v < 30), "{middle:?}");
        assert!(page.get_pixel(200, 200).0[..3].iter().all(|&v| v > 225));
        let ink = (40..110).flat_map(|x| (285..305).map(move |y| (x, y))).filter(|&(x, y)| page.get_pixel(x, y).0[0] < 128).count();
        assert!(ink > 20, "the other line is still drawn");
    }

    #[test]
    fn other_pages_are_kept_and_a_turned_page_stays_as_it_looked() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 3));
        let out = dir.path().join("out.pdf");
        redact(test_renderer(), &src, &[Placement { page: 1, x: 0.0, y: 0.0, w: 0.5, h: 0.5 }], &out).unwrap();
        assert_eq!(describe(&out, None), [(100, 0), (101, 0), (102, 0)]);

        // 300 x 400 turned a quarter is shown 400 x 300.
        let src = Source::plain(fixture_inherited(dir.path(), "b.pdf"));
        let out = dir.path().join("turned.pdf");
        redact(test_renderer(), &src, &[Placement { page: 0, x: 0.75, y: 0.0, w: 0.25, h: 0.5 }], &out).unwrap();
        let page = test_renderer().page_at_dpi(&Source::plain(&out), 0, 72).unwrap();
        assert_eq!((page.width(), page.height()), (400, 300));
        assert!(page.get_pixel(350, 75).0[0] < 30 && page.get_pixel(350, 225).0[0] > 225 && page.get_pixel(250, 75).0[0] > 225);
        let other = test_renderer().page_at_dpi(&Source::plain(&out), 1, 72).unwrap();
        assert_eq!((other.width(), other.height()), (400, 300));
    }

    #[test]
    fn a_picture_is_blacked_out_upright_and_loses_its_hidden_details() {
        let dir = tempfile::tempdir().unwrap();
        // Stored on its side with a note saying how to turn it; shown, red is top-left.
        let src = fixture_jpeg_exif(dir.path(), "photo.jpg", 6);
        assert!(std::fs::read(&src).unwrap().windows(4).any(|w| w == b"Exif"));
        let shown = load_upright(&src).unwrap().into_rgb8();
        let top_left = Placement { page: 0, x: 0.0, y: 0.0, w: 0.25, h: 0.25 };
        for name in ["out.jpg", "out.png"] {
            let out = dir.path().join(name);
            redact_image(&src, &[top_left.clone()], &out).unwrap();
            assert!(!std::fs::read(&out).unwrap().windows(4).any(|w| w == b"Exif"));
            let done = image::open(&out).unwrap().into_rgb8();
            assert_eq!(done.dimensions(), shown.dimensions());
            let (w, h) = done.dimensions();
            assert!(done.get_pixel(w / 8, h / 8).0.iter().all(|&v| v < 30), "{name}");
            let (kept, was) = (done.get_pixel(w * 3 / 4, h * 3 / 4).0, shown.get_pixel(w * 3 / 4, h * 3 / 4).0);
            assert!(close(kept, was), "{name}: {kept:?} {was:?}");
        }
        assert!(matches!(redact_image(&src, &[], &dir.path().join("no.png")), Err(Error::Empty)));
        assert!(matches!(redact_image(&src, &[top_left], &src), Err(Error::OutputIsInput(_))));
    }

    #[test]
    fn refuses_bad_requests_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture(dir.path(), "a.pdf", 1);
        let src = Source::plain(&path);
        let out = dir.path().join("out.pdf");
        let area = |page| Placement { page, x: 0.1, y: 0.1, w: 0.2, h: 0.2 };
        assert!(matches!(redact(test_renderer(), &src, &[], &out), Err(Error::Empty)));
        assert!(matches!(redact(test_renderer(), &src, &[area(4)], &out), Err(Error::NoSuchPage { page: 4, .. })));
        assert!(matches!(redact(test_renderer(), &src, &[area(0)], &path), Err(Error::OutputIsInput(_))));
        assert!(!out.exists());
    }
}
