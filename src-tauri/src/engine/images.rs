//! Images: into a PDF, and from one format to another.
use super::error::{Error, Result};
use super::output::write_atomic;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use qpdf::{QPdf, QPdfDictionary, QPdfObjectLike, QPdfStream};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum PageSize {
    /// The page is exactly the image (1 pixel = 1 point).
    Fit,
    /// 595 x 842 pt.
    A4,
    /// 612 x 792 pt.
    Letter,
}

impl PageSize {
    /// Portrait size in points, or None when the page should simply fit the image.
    fn portrait(self) -> Option<(f64, f64)> {
        match self {
            PageSize::Fit => None,
            PageSize::A4 => Some((595.0, 842.0)),
            PageSize::Letter => Some((612.0, 792.0)),
        }
    }
}

const MARGIN: f64 = 36.0;

fn not_an_image(path: &Path) -> impl Fn(image::ImageError) -> Error + '_ {
    move |_| Error::NotAnImage(path.to_path_buf())
}

fn reader(path: &Path) -> Result<ImageReader<std::io::BufReader<std::fs::File>>> {
    // `open` fails with a plain I/O error when the file is missing or unreadable.
    Ok(ImageReader::open(path)?.with_guessed_format()?)
}

/// True if the file's first bytes say it is a HEIC/HEIF photo, whatever its name says.
fn is_heic(path: &Path) -> Result<bool> {
    use std::io::Read;
    let mut head = [0u8; 12];
    let read = std::fs::File::open(path)?.read(&mut head)?;
    const BRANDS: [&[u8; 4]; 8] = [b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1"];
    Ok(read == 12 && &head[4..8] == b"ftyp" && BRANDS.iter().any(|brand| &head[8..12] == *brand))
}

/// Decodes a HEIC/HEIF photo (the format iPhones save), already turned upright.
fn load_heic(path: &Path) -> Result<DynamicImage> {
    let options = heic_rs::DecodeOptions {
        layout: heic_rs::PixelLayout::Rgb8,
        apply_transforms: true,
        max_pixels: Some(200_000_000),
        ..Default::default()
    };
    let bad = || Error::NotAnImage(path.to_path_buf());
    let decoded = heic_rs::decode(&std::fs::read(path)?, &options).map_err(|_| bad())?;
    RgbImage::from_raw(decoded.width, decoded.height, decoded.data).map(DynamicImage::ImageRgb8).ok_or_else(bad)
}

/// Decodes any supported image and turns it upright (applies its EXIF orientation).
pub fn load_upright(path: &Path) -> Result<DynamicImage> {
    if is_heic(path)? {
        return load_heic(path);
    }
    let mut decoder = reader(path)?.into_decoder().map_err(not_an_image(path))?;
    let orientation = decoder.orientation().map_err(not_an_image(path))?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(not_an_image(path))?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Opaque RGB pixels: anything transparent is shown over white, as on paper.
pub fn flatten_white(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0.map(u32::from);
        let over_white = |c: u32| ((c * a + 255 * (255 - a) + 127) / 255) as u8;
        image::Rgb([over_white(r), over_white(g), over_white(b)])
    })
}

/// How the unit square of a stored image maps onto the unit square of the upright
/// picture, as a PDF matrix [a b c d e f]. PDF image space has its top row at y = 1.
fn upright_matrix(orientation: Orientation) -> [f64; 6] {
    match orientation {
        Orientation::NoTransforms => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        Orientation::FlipHorizontal => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
        Orientation::Rotate180 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
        Orientation::FlipVertical => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
        Orientation::Rotate90FlipH => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
        Orientation::Rotate90 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
        Orientation::Rotate270FlipH => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        Orientation::Rotate270 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
    }
}

fn turns_sideways(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    )
}

/// Fills in what a PDF needs to know about an 8-bit image stream.
fn describe_image(pdf: &QPdf, stream: &QPdfStream, width: u32, height: u32, grey: bool) {
    let dict = stream.get_dictionary();
    dict.set("/Type", pdf.new_name("/XObject"));
    dict.set("/Subtype", pdf.new_name("/Image"));
    dict.set("/Width", pdf.new_integer(width.into()));
    dict.set("/Height", pdf.new_integer(height.into()));
    dict.set("/BitsPerComponent", pdf.new_integer(8));
    dict.set("/ColorSpace", pdf.new_name(if grey { "/DeviceGray" } else { "/DeviceRGB" }));
}

