//! Boot logos for MinUI's Bootlogo paks.
//!
//! The kit keeps each logo upright (after the owner's rotation). Each device's
//! image is fitted into its frame on black, then rotated to the way the screen
//! is mounted: the Miyoo Mini Plus and Mini Flip both run MinUI's `miyoomini`
//! Bootlogo pak, which flashes an upside-down `logo.jpg` (like the stock
//! `image1.jpg`).
use super::BootLogoSpec;
use image::{imageops::FilterType, DynamicImage, ImageFormat, ImageReader, Limits, RgbImage};
use std::io::Cursor;

/// Source images are refused above this size.
pub(crate) const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const THUMBNAIL_WIDTH: u32 = 200;
const THUMBNAIL_HEIGHT: u32 = 150;

fn describe(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(crate) fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    let format = image::guess_format(bytes).map_err(|_| "Use a PNG, JPEG or WebP image.".to_owned())?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP) {
        return Err("Use a PNG, JPEG or WebP image.".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(describe)
}

/// Rotates an image clockwise by a multiple of 90 degrees.
pub(crate) fn rotate(image: DynamicImage, degrees: u16) -> DynamicImage {
    match degrees % 360 {
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        _ => image,
    }
}

/// The upright image fitted into `width`×`height` on black, keeping its aspect ratio.
fn fit(upright: &DynamicImage, width: u32, height: u32) -> RgbImage {
    let rgb = if upright.width() == width && upright.height() == height {
        upright.to_rgb8()
    } else {
        upright.resize(width, height, FilterType::Lanczos3).to_rgb8()
    };
    let mut canvas = RgbImage::new(width, height);
    let x = (width - rgb.width()) / 2;
    let y = (height - rgb.height()) / 2;
    image::imageops::overlay(&mut canvas, &rgb, i64::from(x), i64::from(y));
    canvas
}

/// The device file for an upright logo.
pub(crate) fn render(upright: &DynamicImage, spec: &BootLogoSpec) -> Result<Vec<u8>, String> {
    let framed = DynamicImage::ImageRgb8(fit(upright, spec.width, spec.height));
    let turned = rotate(framed, spec.rotation).to_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
        .encode_image(&turned)
        .map_err(describe)?;
    Ok(bytes)
}

/// A menu image (`.res/Collections.png`, `.res/Recently Played.png`) fitted
/// inside `width`×`height`, never enlarged, keeping transparency.
pub(crate) fn menu_image(upright: &DynamicImage, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let fitted = if upright.width() <= width && upright.height() <= height {
        upright.to_rgba8()
    } else {
        upright.resize(width, height, FilterType::Lanczos3).to_rgba8()
    };
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(fitted).write_to(&mut out, ImageFormat::Png).map_err(describe)?;
    Ok(out.into_inner())
}

/// A small upright PNG preview.
pub(crate) fn thumbnail(upright: &DynamicImage) -> Result<Vec<u8>, String> {
    let small = upright.resize(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT, FilterType::Triangle);
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png).map_err(describe)?;
    Ok(out.into_inner())
}

/// The Bootlogo pak's `launch.sh` with its firmware version check commented out,
/// or `None` when the script has no active check (already edited, or unknown).
/// The stock pak refuses any firmware newer than `SUPPORTED_VERSION`
/// (`if [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then … fi`), which current
/// Miyoo firmware is; commenting the block out is the owner's working edit
/// (2026-12-09). Only that block changes, and line endings are kept.
pub(crate) fn without_version_check(script: &str) -> Option<String> {
    let mut out = String::with_capacity(script.len() + 16);
    let mut inside = false;
    let mut found = false;
    for line in script.split_inclusive('\n') {
        let code = line.trim();
        if !found && code.starts_with("if [") && code.contains("$MIYOO_VERSION") && code.contains("$SUPPORTED_VERSION") {
            inside = true;
            found = true;
        }
        if inside {
            out.push_str("# ");
            if code == "fi" {
                inside = false;
            }
        }
        out.push_str(line);
    }
    (found && !inside).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minui::device;

    #[test]
    fn comments_out_only_the_bootlogo_version_check() {
        let stock = "#!/bin/sh\n\ncd $(dirname \"$0\")\n\n{\n\nSUPPORTED_VERSION=\"202304280000\" # note\nif [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then\n\techo \"Unknown firmware version. Aborted.\"\n\texit 1\nfi\n\n./logoread.elf\n\nif [ -f ./logo.jpg ]; then\n\tcp ./logo.jpg ./image1.jpg\nfi\n";
        let edited = without_version_check(stock).unwrap();
        assert!(edited.contains("SUPPORTED_VERSION=\"202304280000\" # note\n# if [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then\n# \techo \"Unknown firmware version. Aborted.\"\n# \texit 1\n# fi\n\n./logoread.elf\n\nif [ -f ./logo.jpg ]; then\n\tcp"));
        assert_eq!(edited.len(), stock.len() + 8);
        assert_eq!(without_version_check(&edited), None);
        assert_eq!(without_version_check("#!/bin/sh\n./logowrite.elf\n"), None);
        // CRLF scripts keep their line endings; an unclosed block is left alone.
        let crlf = stock.replace('\n', "\r\n");
        assert!(without_version_check(&crlf).unwrap().contains("# fi\r\n"));
        assert_eq!(without_version_check("if [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then\n\texit 1\n"), None);
    }

    /// An upright test image: white in the top-left quarter, black elsewhere.
    fn marked(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |x, y| {
            if x < width / 2 && y < height / 2 {
                image::Rgb([255, 255, 255])
            } else {
                image::Rgb([0, 0, 0])
            }
        }))
    }

    #[test]
    fn mini_plus_logo_is_upside_down_jpeg() {
        let spec = &device("miyoo-mini-plus").unwrap().boot_logo;
        let bytes = render(&marked(640, 480), spec).unwrap();
        let image = decode(&bytes).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (640, 480));
        // The white corner moves from top-left to bottom-right.
        assert!(image.get_pixel(630, 470).0[0] > 200);
        assert!(image.get_pixel(10, 10).0[0] < 50);
    }

    #[test]
    fn mini_flip_logo_fills_its_larger_frame_upside_down() {
        let spec = &device("miyoo-mini-flip").unwrap().boot_logo;
        let bytes = render(&marked(1600, 1200), spec).unwrap();
        let image = decode(&bytes).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (752, 560));
        assert!(image.get_pixel(740, 550).0[0] > 200);
        assert!(image.get_pixel(10, 10).0[0] < 50);
    }

    #[test]
    fn menu_images_shrink_to_the_screen_but_never_grow() {
        let tall = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(420, 560, image::Rgba([1, 2, 3, 0])));
        let plus = decode(&menu_image(&tall, 640, 480).unwrap()).unwrap();
        assert_eq!((plus.width(), plus.height()), (360, 480));
        assert_eq!(plus.to_rgba8().get_pixel(10, 10).0[3], 0, "transparency is kept");
        let flip = decode(&menu_image(&tall, 752, 560).unwrap()).unwrap();
        assert_eq!((flip.width(), flip.height()), (420, 560));
    }

    #[test]
    fn fitting_letterboxes_other_aspect_ratios() {
        let framed = fit(&DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 100, image::Rgb([255, 0, 0]))), 752, 560);
        assert_eq!(framed.get_pixel(376, 280).0, [255, 0, 0]);
        assert_eq!(framed.get_pixel(5, 280).0, [0, 0, 0]);
    }
}
