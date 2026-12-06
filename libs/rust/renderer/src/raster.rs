use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageEncoder};
use typed_builder::TypedBuilder;

use crate::convert::{ConvertError, failed};
use crate::pack::Pack;

pub(crate) const STILL_MAX_ASPECT: u32 = 2;
pub(crate) const STILL_WIDTH: u32 = 960;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Encoded {
    pub(crate) media_type: &'static str,
    pub(crate) bytes: Vec<u8>,
}

pub(crate) fn add_still(
    pack: &mut Pack,
    image: DynamicImage,
    encoder: fn(&DynamicImage) -> Result<Encoded, ConvertError>,
) -> Result<(u32, u32), ConvertError> {
    let base = crop_still(image);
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

pub(crate) fn encode(image: &DynamicImage) -> Result<Encoded, ConvertError> {
    if is_see_through(image) {
        return encode_png(image);
    }
    let rgb = image.to_rgb8();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(failed)?;
    Ok(Encoded::builder().media_type(JPEG).bytes(bytes).build())
}

pub(crate) fn encode_png(image: &DynamicImage) -> Result<Encoded, ConvertError> {
    let rgba = image.to_rgba8();
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(failed)?;
    Ok(Encoded::builder().media_type(PNG).bytes(bytes).build())
}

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
const JPEG_QUALITY: u8 = 82;
const PNG: &str = "image/png";
const STILL_WIDTHS: [u32; 3] = [240, 480, STILL_WIDTH];
