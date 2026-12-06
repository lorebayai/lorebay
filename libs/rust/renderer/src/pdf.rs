use image::DynamicImage;
use pdfium_render::prelude::{
    PdfDocument, PdfPage, PdfRenderConfig, Pdfium, PdfiumError, PdfiumInternalError,
};

use crate::Facts;
use crate::convert::{ConvertError, Converted, failed};
use crate::pack::{Pack, write_pack};
use crate::raster::{STILL_WIDTH, add_still, encode, encode_png, fit_long_side};

pub(crate) fn still(source: &[u8]) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    let page = document.pages().first().map_err(failed)?;
    let image = draw(&page, STILL_WIDTH as f32 / page.width().value)?;
    let mut pack = Pack::default();
    let (width, height) = add_still(&mut pack, image, encode_png)?;
    let facts = Facts::builder()
        .width(width)
        .height(height)
        .pages(page_count(&document)?)
        .build();
    Ok(Converted::builder()
        .pack(write_pack(pack)?)
        .facts(facts)
        .build())
}

pub(crate) fn pages(source: &[u8], bound: u64) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    for long_side in PAGE_LONG_SIDES {
        let Some(pack) = packed_pages(&document, long_side, bound)? else {
            continue;
        };
        let packed = write_pack(pack)?;
        if u64::try_from(packed.len()).map_err(failed)? <= bound {
            let facts = Facts::builder().pages(page_count(&document)?).build();
            return Ok(Converted::builder().pack(packed).facts(facts).build());
        }
    }
    Err(failed("the pages pass their bound at 1,000 px"))
}

fn packed_pages(
    document: &PdfDocument<'_>,
    long_side: f32,
    bound: u64,
) -> Result<Option<Pack>, ConvertError> {
    let mut pack = Pack::default();
    let pages = document.pages();
    // PDFium's iterator treats a page-load error as the end of the document.
    for index in pages.as_range() {
        let page = pages.get(index).map_err(failed)?;
        let longest = page.width().value.max(page.height().value);
        let image = draw(&page, long_side / longest)?;
        let view = encode(&image)?;
        let strip = encode(&fit_long_side(&image, STRIP_LONG_SIDE))?;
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

const PAGE_LONG_SIDES: [f32; 2] = [1600.0, 1000.0];
const STRIP_LONG_SIDE: u32 = 160;