/// The image as a PDF image object, its upright size in pixels, and its orientation.
fn embed(pdf: &QPdf, path: &Path) -> Result<(QPdfStream, f64, f64, Orientation)> {
    if is_heic(path)? {
        // PDF cannot hold HEIC, so the photo is stored as a high-quality JPEG instead.
        let photo = load_heic(path)?.into_rgb8();
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&photo).map_err(not_an_image(path))?;
        let stream = pdf.new_stream(b"");
        stream.replace_data(jpeg, pdf.new_name("/DCTDecode"), pdf.new_null());
        describe_image(pdf, &stream, photo.width(), photo.height(), false);
        return Ok((stream, photo.width().into(), photo.height().into(), Orientation::NoTransforms));
    }
    let reader = reader(path)?;
    let is_jpeg = reader.format() == Some(ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().map_err(not_an_image(path))?;
    let orientation = decoder.orientation().map_err(not_an_image(path))?;
    let (width, height) = decoder.dimensions();
    let color = decoder.color_type();

    let (stream, grey) = if is_jpeg && matches!(color, ColorType::Rgb8 | ColorType::L8) {
        // A JPEG goes in exactly as it is on disk: no quality loss, and no need to hold
        // the decoded photo in memory. The page turns it upright instead.
        drop(decoder);
        let stream = pdf.new_stream(b"");
        stream.replace_data(std::fs::read(path)?, pdf.new_name("/DCTDecode"), pdf.new_null());
        (stream, color == ColorType::L8)
    } else {
        // ponytail: decoded pixels of every non-JPEG image stay in memory until the PDF is
        // written; write page by page if people feed it hundreds of large PNGs.
        let image = DynamicImage::from_decoder(decoder).map_err(not_an_image(path))?;
        if image.color() == ColorType::L8 {
            (pdf.new_stream(image.into_luma8().into_raw()), true)
        } else {
            (pdf.new_stream(flatten_white(&image).into_raw()), false)
        }
    };
    describe_image(pdf, &stream, width, height, grey);

    let (w, h) = if turns_sideways(orientation) { (height, width) } else { (width, height) };
    Ok((stream, w.into(), h.into(), orientation))
}

