//! Cropping PDF pages and bringing them to a paper size.
use super::error::{Error, Result};
use super::output::write_atomic;
use super::source::{open, Source};
use super::stamp::{bounds, turn, view};
use qpdf::{QPdf, QPdfArray, QPdfDictionary, QPdfObject, QPdfObjectLike, QPdfObjectType, QPdfScalar};
use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum Paper {
    A3,
    A4,
    A5,
    Letter,
    Legal,
}

impl Paper {
    /// Width and height in points, upright.
    fn points(self) -> (f64, f64) {
        match self {
            Paper::A3 => (841.89, 1190.55),
            Paper::A4 => (595.28, 841.89),
            Paper::A5 => (419.53, 595.28),
            Paper::Letter => (612.0, 792.0),
            Paper::Legal => (612.0, 1008.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Reshape {
    /// The part of each page to keep: x, y, width, height as fractions of the page as
    /// it is shown, from its top-left corner.
    pub area: Option<[f64; 4]>,
    /// Crop this page only (0-based) instead of all of them.
    pub only_page: Option<u32>,
    /// Scale every page to fit this paper, centred, upright or sideways as the page is.
    pub paper: Option<Paper>,
}

/// Writes a copy of `src` with its pages cropped, resized, or both (cropped first).
// ponytail: what is cropped away is hidden, not deleted: it stays in the file, as with
// most PDF tools. Use Redact for content that must be gone.
pub fn reshape(src: &Source, how: Reshape, out: &Path) -> Result<()> {
    if how.area.is_none() && how.paper.is_none() {
        return Err(Error::Other("Nothing to change".into()));
    }
    if let Some([x, y, w, h]) = how.area {
        if !(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= 1.0001 && y + h <= 1.0001) {
            return Err(Error::Other("The area to keep is outside the page".into()));
        }
    }
    let pdf = open(src)?;
    let pages = pdf.get_pages()?;
    if let Some(page) = how.only_page.filter(|&p| p as usize >= pages.len()) {
        return Err(Error::NoSuchPage { path: src.path.clone(), page });
    }
    for (index, page) in pages.iter().enumerate() {
        if let Some(area) = how.area.filter(|_| how.only_page.is_none_or(|only| only as usize == index)) {
            crop(&pdf, page, area)?;
        }
        if let Some(paper) = how.paper {
            fit(&pdf, page, paper)?;
        }
    }
    write_atomic(out, &[&src.path], |tmp| Ok(pdf.writer().write(tmp)?))
}

fn set_bounds(pdf: &QPdf, page: &QPdfDictionary, [x0, y0, x1, y1]: [f64; 4]) -> Result<()> {
    for key in ["/MediaBox", "/CropBox"] {
        page.set(key, pdf.parse_object(&format!("[{x0:.3} {y0:.3} {x1:.3} {y1:.3}]"))?);
    }
    // These must lie inside the page; left as they were they could stick out of it.
    for key in ["/TrimBox", "/BleedBox", "/ArtBox"] {
        page.remove(key);
    }
    Ok(())
}

fn crop(pdf: &QPdf, page: &QPdfDictionary, [x, y, w, h]: [f64; 4]) -> Result<()> {
    let (m, vw, vh) = view(page)?;
    // From the page as shown (measured from its bottom-left) to the page's own coordinates.
    let own = |vx: f64, vy: f64| (m[0] * vx + m[2] * vy + m[4], m[1] * vx + m[3] * vy + m[5]);
    let (ax, ay) = own(x * vw, (1.0 - y) * vh);
    let (bx, by) = own((x + w).min(1.0) * vw, (1.0 - y - h).max(0.0) * vh);
    set_bounds(pdf, page, [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)])
}

fn fit(pdf: &QPdf, page: &QPdfDictionary, paper: Paper) -> Result<()> {
    let [x0, y0, x1, y1] = bounds(page)?;
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 0.0 || h <= 0.0 {
        return Err(Error::Other("A page has no size".into()));
    }
    // The paper lies the way the page is shown; the page's own axes may be turned.
    let sideways = turn(page) % 180 != 0;
    let shown_wide = if sideways { h > w } else { w > h };
    let (short, long) = paper.points();
    let (new_w, new_h) = if shown_wide != sideways { (long, short) } else { (short, long) };
    if (new_w - w).abs() < 0.5 && (new_h - h).abs() < 0.5 {
        return Ok(());
    }
    let scale = (new_w / w).min(new_h / h);
    let (dx, dy) = ((new_w - scale * w) / 2.0 - scale * x0, (new_h - scale * h) / 2.0 - scale * y0);

    // Scale what the page draws, and keep what was outside the old page out of the margins.
    let content = pdf.new_array();
    content.push(pdf.new_stream(format!(
        "q {scale:.6} 0 0 {scale:.6} {dx:.3} {dy:.3} cm {x0:.3} {y0:.3} {w:.3} {h:.3} re W n\n"
    )));
    match page.get("/Contents") {
        Some(parts) if parts.get_type() == QPdfObjectType::Array => {
            QPdfArray::from(parts).iter().for_each(|part| content.push(part))
        }
        Some(single) => content.push(single),
        None => {}
    }
    content.push(pdf.new_stream("\nQ\n"));
    page.set("/Contents", content);
    set_bounds(pdf, page, [0.0, 0.0, new_w, new_h])?;

    // Links, form fields and comments sit at positions of their own: move those too.
    // ponytail: positions that links jump to inside the document are not adjusted.
    let moved = |object: QPdfObject| move_points(pdf, object, scale, dx, dy);
    if let Some(annotations) = page.get("/Annots").filter(|a| a.get_type() == QPdfObjectType::Array) {
        for annotation in QPdfArray::from(annotations).iter() {
            if annotation.get_type() != QPdfObjectType::Dictionary {
                continue;
            }
            let dict = QPdfDictionary::from(annotation);
            for key in ["/Rect", "/QuadPoints", "/L", "/Vertices", "/CL", "/InkList"] {
                if let Some(points) = dict.get(key) {
                    dict.set(key, moved(points));
                }
            }
        }
    }
    Ok(())
}

/// A list of x y x y ... numbers (or a list of such lists) scaled and shifted.
fn move_points(pdf: &QPdf, object: QPdfObject, scale: f64, dx: f64, dy: f64) -> QPdfObject {
    if object.get_type() != QPdfObjectType::Array {
        return object;
    }
    let out = pdf.new_array();
    for (index, item) in QPdfArray::from(object).iter().enumerate() {
        if item.get_type() == QPdfObjectType::Array {
            out.push(move_points(pdf, item, scale, dx, dy));
        } else {
            let shift = if index % 2 == 0 { dx } else { dy };
            out.push(pdf.new_real(QPdfScalar::from(item).as_f64() * scale + shift, 3));
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::testutil::*;
    use image::RgbaImage;
    use std::path::PathBuf;

    /// A 300 x 400 page that does not start at 0,0, in four coloured quarters, turned by `rotate`.
    fn quarters(dir: &Path, rotate: u32) -> PathBuf {
        let pdf = QPdf::empty();
        let page = pdf.parse_object(&format!("<< /Type /Page /MediaBox [50 60 350 460] /Rotate {rotate} >>")).unwrap();
        let page = QPdfDictionary::from(page.into_indirect());
        page.set(
            "/Contents",
            pdf.new_stream(
                "0.86 0.12 0.12 rg 50 260 150 200 re f 0.12 0.7 0.12 rg 200 260 150 200 re f \
                 0.12 0.12 0.86 rg 50 60 150 200 re f 0.9 0.86 0.12 rg 200 60 150 200 re f",
            ),
        );
        page.set("/Annots", pdf.parse_object("[<< /Subtype /Link /Rect [50 60 200 260] >>]").unwrap());
        pdf.add_page(&page, false).unwrap();
        let path = dir.join(format!("quarters-{rotate}.pdf"));
        pdf.writer().write(&path).unwrap();
        path
    }

    fn drawn(path: &Path) -> RgbaImage {
        test_renderer().page_at_dpi(&Source::plain(path), 0, 72).unwrap()
    }

    fn same_colour(a: &RgbaImage, (ax, ay): (f64, f64), b: &RgbaImage, (bx, by): (f64, f64)) -> bool {
        let at = |img: &RgbaImage, x: f64, y: f64| {
            let p = img.get_pixel((x * f64::from(img.width())) as u32, (y * f64::from(img.height())) as u32).0;
            [p[0], p[1], p[2]]
        };
        close(at(a, ax, ay), at(b, bx, by))
    }

    #[test]
    fn the_kept_part_is_what_was_shown_there_however_the_page_is_turned() {
        let dir = tempfile::tempdir().unwrap();
        let area = [0.1, 0.2, 0.6, 0.5];
        for rotate in [0, 90, 180, 270] {
            let src = quarters(dir.path(), rotate);
            let out = dir.path().join(format!("out-{rotate}.pdf"));
            reshape(&Source::plain(&src), Reshape { area: Some(area), only_page: None, paper: None }, &out).unwrap();
            let (before, after) = (drawn(&src), drawn(&out));
            let expected = (f64::from(before.width()) * area[2], f64::from(before.height()) * area[3]);
            assert!((f64::from(after.width()) - expected.0).abs() <= 1.5, "{rotate}: {} wide", after.width());
            assert!((f64::from(after.height()) - expected.1).abs() <= 1.5, "{rotate}: {} high", after.height());
            // Points spread over the kept part show what the same place showed before.
            for (u, v) in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9), (0.5, 0.3)] {
                let was = (area[0] + u * area[2], area[1] + v * area[3]);
                assert!(same_colour(&after, (u, v), &before, was), "turned {rotate}, at {u} {v}");
            }
        }
    }

    #[test]
    fn one_page_can_be_cropped_alone() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::plain(fixture(dir.path(), "a.pdf", 3));
        let out = dir.path().join("out.pdf");
        let how = Reshape { area: Some([0.0, 0.0, 0.5, 1.0]), only_page: Some(1), paper: None };
        reshape(&src, how, &out).unwrap();
        let widths: Vec<_> = test_renderer().info(&Source::plain(&out)).unwrap().pages.iter().map(|p| p.width).collect();
        assert_eq!(widths, [100.0, 50.5, 102.0]);
        let r = reshape(&src, Reshape { only_page: Some(3), ..how }, &dir.path().join("no.pdf"));
        assert!(matches!(r, Err(Error::NoSuchPage { page: 3, .. })));
    }

    #[test]
    fn pages_are_scaled_onto_the_paper_the_way_they_lie() {
        let dir = tempfile::tempdir().unwrap();
        // Upright 300 x 400, and the same page shown sideways (400 x 300).
        for (rotate, size) in [(0, (595.0, 842.0)), (90, (842.0, 595.0)), (180, (595.0, 842.0)), (270, (842.0, 595.0))] {
            let src = quarters(dir.path(), rotate);
            let out = dir.path().join(format!("a4-{rotate}.pdf"));
            reshape(&Source::plain(&src), Reshape { area: None, only_page: None, paper: Some(Paper::A4) }, &out).unwrap();
            let page = &test_renderer().info(&Source::plain(&out)).unwrap().pages[0];
            assert_eq!((page.width.round(), page.height.round()), size, "turned {rotate}");
            // 300 x 400 fills A4's width and leaves a white band above and below (or beside, sideways).
            let (before, after) = (drawn(&src), drawn(&out));
            let band = (842.0 - 400.0 * 595.28 / 300.0) / 2.0 / 842.0;
            for (u, v) in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
                let inside = band + v * (1.0 - 2.0 * band);
                let now = if rotate % 180 == 0 { (u, inside) } else { (band + u * (1.0 - 2.0 * band), v) };
                assert!(same_colour(&after, now, &before, (u, v)), "turned {rotate}, at {u} {v}");
            }
            let edge = if rotate % 180 == 0 { (0.5, band / 2.0) } else { (band / 2.0, 0.5) };
            let white = after.get_pixel((edge.0 * f64::from(after.width())) as u32, (edge.1 * f64::from(after.height())) as u32).0;
            assert!(white[..3].iter().all(|&c| c > 240), "turned {rotate}: {white:?}");
        }
    }

    #[test]
    fn links_follow_the_page_onto_the_paper() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        let how = Reshape { area: None, only_page: None, paper: Some(Paper::A4) };
        reshape(&Source::plain(quarters(dir.path(), 0)), how, &out).unwrap();
        let pdf = open(&Source::plain(&out)).unwrap();
        let link = QPdfDictionary::from(QPdfArray::from(pdf.get_page(0).unwrap().get("/Annots").unwrap()).get(0).unwrap());
        let rect: Vec<f64> = QPdfArray::from(link.get("/Rect").unwrap()).iter().map(|v| QPdfScalar::from(v).as_f64()).collect();
        // The blue quarter: left half, lower half of the drawn part.
        let scale = 595.28 / 300.0;
        let bottom = (841.89 - 400.0 * scale) / 2.0;
        for (got, want) in rect.iter().zip([0.0, bottom, 150.0 * scale, bottom + 200.0 * scale]) {
            assert!((got - want).abs() < 0.01, "{rect:?}");
        }
    }

