//! The `still` and `display` renditions of PNG, JPEG, GIF and WebP pictures, made in the image child. The content
//! decides the format.

use std::io::{Cursor, Write};
use std::num::NonZeroU32;

use anyhow::{Context, Result};
use bytes::BufMut;
use gif::{DecodeOptions, Repeat};
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::crop_imm;
use image::metadata::LoopCount;
use image::{
    AnimationDecoder, Delay, DynamicImage, Frames, ImageDecoder, ImageError, ImageFormat,
    ImageReader, Limits, RgbaImage, guess_format,
};
use lorebay_renderer::{
    Encoded, Facts, JPEG_QUALITY, Pack, RenditionKind, add_still, encode, write_pack,
};
use png::{BitDepth, ColorType, Encoder, EncodingError};

use super::image_process::ChildLimits;
use super::renditions::Rendition;
use crate::PreviewWork;

/// `None` when the parts pass the still's bound.
pub(super) fn still(source: &[u8], limits: &ChildLimits) -> Result<Option<Rendition>> {
    let picture = first_picture(source, limits.memory)?;
    let facts = size_facts(picture.width(), picture.height());
    still_of(picture, &facts, encode_picture, &limits.work)
}

/// `None` when no size of the display fits its bound.
pub(super) fn display(source: &[u8], limits: &ChildLimits) -> Result<Option<Rendition>> {
    if let Some((frames, _)) = animation(source, limits.memory)? {
        // The animation states its frame count before the frames, so a broken one ends it here.
        let count = frames.take_while(Result::is_ok).count();
        if count > 1 {
            return animated_display(source, count, limits);
        }
    }
    let picture = first_picture(source, limits.memory)?;
    let facts = size_facts(picture.width(), picture.height());
    let long_side = picture.width().max(picture.height());
    for side in shrinking(long_side.min(limits.work.image_side)) {
        let smaller = (long_side > side).then(|| picture.thumbnail(side, side));
        let shown = smaller.as_ref().unwrap_or(&picture);
        if let Some(rendition) = display_of(shown, &facts, &limits.work)? {
            return Ok(Some(rendition));
        }
    }
    Ok(None)
}

pub(super) fn still_of(
    picture: DynamicImage,
    facts: &Facts,
    encoder: fn(&DynamicImage) -> Result<Encoded, ImageError>,
    work: &PreviewWork,
) -> Result<Option<Rendition>> {
    let mut pack = Pack::default();
    add_still(&mut pack, picture, encoder)?;
    fitted(pack, (RenditionKind::Still, STILL_PARTS), facts, work)
}

pub(super) fn display_of(
    picture: &DynamicImage,
    facts: &Facts,
    work: &PreviewWork,
) -> Result<Option<Rendition>> {
    let encoded = encode_picture(picture)?;
    let mut pack = Pack::default();
    pack.part(DISPLAY_PART, encoded.media_type, encoded.bytes);
    fitted(pack, (RenditionKind::Display, 1), facts, work)
}

/// `encode` at the quality of the server's own previews.
pub(super) fn encode_picture(image: &DynamicImage) -> Result<Encoded, ImageError> {
    encode(image, JPEG_QUALITY)
}

/// The long sides a display is tried at: `base`, then half and a quarter of it.
pub(super) fn shrinking(base: u32) -> [u32; 3] {
    [base, base >> 1, base >> 2].map(|side| side.max(1))
}

pub(super) fn size_facts(width: u32, height: u32) -> Facts {
    Facts::builder().width(width).height(height).build()
}

pub(super) const DISPLAY_PART: &str = "display";
const STILL_PARTS: u32 = 3;

fn fitted(
    pack: Pack,
    (kind, parts): (RenditionKind, u32),
    facts: &Facts,
    work: &PreviewWork,
) -> Result<Option<Rendition>> {
    let bytes = write_pack(pack)?;
    Ok(
        (bytes.len() as u64 <= work.rendition_bound(kind)).then(|| Rendition {
            bytes,
            parts,
            facts: facts.clone(),
        }),
    )
}

/// The first frame of an animation as shown, or the still picture turned as its orientation tag says.
fn first_picture(source: &[u8], memory: u64) -> Result<DynamicImage> {
    // A PNG's default image can be a thumbnail apart from its frames.
    if let Some((mut frames, _)) = animation(source, memory)? {
        let frame = frames.next().context("the animation has no frame")??;
        return Ok(DynamicImage::ImageRgba8(frame.into_buffer()));
    }
    let mut reader = ImageReader::new(Cursor::new(source)).with_guessed_format()?;
    reader.limits(limits(memory));
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The frames of an animated GIF, PNG or WebP and how often they play; `None` for a still picture.
fn animation(source: &[u8], memory: u64) -> Result<Option<(Frames<'_>, LoopCount)>> {
    let input = Cursor::new(source);
    Ok(match guess_format(source)? {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(input)?;
            decoder.set_limits(limits(memory))?;
            Some((decoder.into_frames(), gif_plays(source)?))
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::with_limits(input, limits(memory))?;
            if decoder.is_apng()? {
                Some(played(decoder.apng()?))
            } else {
                None
            }
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(input)?;
            decoder.has_animation().then(|| played(decoder))
        }
        _ => None,
    })
}

fn played<'a>(decoder: impl AnimationDecoder<'a>) -> (Frames<'a>, LoopCount) {
    let plays = decoder.loop_count();
    (decoder.into_frames(), plays)
}

