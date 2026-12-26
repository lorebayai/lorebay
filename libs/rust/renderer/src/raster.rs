use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageError};
use typed_builder::TypedBuilder;

use crate::pack::Pack;

/// The default of the renderer's `output.jpeg_quality`, and the quality of the server's own previews.
pub const JPEG_QUALITY: u8 = 82;
pub(crate) const STILL_MAX_ASPECT: u32 = 2;
// Fixed: the server, the page and stored stills rely on these widths.
pub(crate) const STILL_WIDTH: u32 = 960;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Encoded {
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
}

/// Adds the parts `240`, `480` and `960`, each that many px wide and drawn by `encoder`, from the picture's top, at
/// most twice as tall as wide; a narrower picture is enlarged. Returns the largest part's width and height.
pub fn add_still(
    pack: &mut Pack,
    image: DynamicImage,
    encoder: impl Fn(&DynamicImage) -> Result<Encoded, ImageError>,
) -> Result<(u32, u32), ImageError> {
    let mut base = crop_still(image);
    // `resize_exact` holds 16 bytes a pixel at its source's full width, so a much wider picture is averaged down first.
    if base.width() > STILL_PRESCALE_WIDTH {
        let height = scaled_side(base.height(), STILL_PRESCALE_WIDTH, base.width());
        base = base.thumbnail_exact(STILL_PRESCALE_WIDTH, height);
    }
    let base = fit_width(base, STILL_WIDTH);
    for width in STILL_WIDTHS {
        let encoded = if width == STILL_WIDTH {
            encoder(&base)?
        } else {
            let height = scaled_side(base.height(), width, base.width());
            encoder(&base.resize_exact(width, height, FilterType::Triangle))?
        };
        pack.part(width.to_string(), encoded.media_type, encoded.bytes);
    }
    Ok((base.width(), base.height()))
}

/// A JPEG at `quality`, 1 to 100, or a PNG when a pixel is see-through.
pub fn encode(image: &DynamicImage, quality: u8) -> Result<Encoded, ImageError> {
    if is_see_through(image) {
        return encode_png(image);
    }
    let rgb = image.to_rgb8();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality).write_image(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        ExtendedColorType::Rgb8,
    )?;
    Ok(Encoded::builder().media_type(JPEG).bytes(bytes).build())
}

/// A PNG.
pub fn encode_png(image: &DynamicImage) -> Result<Encoded, ImageError> {
    let rgba = image.to_rgba8();
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
        ExtendedColorType::Rgba8,
    )?;
    Ok(Encoded::builder().media_type(PNG).bytes(bytes).build())
}

#[cfg(feature = "sidecar")]
pub(crate) fn fit_long_side(image: &DynamicImage, long_side: u32) -> DynamicImage {
    if image.width().max(image.height()) <= long_side {
        return image.clone();
    }
    image.resize(long_side, long_side, FilterType::Triangle)
}

/// Resizes to exactly `width` wide, the height kept in ratio and at least 1.
pub(crate) fn fit_width(image: DynamicImage, width: u32) -> DynamicImage {
    if image.width() == width {
        return image;
    }
    let height = scaled_side(image.height(), width, image.width());
    image.resize_exact(width, height, FilterType::Triangle)
}

fn crop_still(image: DynamicImage) -> DynamicImage {
    let tallest = image.width().saturating_mul(STILL_MAX_ASPECT);
    if image.height() > tallest {
        return image.crop_imm(0, 0, image.width(), tallest);
    }
    image
}

fn is_see_through(image: &DynamicImage) -> bool {
    image.color().has_alpha() && image.to_rgba8().pixels().any(|pixel| pixel[3] < u8::MAX)
}

fn scaled_side(side: u32, to: u32, from: u32) -> u32 {
    let scaled = u64::from(side) * u64::from(to) / u64::from(from.max(1));
    u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
}

const JPEG: &str = "image/jpeg";
const PNG: &str = "image/png";
const STILL_PRESCALE_WIDTH: u32 = 2 * STILL_WIDTH;
const STILL_WIDTHS: [u32; 3] = [240, 480, STILL_WIDTH];