/// One page per image, in the given order. On A4/Letter the page is turned to match the
/// image, and the image is centred inside a 36 pt margin, never enlarged beyond
/// 1 pixel = 1 point.
pub fn images_to_pdf(images: &[PathBuf], size: PageSize, out: &Path) -> Result<()> {
    if images.is_empty() {
        return Err(Error::Empty);
    }
    let pdf = QPdf::empty();
    for path in images {
        let (image, w, h, orientation) = embed(&pdf, path)?;
        // Page size, and the box (x, y, width, height) the upright image fills on it.
        let (page_w, page_h, x, y, box_w, box_h) = match size.portrait() {
            None => (w, h, 0.0, 0.0, w, h),
            Some((short, long)) => {
                let (page_w, page_h) = if w > h { (long, short) } else { (short, long) };
                let scale = ((page_w - 2.0 * MARGIN) / w).min((page_h - 2.0 * MARGIN) / h).min(1.0);
                let (box_w, box_h) = (w * scale, h * scale);
                (page_w, page_h, (page_w - box_w) / 2.0, (page_h - box_h) / 2.0, box_w, box_h)
            }
        };
        let [a, b, c, d, e, f] = upright_matrix(orientation);
        let content = format!(
            "q {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} cm /Im0 Do Q",
            box_w * a,
            box_h * b,
            box_w * c,
            box_h * d,
            x + box_w * e,
            y + box_h * f
        );
        let xobjects = pdf.new_dictionary();
        xobjects.set("/Im0", &image);
        let resources = pdf.new_dictionary();
        resources.set("/XObject", xobjects);
        let page = QPdfDictionary::from(
            pdf.parse_object(&format!("<< /Type /Page /MediaBox [0 0 {page_w:.3} {page_h:.3}] >>"))?.into_indirect(),
        );
        page.set("/Resources", resources);
        page.set("/Contents", pdf.new_stream(content));
        pdf.add_page(&page, false)?;
    }
    let inputs: Vec<&Path> = images.iter().map(PathBuf::as_path).collect();
    write_atomic(out, &inputs, |tmp| Ok(pdf.writer().write(tmp)?))
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum OutFormat {
    Jpeg,
    Png,
    Webp,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ConvertOptions {
    pub format: OutFormat,
    /// 1 to 100; used for JPEG only.
    pub quality: u8,
    /// Longest side limit in pixels. Never enlarges.
    pub max_side: Option<u32>,
}

/// Writes `src` as another format, upright, optionally scaled down.
pub fn convert_image(src: &Path, opts: ConvertOptions, out: &Path) -> Result<()> {
    if opts.max_side == Some(0) {
        return Err(Error::Other("Longest side must be at least 1 pixel".into()));
    }
    let image = load_upright(src)?;
    let image = match opts.max_side {
        Some(side) if image.width().max(image.height()) > side => image.resize(side, side, FilterType::Lanczos3),
        _ => image,
    };
    let failed = |e: image::ImageError| Error::Other(format!("Could not write the image: {e}"));
    write_atomic(out, &[src], |tmp| {
        let mut file = std::io::BufWriter::new(std::fs::File::create(tmp)?);
        match opts.format {
            // JPEG has no transparency: show the picture over white.
            OutFormat::Jpeg => JpegEncoder::new_with_quality(&mut file, opts.quality.clamp(1, 100))
                .encode_image(&flatten_white(&image))
                .map_err(failed)?,
            OutFormat::Png => image.write_to(&mut file, ImageFormat::Png).map_err(failed)?,
            // ponytail: the image crate writes lossless WebP only, so WebP files are large;
            // add the webp crate (libwebp) if lossy WebP is requested.
            OutFormat::Webp => {
                let eight_bit = if image.color().has_alpha() {
                    DynamicImage::ImageRgba8(image.to_rgba8())
                } else {
                    DynamicImage::ImageRgb8(image.to_rgb8())
                };
                eight_bit.write_to(&mut file, ImageFormat::WebP).map_err(failed)?
            }
        }
        Ok(std::io::Write::flush(&mut file)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render::test_renderer;
    use crate::engine::source::Source;
    use crate::engine::testutil::*;

    fn rgb(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
        let p = img.get_pixel(x, y).0;
        [p[0], p[1], p[2]]
    }

    #[test]
    fn one_page_per_image_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = fixture_png(dir.path(), "a.png", 100, 50, [9, 9, 9, 255]);
        let b = fixture_png(dir.path(), "b.png", 30, 60, [9, 9, 9, 255]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[a, b], PageSize::Fit, &out).unwrap();
        let info = test_renderer().info(&Source::plain(&out)).unwrap();
        let sizes: Vec<_> = info.pages.iter().map(|p| (p.width, p.height)).collect();
        assert_eq!(sizes, [(100.0, 50.0), (30.0, 60.0)]);
    }

    #[test]
    fn load_upright_applies_exif_orientation() {
        let dir = tempfile::tempdir().unwrap();
        // Orientation 6: turn a quarter clockwise to display. Stored left edge ends up on top.
        let img = load_upright(&fixture_jpeg_exif(dir.path(), "a.jpg", 6)).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (20, 40));
        assert!(close(rgb(&img, 15, 5), RED), "{:?}", rgb(&img, 15, 5));
        assert!(close(rgb(&img, 5, 5), BLUE));
        assert!(close(rgb(&img, 15, 35), GREEN));
        assert!(close(rgb(&img, 5, 35), YELLOW));
    }

    #[test]
    fn every_exif_orientation_lands_upright_in_the_pdf() {
        // Phone photos are embedded untouched and turned by the page, so the PDF must
        // draw exactly what a decoder that honours EXIF would show.
        let dir = tempfile::tempdir().unwrap();
        for orientation in 1..=8 {
            let path = fixture_jpeg_exif(dir.path(), &format!("o{orientation}.jpg"), orientation);
            let upright = load_upright(&path).unwrap().to_rgba8();
            let out = dir.path().join(format!("o{orientation}.pdf"));
            images_to_pdf(&[path], PageSize::Fit, &out).unwrap();
            let drawn = test_renderer().page_image(&Source::plain(&out), 0, upright.width()).unwrap();
            assert_eq!((drawn.width(), drawn.height()), (upright.width(), upright.height()), "orientation {orientation}");
            let (w, h) = (upright.width(), upright.height());
            for (x, y) in [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)] {
                assert!(
                    close(rgb(&drawn, x, y), rgb(&upright, x, y)),
                    "orientation {orientation} at ({x},{y}): drew {:?}, expected {:?}",
                    rgb(&drawn, x, y),
                    rgb(&upright, x, y)
                );
            }
        }
    }

    #[test]
    fn jpeg_is_embedded_without_reencoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture_jpeg_exif(dir.path(), "a.jpg", 6);
        let original = std::fs::read(&path).unwrap();
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[path], PageSize::A4, &out).unwrap();
        let pdf = std::fs::read(&out).unwrap();
        assert!(pdf.windows(original.len()).any(|w| w == original), "JPEG bytes not found verbatim in the PDF");
    }

    #[test]
    fn a4_picks_landscape_for_wide_image() {
        let dir = tempfile::tempdir().unwrap();
        let wide = fixture_png(dir.path(), "w.png", 2000, 1000, [9, 9, 9, 255]);
        let tall = fixture_png(dir.path(), "t.png", 1000, 2000, [9, 9, 9, 255]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[wide, tall], PageSize::A4, &out).unwrap();
        let info = test_renderer().info(&Source::plain(&out)).unwrap();
        assert_eq!((info.pages[0].width, info.pages[0].height), (842.0, 595.0));
        assert_eq!((info.pages[1].width, info.pages[1].height), (595.0, 842.0));
    }

    #[test]
    fn large_image_is_scaled_down_inside_the_margin() {
        let dir = tempfile::tempdir().unwrap();
        let big = fixture_png(dir.path(), "b.png", 2000, 1000, [220, 30, 30, 255]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[big], PageSize::A4, &out).unwrap();
        // Landscape A4, 842 x 595. Image fits the 770 pt wide area: 770 x 385, centred.
        let page = test_renderer().page_at_dpi(&Source::plain(&out), 0, 72).unwrap();
        assert_eq!(rgb(&page, 421, 297), [220, 30, 30]);
        assert_eq!(rgb(&page, 40, 297), [220, 30, 30], "just inside the left margin");
        assert_eq!(rgb(&page, 30, 297), [255, 255, 255], "inside the margin stays white");
        assert_eq!(rgb(&page, 421, 100), [255, 255, 255], "above the image stays white");
    }

    #[test]
    fn a4_does_not_upscale_small_image() {
        let dir = tempfile::tempdir().unwrap();
        let small = fixture_png(dir.path(), "s.png", 100, 100, [220, 30, 30, 255]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[small], PageSize::A4, &out).unwrap();
        let page = test_renderer().page_at_dpi(&Source::plain(&out), 0, 72).unwrap();
        let (cx, cy) = (page.width() / 2, page.height() / 2);
        assert_eq!(rgb(&page, cx, cy), [220, 30, 30]);
        assert_eq!(rgb(&page, cx + 40, cy + 40), [220, 30, 30]);
        assert_eq!(rgb(&page, cx + 80, cy), [255, 255, 255]);
    }

    #[test]
    fn letter_size() {
        let dir = tempfile::tempdir().unwrap();
        let tall = fixture_png(dir.path(), "t.png", 10, 20, [9, 9, 9, 255]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[tall], PageSize::Letter, &out).unwrap();
        let info = test_renderer().info(&Source::plain(&out)).unwrap();
        assert_eq!((info.pages[0].width, info.pages[0].height), (612.0, 792.0));
    }

    #[test]
    fn transparent_png_gets_white_background() {
        let dir = tempfile::tempdir().unwrap();
        let clear = fixture_png(dir.path(), "c.png", 50, 50, [0, 0, 0, 0]);
        let half = fixture_png(dir.path(), "h.png", 50, 50, [0, 0, 0, 128]);
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[clear, half], PageSize::Fit, &out).unwrap();
        let r = test_renderer();
        assert_eq!(rgb(&r.page_image(&Source::plain(&out), 0, 50).unwrap(), 25, 25), [255, 255, 255]);
        let grey = rgb(&r.page_image(&Source::plain(&out), 1, 50).unwrap(), 25, 25);
        assert!(grey.iter().all(|c| (120..=135).contains(c)), "{grey:?}");
    }

    #[test]
    fn grey_png_stays_grey() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("g.png");
        image::GrayImage::from_pixel(20, 20, image::Luma([77])).save(&path).unwrap();
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[path], PageSize::Fit, &out).unwrap();
        assert_eq!(rgb(&test_renderer().page_image(&Source::plain(&out), 0, 20).unwrap(), 10, 10), [77, 77, 77]);
    }

    #[test]
    fn unreadable_image_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let good = fixture_png(dir.path(), "a.png", 10, 10, [9, 9, 9, 255]);
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, "not an image").unwrap();
        let out = dir.path().join("out.pdf");
        let r = images_to_pdf(&[good, bad.clone()], PageSize::Fit, &out);
        assert!(matches!(&r, Err(Error::NotAnImage(p)) if *p == bad), "{r:?}");
        assert!(!out.exists());
    }

    #[test]
    fn missing_image_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let r = images_to_pdf(&[dir.path().join("gone.png")], PageSize::Fit, &dir.path().join("out.pdf"));
        assert!(matches!(r, Err(Error::Io(_))), "{r:?}");
    }

    #[test]
    fn empty_list() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(images_to_pdf(&[], PageSize::Fit, &dir.path().join("out.pdf")), Err(Error::Empty)));
    }

    fn opts(format: OutFormat) -> ConvertOptions {
        ConvertOptions { format, quality: 85, max_side: None }
    }
    fn format_of(path: &Path) -> Option<ImageFormat> {
        ImageReader::open(path).unwrap().with_guessed_format().unwrap().format()
    }

    #[test]
    fn png_to_jpeg_flattens_alpha_on_white() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 40, 30, [0, 0, 0, 0]);
        let out = dir.path().join("a.jpg");
        convert_image(&src, opts(OutFormat::Jpeg), &out).unwrap();
        assert_eq!(format_of(&out), Some(ImageFormat::Jpeg));
        let img = image::open(&out).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (40, 30));
        assert!(close(rgb(&img, 2, 2), [255, 255, 255]), "{:?}", rgb(&img, 2, 2));
    }

    #[test]
    fn jpeg_to_png_keeps_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_jpeg_exif(dir.path(), "a.jpg", 1);
        let out = dir.path().join("a.png");
        convert_image(&src, opts(OutFormat::Png), &out).unwrap();
        assert_eq!(format_of(&out), Some(ImageFormat::Png));
        assert_eq!(image::image_dimensions(&out).unwrap(), (40, 20));
    }

    #[test]
    fn png_to_png_keeps_transparency() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 10, 10, [10, 20, 30, 128]);
        let out = dir.path().join("b.png");
        convert_image(&src, opts(OutFormat::Png), &out).unwrap();
        assert_eq!(image::open(&out).unwrap().to_rgba8().get_pixel(5, 5).0, [10, 20, 30, 128]);
    }

    #[test]
    fn exif_orientation_is_baked_in() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_jpeg_exif(dir.path(), "a.jpg", 6);
        let out = dir.path().join("b.jpg");
        convert_image(&src, opts(OutFormat::Jpeg), &out).unwrap();
        assert_eq!(image::image_dimensions(&out).unwrap(), (20, 40));
        let mut decoder = ImageReader::open(&out).unwrap().into_decoder().unwrap();
        assert_eq!(decoder.orientation().unwrap(), Orientation::NoTransforms);
        // Stored left edge (red over blue) is now the top edge.
        let img = image::open(&out).unwrap().to_rgba8();
        assert!(close(rgb(&img, 15, 5), RED));
        assert!(close(rgb(&img, 5, 35), YELLOW));
    }

    #[test]
    fn max_side_downscales_keeping_ratio() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 4000, 2000, [9, 9, 9, 255]);
        let out = dir.path().join("b.png");
        convert_image(&src, ConvertOptions { max_side: Some(1000), ..opts(OutFormat::Png) }, &out).unwrap();
        assert_eq!(image::image_dimensions(&out).unwrap(), (1000, 500));
    }

    #[test]
    fn max_side_never_upscales() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 400, 200, [9, 9, 9, 255]);
        let out = dir.path().join("b.png");
        convert_image(&src, ConvertOptions { max_side: Some(1000), ..opts(OutFormat::Png) }, &out).unwrap();
        assert_eq!(image::image_dimensions(&out).unwrap(), (400, 200));
    }

    #[test]
    fn webp_output_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 12, 8, [10, 200, 30, 255]);
        let out = dir.path().join("a.webp");
        convert_image(&src, opts(OutFormat::Webp), &out).unwrap();
        assert_eq!(format_of(&out), Some(ImageFormat::WebP));
        assert_eq!(image::open(&out).unwrap().to_rgba8().get_pixel(3, 3).0, [10, 200, 30, 255]);
    }

    #[test]
    fn lower_quality_is_smaller() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("n.jpg");
        std::fs::write(&src, noisy_jpeg(300, 200)).unwrap();
        let (low, high) = (dir.path().join("low.jpg"), dir.path().join("high.jpg"));
        convert_image(&src, ConvertOptions { quality: 40, ..opts(OutFormat::Jpeg) }, &low).unwrap();
        convert_image(&src, ConvertOptions { quality: 90, ..opts(OutFormat::Jpeg) }, &high).unwrap();
        assert!(std::fs::metadata(&low).unwrap().len() < std::fs::metadata(&high).unwrap().len());
    }

    #[test]
    fn convert_output_equal_to_input_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let src = fixture_png(dir.path(), "a.png", 10, 10, [9, 9, 9, 255]);
        let before = std::fs::read(&src).unwrap();
        let r = convert_image(&src, opts(OutFormat::Png), &src);
        assert!(matches!(r, Err(Error::OutputIsInput(_))), "{r:?}");
        assert_eq!(std::fs::read(&src).unwrap(), before);
    }

    #[test]
    fn convert_unreadable_image() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.jpg");
        std::fs::write(&bad, "nope").unwrap();
        let out = dir.path().join("b.png");
        assert!(matches!(convert_image(&bad, opts(OutFormat::Png), &out), Err(Error::NotAnImage(_))));
        assert!(!out.exists());
    }

    #[test]
    fn heic_photo_loads() {
        let dir = tempfile::tempdir().unwrap();
        let img = load_upright(&fixture_heic(dir.path(), "IMG_0001.HEIC")).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (256, 128));
        assert!(close(rgb(&img, 60, 30), RED), "{:?}", rgb(&img, 60, 30));
        assert!(close(rgb(&img, 190, 30), GREEN));
        assert!(close(rgb(&img, 60, 100), BLUE));
        assert!(close(rgb(&img, 190, 100), YELLOW));
    }

    #[test]
    fn heic_is_recognised_by_content_not_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let img = load_upright(&fixture_heic(dir.path(), "renamed.jpg")).unwrap();
        assert_eq!((img.width(), img.height()), (256, 128));
    }

    #[test]
    fn broken_heic_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.heic");
        std::fs::write(&bad, "not a photo").unwrap();
        assert!(matches!(load_upright(&bad), Err(Error::NotAnImage(p)) if p == bad));
        // A real header followed by nothing useful.
        let cut = dir.path().join("cut.heic");
        let whole = std::fs::read(fixture_heic(dir.path(), "whole.heic")).unwrap();
        std::fs::write(&cut, &whole[..60]).unwrap();
        assert!(matches!(load_upright(&cut), Err(Error::NotAnImage(_))));
    }

    #[test]
    fn heic_goes_into_a_pdf_as_a_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.pdf");
        images_to_pdf(&[fixture_heic(dir.path(), "a.heic")], PageSize::Fit, &out).unwrap();
        let src = Source::plain(&out);
        let info = test_renderer().info(&src).unwrap();
        assert_eq!((info.pages[0].width, info.pages[0].height), (256.0, 128.0));
        let page = test_renderer().page_image(&src, 0, 256).unwrap();
        assert!(close(rgb(&page, 60, 30), RED) && close(rgb(&page, 190, 100), YELLOW), "{:?}", rgb(&page, 60, 30));
        // Stored compressed, not as raw pixels.
        assert!(std::fs::read(&out).unwrap().windows(10).any(|w| w == b"/DCTDecode"));
    }

    #[test]
    fn heic_converts_to_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("a.jpg");
        convert_image(&fixture_heic(dir.path(), "a.heic"), opts(OutFormat::Jpeg), &out).unwrap();
        assert_eq!(format_of(&out), Some(ImageFormat::Jpeg));
        assert_eq!(image::image_dimensions(&out).unwrap(), (256, 128));
    }
}
