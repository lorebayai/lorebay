use std::iter;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use bytes::BufMut;
use image::DynamicImage;
use image::imageops::FilterType;
use pdfium_render::prelude::{
    PdfDocument, PdfPage, PdfPageTextChar, PdfPageTextRenderMode, PdfRect, PdfRenderConfig, Pdfium,
    PdfiumError, PdfiumInternalError,
};

use crate::config::OutputSettings;
use crate::convert::{ConvertError, Converted, failed};
use crate::hidden::push_merged;
use crate::job::{CONVERT_BUDGET, SandboxJob};
use crate::pack::{Pack, write_pack};
use crate::raster::{STILL_WIDTH, add_still, encode, encode_png, fit_long_side};
use crate::wire::JSON;
use crate::{ExtractedRun, Facts, FileKind, HiddenKind, PAGE_TEXT_PART, PageText};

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
/// `output.strip_side` px strips. For PDFs, attaches an optional `text` part when it fits within the bound and time.
pub(crate) fn pages(
    source: &[u8],
    job: &SandboxJob,
    started: Option<Instant>,
) -> Result<Converted, ConvertError> {
    if job.file_kind != FileKind::Pdf {
        let pdfium = pdfium()?;
        let document = open(&pdfium, source)?;
        let (pack, _) = fitted_pages(&document, job, None)?;
        let facts = Facts::builder().pages(page_count(&document)?).build();
        return Ok(Converted::builder()
            .pack(write_pack(pack).map_err(failed)?)
            .facts(facts)
            .build());
    }
    let deadline = started.map(|start| optional_text_deadline(start, job));
    let bytes = source.to_vec();
    let worker_job = job.clone();
    let (images_tx, images_rx) = mpsc::channel();
    let (text_tx, text_rx) = mpsc::channel();
    // Run PDFium on a single worker thread so the single library instance is never re-initialized,
    // while the main thread can still return the finished images if a native text call stalls.
    thread::spawn(move || {
        run_pdf_worker(&bytes, &worker_job, deadline, &images_tx, &text_tx);
    });
    let (mut pack, base_len, count) = images_rx
        .recv()
        .map_err(|_| failed("PDF worker stopped before returning pages"))??;
    if let Some(deadline) = deadline {
        attach_received_text(&mut pack, &text_rx, (base_len, job.bound), deadline);
    }
    let facts = Facts::builder().pages(count).build();
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

fn run_pdf_worker(
    bytes: &[u8],
    job: &SandboxJob,
    deadline: Option<Instant>,
    images_tx: &mpsc::Sender<Result<(Pack, u64, u32), ConvertError>>,
    text_tx: &mpsc::Sender<Option<Vec<u8>>>,
) {
    let pdfium = match pdfium() {
        Ok(pdfium) => pdfium,
        Err(error) => {
            let _ = images_tx.send(Err(error));
            return;
        }
    };
    let document = match open(&pdfium, bytes) {
        Ok(document) => document,
        Err(error) => {
            let _ = images_tx.send(Err(error));
            return;
        }
    };
    let ready = fitted_pages(&document, job, None)
        .and_then(|(pack, base_len)| page_count(&document).map(|count| (pack, base_len, count)));
    let base_len = match &ready {
        Ok((_, base_len, _)) => *base_len,
        Err(_) => {
            let _ = images_tx.send(ready);
            return;
        }
    };
    if images_tx.send(ready).is_err() {
        return;
    }
    if let Some(deadline) = deadline
        && let Some(budget) = text_byte_budget(base_len, job.bound)
        && Instant::now() < deadline
    {
        let min_font_pt = job.limits.output.min_visible_font_pt as f32;
        let _ = text_tx.send(page_texts(&document, (budget, min_font_pt), Some(deadline)));
    }
}

/// As `pages`, and the facts give each slide's difference hash, in 16 lowercase hex digits, when the deck has at most
/// 500 slides.
pub(crate) fn slide_pages(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let pdfium = pdfium()?;
    let document = open(&pdfium, source)?;
    let count = page_count(&document)?;
    let hashed = count <= MAX_SLIDE_HASHES;
    let mut hashes = Vec::new();
    let (pack, _) = fitted_pages(&document, job, hashed.then_some(&mut hashes))?;
    let facts = Facts {
        pages: Some(count),
        slide_hashes: hashed.then(|| hashes.iter().map(|hash| format!("{hash:016x}")).collect()),
        ..Facts::default()
    };
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

fn optional_text_deadline(started: Instant, job: &SandboxJob) -> Instant {
    let budget = job
        .time_left
        .map_or(CONVERT_BUDGET, |left| left.min(CONVERT_BUDGET));
    started + budget.saturating_sub(job.limits.optional_text_margin)
}

fn text_byte_budget(base_len: u64, bound: u64) -> Option<usize> {
    let budget = bound
        .saturating_sub(base_len)
        .saturating_sub(TEXT_INDEX_RESERVE)
        .min(MAX_PAGE_TEXT_BYTES as u64);
    usize::try_from(budget).ok().filter(|&bytes| bytes > 2)
}

/// Packs the pages at the first long side whose pack fits the bound; `hashes` gets each page's hash from that pass.
fn fitted_pages(
    document: &PdfDocument<'_>,
    job: &SandboxJob,
    mut hashes: Option<&mut Vec<u64>>,
) -> Result<(Pack, u64), ConvertError> {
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
        let base_len = u64::try_from(pack.encoded_len().map_err(failed)?).map_err(failed)?;
        if base_len <= job.bound {
            return Ok((pack, base_len));
        }
    }
    Err(failed(format!("the pages pass their bound at {small} px")))
}

fn attach_received_text(
    pack: &mut Pack,
    text_rx: &mpsc::Receiver<Option<Vec<u8>>>,
    (base_len, bound): (u64, u64),
    deadline: Instant,
) {
    if text_byte_budget(base_len, bound).is_none() {
        return;
    }
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return;
    }
    let Some(json) = text_rx.recv_timeout(left).ok().flatten() else {
        return;
    };
    pack.part(PAGE_TEXT_PART, JSON, json);
    let fits = pack
        .encoded_len()
        .ok()
        .and_then(|len| u64::try_from(len).ok())
        .is_some_and(|len| len <= bound);
    if !fits {
        pack.pop_part();
    }
}

