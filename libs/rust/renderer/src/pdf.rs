use std::iter;

use image::DynamicImage;
use image::imageops::FilterType;
use pdfium_render::prelude::{
    PdfDocument, PdfPage, PdfRenderConfig, Pdfium, PdfiumError, PdfiumInternalError,
};

use crate::Facts;
use crate::config::OutputSettings;
use crate::convert::{ConvertError, Converted, failed};
use crate::job::SandboxJob;
use crate::pack::{Pack, write_pack};
use crate::raster::{STILL_WIDTH, add_still, encode, encode_png, fit_long_side};

pub(crate) fn still(source: &[u8]) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    let page = document.pages().first().map_err(failed)?;
    let image = draw(&page, STILL_WIDTH as f32 / page.width().value)?;
    let mut pack = Pack::default();
    let (width, height) = add_still(&mut pack, image, encode_png).map_err(failed)?;
    let facts = Facts::builder()
        .width(width)
        .height(height)
        .pages(page_count(&document)?)
        .build();
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

/// Each page at `output.page_side` px on its long side, or at `output.small_page_side` px to fit the bound, with
/// `output.strip_side` px strips.
pub(crate) fn pages(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    let packed = fitted_pages(&document, job, None)?;
    let facts = Facts::builder().pages(page_count(&document)?).build();
    Ok(Converted::builder().pack(packed).facts(facts).build())
}

/// As `pages`, and the facts give each slide's difference hash, in 16 lowercase hex digits, when the deck has at most
/// 500 slides.
pub(crate) fn slide_pages(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    let count = page_count(&document)?;
    let hashed = count <= MAX_SLIDE_HASHES;
    let mut hashes = Vec::new();
    let packed = fitted_pages(&document, job, hashed.then_some(&mut hashes))?;
    let facts = Facts {
        pages: Some(count),
        slide_hashes: hashed.then(|| hashes.iter().map(|hash| format!("{hash:016x}")).collect()),
        ..Facts::default()
    };
    Ok(Converted::builder().pack(packed).facts(facts).build())
}

/// Packs the pages at the first long side whose pack fits the bound; `hashes` gets each page's hash from that pass.
fn fitted_pages(
    document: &PdfDocument<'_>,
    job: &SandboxJob,
    mut hashes: Option<&mut Vec<u64>>,
) -> Result<Vec<u8>, ConvertError> {
    let output = &job.limits.output;
    let small = output.small_page_side;
    // Equal sides would draw the same pack twice.
    for long_side in iter::once(output.page_side).chain((small < output.page_side).then_some(small))
    {
        if let Some(hashes) = hashes.as_deref_mut() {
            hashes.clear();
        }
        let sizes = (long_side, output);
        let Some(pack) = packed_pages(document, sizes, job.bound, hashes.as_deref_mut())? else {
            continue;
        };
        let packed = write_pack(pack).map_err(failed)?;
        if u64::try_from(packed.len()).map_err(failed)? <= job.bound {
            return Ok(packed);
        }
    }
    Err(failed(format!("the pages pass their bound at {small} px")))
}

fn packed_pages(
    document: &PdfDocument<'_>,
    (long_side, output): (u32, &OutputSettings),
    bound: u64,
    mut hashes: Option<&mut Vec<u64>>,
) -> Result<Option<Pack>, ConvertError> {
    let mut pack = Pack::default();
    let pages = document.pages();
    // PDFium's iterator treats a page-load error as the end of the document.
    for index in pages.as_range() {
        let page = pages.get(index).map_err(failed)?;
        let longest = page.width().value.max(page.height().value);
        let image = draw(&page, long_side as f32 / longest)?;
        if let Some(hashes) = hashes.as_deref_mut() {
            hashes.push(difference_hash(&image));
        }
        let view = encode(&image, output.jpeg_quality).map_err(failed)?;
        let strip = fit_long_side(&image, output.strip_side);
        let strip = encode(&strip, output.jpeg_quality).map_err(failed)?;
        let number = index + 1;
        pack.part(number.to_string(), view.media_type, view.bytes);
        pack.part(format!("{number}/strip"), strip.media_type, strip.bytes);
        if u64::try_from(pack.byte_count()).map_err(failed)? > bound {
            return Ok(None);
        }
    }
    Ok(Some(pack))
}

fn pdfium() -> Result<Pdfium, ConvertError> {
    // The image installs the pinned PDFium release here, apart from the distribution's libraries.
    let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(
        "/usr/local/lib/",
    ))
    .map_err(failed)?;
    Ok(Pdfium::new(bindings))
}

fn open<'a>(pdfium: &'a Pdfium, source: &'a [u8]) -> Result<PdfDocument<'a>, ConvertError> {
    pdfium
        .load_pdf_from_byte_slice(source, None)
        .map_err(|error| match error {
            PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
                ConvertError::PasswordProtected
            }
            other => failed(other),
        })
}

fn draw(page: &PdfPage<'_>, scale: f32) -> Result<DynamicImage, ConvertError> {
    let config = PdfRenderConfig::new().scale_page_by_factor(scale);
    page.render_with_config(&config)
        .map_err(failed)?
        .as_image()
        .map_err(failed)
}

fn page_count(document: &PdfDocument<'_>) -> Result<u32, ConvertError> {
    u32::try_from(document.pages().len()).map_err(failed)
}

/// Each bit says whether a pixel of the page shrunk to 9 × 8 gray pixels is brighter than its right neighbor, row by
/// row from the top left.
fn difference_hash(image: &DynamicImage) -> u64 {
    let small = image
        .resize_exact(HASH_SIDE + 1, HASH_SIDE, FilterType::Triangle)
        .to_luma8();
    let mut hash = 0_u64;
    for y in 0..HASH_SIDE {
        for x in 0..HASH_SIDE {
            let brighter = small.get_pixel(x, y)[0] > small.get_pixel(x + 1, y)[0];
            hash = (hash << 1) | u64::from(brighter);
        }
    }
    hash
}

const HASH_SIDE: u32 = 8;
// Hyper caps a trailer section at 16 KiB; 500 hashes come to about 12.7 KB in the facts trailer's JSON and base64.
const MAX_SLIDE_HASHES: u32 = 500;
