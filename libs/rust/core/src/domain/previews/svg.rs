//! The `still` and `display` renditions of an SVG, drawn by resvg with the built-in fonts, in the image child. A link
//! to another file is not followed.

use std::sync::Arc;

use anyhow::{Context, Result};
use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::{Database, Source};
use resvg::usvg::{self, FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};

use super::image::{display_of, encode_picture, shrinking, size_facts, still_of};
use super::renditions::Rendition;
use crate::PreviewWork;

pub(super) const FONTS: [&[u8]; 4] = [
    include_bytes!("fonts/NotoSans-Regular.ttf"),
    include_bytes!("fonts/NotoSans-Bold.ttf"),
    include_bytes!("fonts/NotoSansMono-Regular.ttf"),
    include_bytes!("fonts/NotoSansSC-Regular.otf"),
];

/// `None` when the parts pass the still's bound.
pub(super) fn still(source: &[u8], work: &PreviewWork) -> Result<Option<Rendition>> {
    let tree = parse(source)?;
    let size = tree.size();
    let scale = STILL_WIDTH as f32 / size.width();
    // Only the top 1:2 is drawn, the part the still keeps.
    let height = pixels(size.height() * scale).min(STILL_WIDTH * STILL_MAX_ASPECT);
    let picture = draw(&tree, scale, (STILL_WIDTH, height))?;
    still_of(
        picture,
        &size_facts(pixels(size.width()), pixels(size.height())),
        encode_picture,
        work,
    )
}

/// Twice the SVG's own size, its long side from `drawing_side` to `image_side`; `None` when no size fits the display's bound.
pub(super) fn display(source: &[u8], work: &PreviewWork) -> Result<Option<Rendition>> {
    let tree = parse(source)?;
    let size = tree.size();
    let facts = size_facts(pixels(size.width()), pixels(size.height()));
    let long_side = size.width().max(size.height());
    let shortest = work.drawing_side.min(work.image_side);
    let base = pixels(long_side * 2.0).clamp(shortest, work.image_side);
    for side in shrinking(base) {
        let scale = side as f32 / long_side;
        let target = (pixels(size.width() * scale), pixels(size.height() * scale));
        let picture = draw(&tree, scale, target)?;
        if let Some(rendition) = display_of(&picture, &facts, work)? {
            return Ok(Some(rendition));
        }
    }
    Ok(None)
}

/// The drawn pixels as a picture.
pub(super) fn picture_of(pixmap: Pixmap) -> Result<DynamicImage> {
    let (width, height) = (pixmap.width(), pixmap.height());
    RgbaImage::from_raw(width, height, pixmap.take_demultiplied())
        .map(DynamicImage::ImageRgba8)
        .context("the drawing's pixels don't fill its size")
}

const MONOSPACE_FAMILY: &str = "Noto Sans Mono";
// The still's width and tallest aspect, as `add_still` keeps them.
const STILL_MAX_ASPECT: u32 = 2;
const STILL_WIDTH: u32 = 960;
const TEXT_FAMILY: &str = "Noto Sans";

fn parse(source: &[u8]) -> Result<Tree, usvg::Error> {
    let fonts = FontdbResolver::new(fonts);
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            // The default reads the linked path from the server's disk.
            resolve_string: Box::new(|_, _, _| None),
            ..ImageHrefResolver::default()
        },
        font: &fonts,
    };
    Tree::from_data(source, &Options::default(), &resolvers)
}

fn fonts() -> Database {
    let mut database = Database::new();
    for font in FONTS {
        database.load_font_source(Source::Binary(Arc::new(font)));
    }
    database.set_serif_family(TEXT_FAMILY);
    database.set_sans_serif_family(TEXT_FAMILY);
    database.set_cursive_family(TEXT_FAMILY);
    database.set_fantasy_family(TEXT_FAMILY);
    database.set_monospace_family(MONOSPACE_FAMILY);
    database
}

fn draw(tree: &Tree, scale: f32, (width, height): (u32, u32)) -> Result<DynamicImage> {
    let mut pixmap = Pixmap::new(width, height).context("the drawing has no room")?;
    resvg::render(
        tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    picture_of(pixmap)
}

/// The length in whole pixels, at least 1.
fn pixels(length: f32) -> u32 {
    (length.round() as u32).max(1)
}