fn page_texts(
    document: &PdfDocument<'_>,
    (budget, min_font_pt): (usize, f32),
    deadline: Option<Instant>,
) -> Option<Vec<u8>> {
    let pages = document.pages();
    let mut entries = Vec::with_capacity(pages.len() as usize);
    let mut estimated = 2_usize;
    // PDFium's iterator treats a page-load error as the end of the document.
    for index in pages.as_range() {
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            return None;
        }
        let page = match pages.get(index) {
            Ok(page) => extract_page_text(
                &page,
                (budget.saturating_sub(estimated), min_font_pt),
                deadline,
            )?,
            Err(_) => PageText::builder().text(String::new()).unread(true).build(),
        };
        estimated = estimated
            .saturating_add(page.text.len())
            .saturating_add(page.hidden_runs.len().saturating_mul(MIN_RUN_BYTES))
            .saturating_add(MIN_PAGE_JSON_BYTES);
        if estimated > budget {
            return None;
        }
        entries.push(page);
    }
    if deadline.is_some_and(|limit| Instant::now() >= limit) {
        return None;
    }
    let mut writer = Vec::new().limit(budget.saturating_add(1)).writer();
    serde_json::to_writer(&mut writer, &entries).ok()?;
    let json = writer.into_inner().into_inner();
    (json.len() <= budget).then_some(json)
}

fn extract_page_text(
    page: &PdfPage<'_>,
    (text_budget, min_font_pt): (usize, f32),
    deadline: Option<Instant>,
) -> Option<PageText> {
    if deadline.is_some_and(|limit| Instant::now() >= limit) {
        return None;
    }
    let visible_box = page
        .boundaries()
        .crop()
        .or_else(|_| page.boundaries().media())
        .ok()
        .map(|boundary| boundary.bounds);
    let Ok(text_page) = page.text() else {
        return Some(PageText::builder().text(String::new()).unread(true).build());
    };
    let mut text = String::new();
    let mut hidden_runs: Vec<ExtractedRun> = Vec::new();
    let mut unread = false;
    let mut pending_high: Option<(u16, Option<HiddenKind>)> = None;
    for (seen, ch) in text_page.chars().iter().enumerate() {
        // Check periodically to keep the per-character overhead negligible.
        if seen & DEADLINE_CHECK_MASK == 0 && deadline.is_some_and(|limit| Instant::now() >= limit)
        {
            return None;
        }
        let mut state = TextState {
            text: &mut text,
            hidden_runs: &mut hidden_runs,
            unread: &mut unread,
            pending_high: &mut pending_high,
        };
        push_pdf_char(&ch, (visible_box, min_font_pt), &mut state);
        if text.len() > text_budget {
            return Some(PageText::builder().text(String::new()).unread(true).build());
        }
    }
    if pending_high.is_some() {
        unread = true;
    }
    Some(
        PageText::builder()
            .text(text)
            .unread(unread)
            .hidden_runs(hidden_runs)
            .build(),
    )
}

