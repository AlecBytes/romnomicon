//! Boot logos for MinUI's Bootlogo paks.
//!
//! The kit keeps each logo upright (after the owner's rotation). Each device's
//! image is fitted into its landscape frame on black, then rotated to the way
//! the screen is mounted: the stock Miyoo Mini Plus `image1.jpg` is upside down
//! and the stock Miyoo Mini Flip `bootlogo.bmp` is a portrait image turned 90°
//! anticlockwise.
use super::{BootLogoSpec, LogoFormat};
use image::{imageops::FilterType, DynamicImage, ImageFormat, ImageReader, Limits, RgbImage};
use std::io::{Cursor, Write};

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
    let bytes = match spec.format {
        LogoFormat::Jpeg => {
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
                .encode_image(&turned)
                .map_err(describe)?;
            out
        }
        LogoFormat::Bmp => bmp(&turned),
    };
    if let Some(limit) = spec.gzip_limit {
        let compressed = gzip_size(&bytes)?;
        if compressed > limit {
            return Err(format!(
                "Too detailed for this device: the Bootlogo tool accepts at most {limit} bytes compressed, and this image compresses to {compressed}. Use a simpler image with large areas of one color."
            ));
        }
    }
    Ok(bytes)
}

/// A small upright PNG preview.
pub(crate) fn thumbnail(upright: &DynamicImage) -> Result<Vec<u8>, String> {
    let small = upright.resize(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT, FilterType::Triangle);
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png).map_err(describe)?;
    Ok(out.into_inner())
}

/// A bottom-up 32-bit BI_BITFIELDS bitmap with the same header layout as the
/// stock Miyoo Mini Flip `bootlogo.bmp` (a 56-byte info header with an alpha mask).
fn bmp(image: &RgbImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let pixels = width as usize * height as usize * 4;
    let image_size = pixels + 2;
    let offset = 14 + 56;
    let mut out = Vec::with_capacity(offset + image_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((offset + image_size) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(&56u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(image_size as u32).to_le_bytes());
    out.extend_from_slice(&11811i32.to_le_bytes());
    out.extend_from_slice(&11811i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        out.extend_from_slice(&mask.to_le_bytes());
    }
    for y in (0..height).rev() {
        for x in 0..width {
            let [r, g, b] = image.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, 0xFF]);
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// The size `gzip` (default level) would produce, as the Mini Flip pak measures it.
fn gzip_size(bytes: &[u8]) -> Result<u64, String> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).map_err(describe)?;
    Ok(encoder.finish().map_err(describe)?.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minui::device;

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
        let bytes = render(&marked(752, 560), spec).unwrap();
        let image = decode(&bytes).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (752, 560));
        // The white corner moves from top-left to bottom-right.
        assert!(image.get_pixel(740, 550).0[0] > 200);
        assert!(image.get_pixel(10, 10).0[0] < 50);
    }

    #[test]
    fn mini_flip_logo_is_portrait_bitmap_within_limit() {
        let spec = &device("miyoo-mini-flip").unwrap().boot_logo;
        let bytes = render(&marked(1600, 1200), spec).unwrap();
        assert_eq!(&bytes[..2], b"BM");
        assert_eq!(bytes.len(), 1_228_872);
        assert_eq!(i32::from_le_bytes(bytes[18..22].try_into().unwrap()), 480);
        assert_eq!(i32::from_le_bytes(bytes[22..26].try_into().unwrap()), 640);
        // Turned anticlockwise, the upright top-left corner becomes the bottom-left.
        // Rows are stored bottom-up, so the first stored pixel is the bottom-left one.
        assert_eq!(&bytes[70..74], &[255, 255, 255, 255]);
    }

    #[test]
    fn detailed_mini_flip_logo_is_refused() {
        let spec = &device("miyoo-mini-flip").unwrap().boot_logo;
        let mut seed = 1u32;
        let noise = DynamicImage::ImageRgb8(RgbImage::from_fn(640, 480, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = seed.to_le_bytes();
            image::Rgb([a, b, c])
        }));
        assert!(render(&noise, spec).unwrap_err().contains("Too detailed"));
    }

    #[test]
    fn fitting_letterboxes_other_aspect_ratios() {
        let framed = fit(&DynamicImage::ImageRgb8(RgbImage::from_pixel(100, 100, image::Rgb([255, 0, 0]))), 752, 560);
        assert_eq!(framed.get_pixel(376, 280).0, [255, 0, 0]);
        assert_eq!(framed.get_pixel(5, 280).0, [0, 0, 0]);
    }
}