    #[test]
    fn a_page_already_that_size_is_left_as_it_is_and_bad_requests_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = QPdf::empty();
        let page = pdf.parse_object("<< /Type /Page /MediaBox [0 0 595.28 841.89] >>").unwrap();
        let page = QPdfDictionary::from(page.into_indirect());
        page.set("/Contents", pdf.new_stream("0 0 10 10 re f"));
        pdf.add_page(&page, false).unwrap();
        let src = dir.path().join("a4.pdf");
        pdf.writer().write(&src).unwrap();
        let out = dir.path().join("out.pdf");
        reshape(&Source::plain(&src), Reshape { area: None, only_page: None, paper: Some(Paper::A4) }, &out).unwrap();
        let page = open(&Source::plain(&out)).unwrap().get_page(0).unwrap();
        assert!(page.get("/Contents").is_none_or(|c| c.get_type() != QPdfObjectType::Array));

        let src = Source::plain(&src);
        let no = dir.path().join("no.pdf");
        for area in [[0.5, 0.0, 0.6, 1.0], [0.0, 0.0, 0.0, 1.0], [-0.1, 0.0, 0.5, 0.5]] {
            let r = reshape(&src, Reshape { area: Some(area), only_page: None, paper: None }, &no);
            assert!(matches!(r, Err(Error::Other(_))), "{area:?}");
        }
        assert!(reshape(&src, Reshape { area: None, only_page: None, paper: None }, &no).is_err());
        assert!(!no.exists());
    }
}
