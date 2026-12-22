//! Validate uploads before keeping them, and optionally fit them into a JPEG budget.

use image::{
    codecs::jpeg::JpegEncoder, imageops, DynamicImage, ImageDecoder, ImageFormat, ImageReader,
    Limits, Rgb, RgbImage,
};
use std::io::Cursor;

const MAX_INPUT: usize = 24 * 1024 * 1024;
const MAX_SIDE: u32 = 12_000;
const MAX_PIXELS: u64 = 32_000_000;
const MAX_DECODED: u64 = 128 * 1024 * 1024;

#[derive(Debug)]
pub struct Photo {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    /// Display dimensions after applying EXIF orientation.
    pub width: u32,
    pub height: u32,
}

fn decode(data: &[u8]) -> Result<(DynamicImage, &'static str), String> {
    if data.len() > MAX_INPUT {
        return Err("This photo exceeds 24 MiB.".into());
    }
    let (format, mime) = match image::guess_format(data) {
        Ok(ImageFormat::Jpeg) => (ImageFormat::Jpeg, "image/jpeg"),
        Ok(ImageFormat::Png) => (ImageFormat::Png, "image/png"),
        Ok(ImageFormat::WebP) => (ImageFormat::WebP, "image/webp"),
        _ => return Err("Choose a JPEG, PNG or WebP photo.".into()),
    };
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "Invalid photo or dimensions over 12,000 px.")?;
    let (w, h) = decoder.dimensions();
    // Some codecs treat max_alloc as a hint. Check the output before allocating.
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > MAX_PIXELS
        || decoder.total_bytes() > MAX_DECODED
    {
        return Err("Photo too large. Try a smaller image (up to 32 MP, 128 MiB decoded).".into());
    }
    let orientation = decoder
        .orientation()
        .map_err(|_| "Invalid image metadata.")?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| "Cannot read this photo.")?;
    image.apply_orientation(orientation);
    Ok((image, mime))
}

// JPEG and CF_DIB use opaque pixels. Transparent parts should look like paper.
fn flatten(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let rgba = image.into_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |channel| {
            let alpha = u32::from(a);
            ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        };
        Rgb([mix(r), mix(g), mix(b)])
    })
}

#[cfg(any(windows, test))]
pub(crate) fn clipboard_pixels(data: &[u8]) -> Result<RgbImage, String> {
    decode(data).map(|(image, _)| flatten(image))
}

fn jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(image)
        .map_err(|_| "Cannot encode the photo as JPEG.")?;
    Ok(bytes)
}

fn smaller(image: &RgbImage, scale: f64) -> RgbImage {
    let scaled = |d: u32| ((f64::from(d) * scale).round() as u32).max(1);
    imageops::thumbnail(image, scaled(image.width()), scaled(image.height()))
}

fn fit(mut image: RgbImage, budget: usize) -> Result<Photo, String> {
    // Skip repeated full-resolution encodes for camera photos with tiny budgets.
    let pixels = f64::from(image.width()) * f64::from(image.height());
    let max_pixels = budget as f64 * 8.0;
    if pixels > max_pixels {
        image = smaller(&image, (max_pixels / pixels).sqrt());
    }
    loop {
        // Keep the aspect ratio and a quality floor. Reduce dimensions when even
        // the lowest acceptable quality misses the target, then try again.
        let mut bytes = jpeg(&image, 60)?;
        if bytes.len() > budget {
            let factor = (0.85 * budget as f64 / bytes.len() as f64).sqrt().min(0.85);
            image = smaller(&image, factor);
            continue;
        }
        let (mut low, mut high) = (61_u8, 93_u8);
        while low <= high {
            let mid = low + (high - low) / 2;
            let candidate = jpeg(&image, mid)?;
            if candidate.len() <= budget {
                bytes = candidate;
                low = mid + 1;
            } else {
                high = mid - 1;
            }
        }
        return Ok(Photo {
            bytes,
            mime: "image/jpeg",
            width: image.width(),
            height: image.height(),
        });
    }
}

/// An original keeps its exact bytes, including metadata. A requested target
/// creates a fresh JPEG with orientation applied and a decimal KB ceiling.
pub fn prepare(data: &[u8], target_kb: Option<u32>) -> Result<Photo, String> {
    if !matches!(target_kb, None | Some(100 | 200 | 500 | 1000)) {
        return Err("Choose original, 100, 200, 500 or 1000 KB.".into());
    }
    let (image, mime) = decode(data)?;
    match target_kb {
        None => Ok(Photo {
            bytes: data.to_vec(),
            mime,
            width: image.width(),
            height: image.height(),
        }),
        Some(kb) => fit(flatten(image), kb as usize * 1000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn validates_pixels_and_preserves_original_bytes() {
        let image = DynamicImage::new_rgb8(21, 13);
        for (format, mime) in [
            (ImageFormat::Jpeg, "image/jpeg"),
            (ImageFormat::Png, "image/png"),
            (ImageFormat::WebP, "image/webp"),
        ] {
            let data = encoded(&image, format);
            let original = prepare(&data, None).unwrap();
            assert_eq!(original.bytes, data);
            assert_eq!(original.mime, mime);
            assert_eq!((original.width, original.height), (21, 13));
            assert!(prepare(&data[..12], None).is_err());
        }
        let wide = DynamicImage::new_rgb8(MAX_SIDE + 1, 1);
        assert!(prepare(&encoded(&wide, ImageFormat::Png), None).is_err());
        assert!(prepare(b"not an image", None).is_err());
    }

    #[test]
    fn noisy_image_fits_decimal_budget_and_keeps_shape() {
        let mut state = 42_u32;
        let noise = RgbImage::from_fn(600, 400, |_, _| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, _] = state.to_le_bytes();
            Rgb([r, g, b])
        });
        let data = encoded(&noise.into(), ImageFormat::Png);
        assert!(data.len() > 100_000);
        assert!(prepare(&data, Some(0)).is_err());
        let photo = prepare(&data, Some(100)).unwrap();
        assert_eq!(photo.mime, "image/jpeg");
        assert!(photo.bytes.len() <= 100_000);
        assert!((f64::from(photo.width) / f64::from(photo.height) - 1.5).abs() < 0.02);
        let decoded = image::load_from_memory(&photo.bytes).unwrap();
        assert_eq!(
            (decoded.width(), decoded.height()),
            (photo.width, photo.height)
        );
    }

    #[test]
    fn rotated_jpeg_displays_upright_in_clipboard_and_export() {
        let pixels = RgbImage::from_fn(32, 16, |x, _| {
            if x < 16 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let mut data = jpeg(&pixels, 90).unwrap();
        // EXIF IFD0 orientation = 6 (90 degrees clockwise).
        let app1 = b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        data.splice(2..2, app1.iter().copied());
        let original = prepare(&data, None).unwrap();
        assert_eq!((original.width, original.height), (16, 32));
        assert_eq!(original.bytes, data);
        let compressed = prepare(&data, Some(200)).unwrap();
        for from in [&data, &compressed.bytes] {
            let image = clipboard_pixels(from).unwrap();
            assert_eq!(image.dimensions(), (16, 32));
            assert!(image.get_pixel(8, 4)[0] > 220);
            assert!(image.get_pixel(8, 28)[2] > 220);
        }
    }

    #[test]
    fn transparent_pixels_are_composited_on_white() {
        let image = RgbaImage::from_pixel(2, 2, Rgba([255, 0, 0, 128]));
        assert_eq!(flatten(image.into()).get_pixel(0, 0).0, [255, 127, 127]);
    }
}