struct TextState<'a> {
    text: &'a mut String,
    hidden_runs: &'a mut Vec<ExtractedRun>,
    unread: &'a mut bool,
    pending_high: &'a mut Option<(u16, Option<HiddenKind>)>,
}

fn push_pdf_char(
    ch: &PdfPageTextChar<'_>,
    (visible_box, min_font_pt): (Option<PdfRect>, f32),
    state: &mut TextState<'_>,
) {
    // pdfium-render 0.9.7 inverts FPDFText_HasUnicodeMapError: Ok(false) is an error, Ok(true) is valid.
    if !matches!(ch.has_unicode_map_error(), Ok(true)) {
        *state.pending_high = None;
        *state.unread = true;
        return;
    }
    let raw = ch.unicode_value();
    let hidden = hidden_kind(ch, visible_box, min_font_pt);
    if (0xD800..=0xDBFF).contains(&raw) {
        if state.pending_high.replace((raw as u16, hidden)).is_some() {
            *state.unread = true;
        }
        return;
    }
    if (0xDC00..=0xDFFF).contains(&raw) {
        let Some((high, high_hidden)) = state.pending_high.take() else {
            *state.unread = true;
            return;
        };
        match char::decode_utf16([high, raw as u16]).next() {
            Some(Ok(mapped)) => push_mapped(ch, mapped, high_hidden.or(hidden), state),
            _ => *state.unread = true,
        }
        return;
    }
    if state.pending_high.take().is_some() {
        *state.unread = true;
    }
    if matches!(raw, 0 | 0xFFFD | 0xFFFE) {
        *state.unread = true;
        return;
    }
    match char::from_u32(raw) {
        Some(mapped) => push_mapped(ch, mapped, hidden, state),
        None => *state.unread = true,
    }
}

fn push_mapped(
    ch: &PdfPageTextChar<'_>,
    mapped: char,
    hidden: Option<HiddenKind>,
    state: &mut TextState<'_>,
) {
    if mapped.is_control() && !matches!(mapped, '\n' | '\t') {
        return;
    }
    let start = state.text.len() as u64;
    state.text.push(mapped);
    if !matches!(ch.is_generated(), Ok(true))
        && let Some(kind) = hidden
    {
        push_merged(state.hidden_runs, start, state.text.len() as u64, kind);
    }
}

fn hidden_kind(
    ch: &PdfPageTextChar<'_>,
    visible_box: Option<PdfRect>,
    min_font_pt: f32,
) -> Option<HiddenKind> {
    let fill_hidden = ch.fill_color().is_ok_and(|color| color.alpha() == 0);
    let stroke_hidden = ch.stroke_color().is_ok_and(|color| color.alpha() == 0);
    let invisible = match ch.render_mode() {
        Ok(PdfPageTextRenderMode::Invisible | PdfPageTextRenderMode::InvisibleClipping) => true,
        Ok(
            PdfPageTextRenderMode::StrokedUnfilled | PdfPageTextRenderMode::StrokedUnfilledClipping,
        ) => stroke_hidden,
        Ok(
            PdfPageTextRenderMode::FilledThenStroked
            | PdfPageTextRenderMode::FilledThenStrokedClipping,
        ) => fill_hidden && stroke_hidden,
        _ => fill_hidden,
    };
    if invisible {
        return Some(HiddenKind::HiddenStyle);
    }
    if ch.scaled_font_size().value < min_font_pt {
        return Some(HiddenKind::TinyFont);
    }
    if let (Some(page_box), Ok(bounds)) = (visible_box, ch.loose_bounds())
        && (bounds.width().value > 0.0 || bounds.height().value > 0.0)
        && !bounds.does_overlap(&page_box)
    {
        return Some(HiddenKind::OffPage);
    }
    None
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

const DEADLINE_CHECK_MASK: usize = 0xFF;
const HASH_SIDE: u32 = 8;
// Matches core's joined PDF text budget.
const MAX_PAGE_TEXT_BYTES: usize = 16 * 1024 * 1024;
// Hyper caps a trailer section at 16 KiB; 500 hashes come to about 12.7 KB in the facts trailer's JSON and base64.
const MAX_SLIDE_HASHES: u32 = 500;
const MIN_PAGE_JSON_BYTES: usize = 25;
const MIN_RUN_BYTES: usize = 37;
// Room for the `text` part's JSON entry in the pack index.
const TEXT_INDEX_RESERVE: u64 = 128;