/// Browsers play a GIF once without a loop extension, and `n + 1` times for a repeat of `n`.
fn gif_plays(source: &[u8]) -> Result<LoopCount> {
    // `image` reports a GIF without a loop extension as looping forever.
    Ok(match DecodeOptions::new().read_info(source)?.repeat() {
        Repeat::Finite(repeats) => {
            LoopCount::Finite(NonZeroU32::MIN.saturating_add(repeats.into()))
        }
        Repeat::Infinite => LoopCount::Infinite,
    })
}

fn limits(memory: u64) -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(memory);
    limits
}

fn animated_display(
    source: &[u8],
    count: usize,
    limits: &ChildLimits,
) -> Result<Option<Rendition>> {
    let canvas = first_picture(source, limits.memory)?;
    let facts = size_facts(canvas.width(), canvas.height());
    let long_side = canvas.width().max(canvas.height());
    for side in shrinking(long_side.min(limits.work.image_side)) {
        let Some(bytes) = animated_png(source, (count, side), limits)? else {
            continue;
        };
        let mut pack = Pack::default();
        pack.part(DISPLAY_PART, "image/png", bytes);
        let shown = (RenditionKind::Display, 1);
        if let Some(rendition) = fitted(pack, shown, &facts, &limits.work)? {
            return Ok(Some(rendition));
        }
    }
    Ok(None)
}

/// The first `count` frames as an animated PNG, each scaled to fit `side`; `None` once it passes the display's bound.
fn animated_png(
    source: &[u8],
    (count, side): (usize, u32),
    limits: &ChildLimits,
) -> Result<Option<Vec<u8>>> {
    let limit = usize::try_from(limits.work.rendition_bound(RenditionKind::Display))?;
    let mut output = Vec::new().limit(limit).writer();
    match write_animation(&mut output, source, (count, side, limits.memory)) {
        Ok(()) => Ok(Some(output.into_inner().into_inner())),
        // The writer fails only for a write past its limit.
        Err(error) if matches!(error.downcast_ref(), Some(EncodingError::IoError(_))) => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_animation(
    output: &mut impl Write,
    source: &[u8],
    (count, side, memory): (usize, u32, u64),
) -> Result<()> {
    let animated = animation(source, memory)?;
    let (frames, plays) = animated.context("the file is no longer an animation")?;
    let mut frames = frames.take(count).map(|frame| {
        frame.map(|frame| {
            let delay = frame.delay();
            (delay, scaled(frame.into_buffer(), side))
        })
    });
    let (delay, mut last) = frames.next().context("the animation has no frame")??;
    let mut encoder = Encoder::new(output, last.width(), last.height());
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    let plays = match plays {
        LoopCount::Finite(times) => times.get(),
        LoopCount::Infinite => 0,
    };
    encoder.set_animated(u32::try_from(count)?, plays)?;
    let mut writer = encoder.write_header()?;
    write_frame(&mut writer, &last, (0, 0), delay)?;
    for frame in frames {
        let (delay, next) = frame?;
        // The encoder refuses an empty frame, so one equal to the last is written as its own first pixel.
        let (x, y, width, height) = changed(&last, &next).unwrap_or((0, 0, 1, 1));
        let region = crop_imm(&next, x, y, width, height).to_image();
        write_frame(&mut writer, &region, (x, y), delay)?;
        last = next;
    }
    writer.finish()?;
    Ok(())
}

fn write_frame(
    writer: &mut png::Writer<impl Write>,
    region: &RgbaImage,
    (x, y): (u32, u32),
    delay: Delay,
) -> Result<()> {
    // The encoder checks a frame's size and position each against the other's current value.
    writer.reset_frame_position()?;
    writer.set_frame_dimension(region.width(), region.height())?;
    writer.set_frame_position(x, y)?;
    let (numerator, denominator) = frame_delay(delay);
    writer.set_frame_delay(numerator, denominator)?;
    writer.write_image_data(region.as_raw())?;
    Ok(())
}

/// The delay as a PNG's fraction of a second.
fn frame_delay(delay: Delay) -> (u16, u16) {
    let (numerator, denominator) = delay.numer_denom_ms();
    let millis = (numerator + denominator / 2) / denominator.max(1);
    // Browsers play a GIF's delay of 10 ms or less as 100 ms.
    let millis = if millis <= 10 { 100 } else { millis };
    u16::try_from(millis).map_or_else(
        |_| (u16::try_from(millis / 10).unwrap_or(u16::MAX), 100),
        |millis| (millis, 1_000),
    )
}

/// The smallest `(x, y, width, height)` holding every pixel of `next` that differs from `last`, of the same size.
fn changed(last: &RgbaImage, next: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let stride = next.width() as usize * 4;
    let rows = last.chunks_exact(stride).zip(next.chunks_exact(stride));
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for (y, (old, new)) in rows.enumerate().filter(|(_, (old, new))| old != new) {
        let pixels = old.as_chunks::<4>().0.iter().zip(new.as_chunks::<4>().0);
        let differs = |(old, new): (&[u8; 4], &[u8; 4])| old != new;
        let Some(first) = pixels.clone().position(differs) else {
            continue;
        };
        let end = pixels
            .rev()
            .position(differs)
            .map_or(0, |back| next.width() as usize - back);
        bounds = Some(
            bounds.map_or((first, y, end, y + 1), |(left, top, right, _)| {
                (left.min(first), top, right.max(end), y + 1)
            }),
        );
    }
    let (left, top, right, bottom) = bounds?;
    // Each is at most the image's width or height, which are `u32`.
    Some((
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ))
}

/// The frame scaled to fit `side` on its long side; one that already fits is left as it is.
fn scaled(frame: RgbaImage, side: u32) -> RgbaImage {
    if frame.width().max(frame.height()) <= side {
        return frame;
    }
    DynamicImage::ImageRgba8(frame)
        .thumbnail(side, side)
        .into_rgba8()
}
