use std::iter;

use anyhow::{Context, Result};
use bytes::BytesMut;
use image::load_from_memory;
use lorebay_renderer::{
    Extract, ExtractedRun, Facts, FileKind, HiddenKind, PreviewKind, PreviewRenderer,
    RenderRequest, RendererClient, RenditionKind, SIDECAR_KINDS, read_pack,
};
use reqwest::header::{CONTENT_TYPE, TRAILER};
use reqwest::{Client, StatusCode};
use sha2::{Digest, Sha256};
use url::Url;
use wiremock::MockServer;

use crate::fixtures::{
    DECK_FODP, DOCUMENT_FODT, HIDDEN_SLIDE_FODP, LIVE_CELLS_FODS, LIVE_FIELDS_FODT,
    OWN_BOOKMARKS_FODT, SHEET_FODS, TALL_FODS, TRACKED_FODT, flat_text, fodt_as,
};
use crate::helpers::{
    RENDERER_IMAGE, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable, collect_render,
    post_render, render_request, serve_source,
};

#[tokio::test]
async fn render_office_document_makes_still_and_pages() -> Result<()> {
    assert!(
        SIDECAR_KINDS.contains(&PreviewKind::Office),
        "the image offers office renditions"
    );
    let docx = fodt_as(DOCUMENT_FODT, DOCX).await?;
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let size = docx.len();
    serve_source(&source, DOCX_ROUTE, docx).await;

    let still = office_target(DOCX_ROUTE, FileKind::Document, RenditionKind::Still);
    let (pack, facts) = render_office(&client, &source, still, DOCX, size).await?;
    assert_still(&pack)?;
    assert_eq!(
        facts,
        Facts {
            height: facts.height,
            ..Facts::builder().width(STILL_WIDTH).pages(2_u32).build()
        },
        "a document's still gives the first page's largest size and the page count"
    );
    assert!(
        facts.height.is_some_and(|height| height > STILL_WIDTH),
        "the still shows the document's portrait first page"
    );

    let pages = office_target(DOCX_ROUTE, FileKind::Document, RenditionKind::Pages);
    let (pack, facts) = render_office(&client, &source, pages, DOCX, size).await?;
    assert_page_parts(&pack, VIEW_SIDE)?;
    assert_eq!(
        facts,
        Facts::builder().pages(2_u32).build(),
        "a document's pages give its page count and no slide hashes"
    );
    app.stop().await
}

#[tokio::test]
async fn extract_office_returns_text_hidden_runs_and_places() -> Result<()> {
    let docx = fodt_as(DOCUMENT_FODT, DOCX).await?;
    let comment = fodt_as(flat_text(COMMENT_PARAGRAPH).as_bytes(), DOCX).await?;
    let long = fodt_as(flat_text(&long_paragraphs()).as_bytes(), DOCX).await?;
    let live_docx = fodt_as(LIVE_FIELDS_FODT, DOCX).await?;
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    let sizes = [docx.len(), comment.len(), long.len(), live_docx.len()];
    serve_source(&source, DOCX_ROUTE, docx).await;
    serve_source(&source, COMMENT_ROUTE, comment).await;
    serve_source(&source, LONG_ROUTE, long).await;
    serve_source(&source, LIVE_DOCX_ROUTE, live_docx).await;
    serve_source(&source, LIVE_FIELDS_ROUTE, LIVE_FIELDS_FODT.to_vec()).await;
    serve_source(&source, LIVE_CELLS_ROUTE, LIVE_CELLS_FODS.to_vec()).await;
    serve_source(&source, DECK_ROUTE, DECK_FODP.to_vec()).await;
    serve_source(&source, HIDDEN_SLIDE_ROUTE, HIDDEN_SLIDE_FODP.to_vec()).await;
    serve_source(&source, OWN_BOOKMARKS_ROUTE, OWN_BOOKMARKS_FODT.to_vec()).await;
    serve_source(&source, SHEET_ROUTE, SHEET_FODS.to_vec()).await;
    serve_source(&source, TRACKED_ROUTE, TRACKED_FODT.to_vec()).await;
    let [docx_size, comment_size, long_size, live_docx_size] = sizes;

    let document = office_target(DOCX_ROUTE, FileKind::Document, RenditionKind::Extract);
    let extract = extract_office(&client, &source, document, DOCX, docx_size).await?;
    assert_document_extract(&extract)?;
    let request = office_request(&source, document, DOCX, docx_size)?;
    assert_bare_json(&app.base, &request, &extract).await?;

    assert_deck_extract(&client, &source).await?;
    assert_hidden_slide_extract(&client, &source).await?;

    let comment = office_target(COMMENT_ROUTE, FileKind::Document, RenditionKind::Extract);
    let extract = extract_office(&client, &source, comment, DOCX, comment_size).await?;
    assert_eq!(
        extract.text, COMMENT_TEXT,
        "an escaped comment is the document's own text"
    );
    assert_eq!(
        extract.hidden_runs,
        [run_over(
            &extract.text,
            HTML_COMMENT,
            HiddenKind::HtmlComment
        )?],
        "an HTML comment written in the text is hidden"
    );

    assert_tracked_extract(&client, &source).await?;
    assert_own_bookmarks_extract(&client, &source).await?;
    assert_sheet_extract(&client, &source).await?;
    assert_long_extract(&client, &source, long_size).await?;

    let fields = office_target(
        LIVE_FIELDS_ROUTE,
        FileKind::Document,
        RenditionKind::Extract,
    );
    assert_live_fields(&client, &source, fields, FODT, LIVE_FIELDS_FODT.len()).await?;
    let fields = office_target(LIVE_DOCX_ROUTE, FileKind::Document, RenditionKind::Extract);
    assert_live_fields(&client, &source, fields, DOCX, live_docx_size).await?;
    assert_live_cells(&client, &source).await?;
    app.stop().await
}

#[tokio::test]
async fn extract_office_fails_when_text_passes_bound() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;
    serve_source(&source, TALL_ROUTE, TALL_FODS.to_vec()).await;
    let size = TALL_FODS.len();
    let tall = office_target(TALL_ROUTE, FileKind::Spreadsheet, RenditionKind::Extract);

    let whole = extract_office(&client, &source, tall, FODS, size).await?;
    assert!(
        whole
            .text
            .split('\n')
            .eq(iter::repeat_n(TALL_CELL, TALL_ROWS)),
        "within its bound, an extract counts every repeated row as a line"
    );
    assert_eq!(whole.places, Some(vec![0]), "the one sheet starts the text");
    assert!(
        whole.hidden_runs.is_empty(),
        "plain repeated cells hide nothing"
    );

    let mut request = office_request(&source, tall, FODS, size)?;
    request.bound = TALL_BOUND;
    let response = post_render(&Client::new(), &app.base, &request).await?;
    assert_unrenderable(response, "failed").await?;
    app.stop().await
}

async fn render_office(
    client: &RendererClient,
    source: &MockServer,
    target: Target,
    extension: &str,
    size: usize,
) -> Result<(BytesMut, Facts)> {
    let request = office_request(source, target, extension, size)?;
    collect_render(client.render(&request).await?).await
}

/// Renders `target`'s extract and answers it parsed, after asserting it resolves no facts.
async fn extract_office(
    client: &RendererClient,
    source: &MockServer,
    target: Target,
    extension: &str,
    size: usize,
) -> Result<Extract> {
    let (bytes, facts) = render_office(client, source, target, extension, size).await?;
    assert_eq!(facts, Facts::default(), "an extract resolves empty facts");
    let extract: Extract = serde_json::from_slice(&bytes)?;
    assert_eq!(
        extract.text_sha256,
        sha256_hex(&extract.text),
        "an extract's hash is the SHA-256 of its whole text"
    );
    Ok(extract)
}

/// Asserts the sidecar answers `request` with `extract` as bare JSON, announcing no trailer.
async fn assert_bare_json(base: &Url, request: &RenderRequest, extract: &Extract) -> Result<()> {
    let response = post_render(&Client::new(), base, request).await?;
    assert_eq!(response.status(), StatusCode::OK, "the extract renders");
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(JSON),
        "an extract answers bare JSON, not a pack"
    );
    assert!(
        response.headers().get(TRAILER).is_none(),
        "an extract announces no facts trailer"
    );
    let answered: Extract = serde_json::from_slice(&response.bytes().await?)?;
    assert_eq!(
        &answered, extract,
        "the client streams the answer's JSON as its bytes"
    );
    Ok(())
}

fn assert_document_extract(extract: &Extract) -> Result<()> {
    let text = extract.text.as_str();
    assert_eq!(
        text.split('\n').collect::<Vec<_>>(),
        DOCUMENT_LINES,
        "an extract gives each paragraph as a line, with its control characters"
    );
    assert_eq!(
        extract.places,
        Some(vec![0, offset(text, SECOND_PAGE)?]),
        "each page's place is where its first paragraph starts"
    );
    let expected = [
        run_over(text, WHITE_WORDS, HiddenKind::BackgroundColor)?,
        run_over(text, TINY_WORDS, HiddenKind::TinyFont)?,
        run_over(text, GONE_WORDS, HiddenKind::HiddenStyle)?,
        run_over(text, RIGHT_TO_LEFT_OVERRIDE, HiddenKind::BidiControl)?,
        run_over(text, ZERO_WIDTH_SPACE, HiddenKind::ZeroWidth)?,
    ];
    assert_eq!(
        extract.hidden_runs, expected,
        "each hidden run has its kind, and a left-to-right mark stays unflagged"
    );
    Ok(())
}

async fn assert_deck_extract(client: &RendererClient, source: &MockServer) -> Result<()> {
    let deck = office_target(DECK_ROUTE, FileKind::Slides, RenditionKind::Extract);
    let extract = extract_office(client, source, deck, FODP, DECK_FODP.len()).await?;
    assert_eq!(
        extract.text, DECK_TEXT,
        "a deck's text gives each frame's paragraphs, slide by slide, off-slide frames included"
    );
    assert_eq!(
        extract.places,
        Some(vec![0, offset(&extract.text, SECOND_SLIDE)?]),
        "each slide's place is where its text starts"
    );
    assert_eq!(
        extract.hidden_runs,
        [run_over(&extract.text, OFF_SLIDE, HiddenKind::OffPage)?],
        "text in a frame off its slide is hidden"
    );
    Ok(())
}

/// Asserts a hidden slide, which `pages` leaves out, has no place, and its text is hidden.
async fn assert_hidden_slide_extract(client: &RendererClient, source: &MockServer) -> Result<()> {
    let size = HIDDEN_SLIDE_FODP.len();
    let pages = office_target(HIDDEN_SLIDE_ROUTE, FileKind::Slides, RenditionKind::Pages);
    let (_, facts) = render_office(client, source, pages, FODP, size).await?;
    let extract = office_target(HIDDEN_SLIDE_ROUTE, FileKind::Slides, RenditionKind::Extract);
    let extract = extract_office(client, source, extract, FODP, size).await?;
    let places = extract
        .places
        .as_ref()
        .context("a deck always has places")?
        .len();
    assert_eq!(
        (facts.pages, facts.slide_hashes.as_ref().map(Vec::len)),
        (Some(u32::try_from(places)?), Some(places)),
        "a deck's places line up with its pages and slide hashes"
    );
    assert_eq!(
        extract.text, HIDDEN_SLIDE_TEXT,
        "a hidden slide's text stays in the extract"
    );
    assert_eq!(
        extract.hidden_runs,
        [run_over(
            &extract.text,
            HIDDEN_SLIDE_WORDS,
            HiddenKind::HiddenStyle
        )?],
        "a slide the deck itself hides has its text hidden by its own style"
    );
    assert_eq!(
        extract.places,
        Some(vec![0, offset(&extract.text, THIRD_SLIDE)?]),
        "each shown slide's place is where its text starts"
    );
    Ok(())
}

/// Asserts a deleted paragraph kept in tracked changes neither shows in the text nor shifts the places.
async fn assert_tracked_extract(client: &RendererClient, source: &MockServer) -> Result<()> {
    let tracked = office_target(TRACKED_ROUTE, FileKind::Document, RenditionKind::Extract);
    let extract = extract_office(client, source, tracked, FODT, TRACKED_FODT.len()).await?;
    assert_eq!(
        extract.text, TRACKED_TEXT,
        "a tracked deletion's text is gone from the extract"
    );
    assert!(
        extract.hidden_runs.is_empty(),
        "plain paragraphs around a tracked deletion hide nothing"
    );
    assert_eq!(
        extract.places,
        Some(vec![0, offset(&extract.text, SECOND_PAGE)?]),
        "each page's place counts only the paragraphs the text holds"
    );
    Ok(())
}

/// Asserts a document's own bookmarks named as the places run names its own leave each page at its first paragraph.
async fn assert_own_bookmarks_extract(client: &RendererClient, source: &MockServer) -> Result<()> {
    let size = OWN_BOOKMARKS_FODT.len();
    let pages = office_target(
        OWN_BOOKMARKS_ROUTE,
        FileKind::Document,
        RenditionKind::Pages,
    );
    let (_, facts) = render_office(client, source, pages, FODT, size).await?;
    let extract = office_target(
        OWN_BOOKMARKS_ROUTE,
        FileKind::Document,
        RenditionKind::Extract,
    );
    let extract = extract_office(client, source, extract, FODT, size).await?;
    assert_eq!(
        facts.pages,
        Some(u32::try_from(extract.places.as_ref().map_or(0, Vec::len))?),
        "each page has its place"
    );
    assert_eq!(
        extract.text, OWN_BOOKMARKS_TEXT,
        "a document's own bookmarks leave its text as it is"
    );
    assert!(
        extract.hidden_runs.is_empty(),
        "plain paragraphs hide nothing"
    );
    assert_eq!(
        extract.places,
        Some(vec![
            0,
            offset(&extract.text, SECOND_PAGE)?,
            offset(&extract.text, THIRD_PAGE)?
        ]),
        "each page's place is its first paragraph, whatever bookmarks of those names the document holds"
    );
    Ok(())
}

async fn assert_sheet_extract(client: &RendererClient, source: &MockServer) -> Result<()> {
    let sheet = office_target(SHEET_ROUTE, FileKind::Spreadsheet, RenditionKind::Extract);
    let extract = extract_office(client, source, sheet, FODS, SHEET_FODS.len()).await?;
    assert_eq!(
        extract.text, SHEET_TEXT,
        "cells are separated by tabs and rows by lines, each repeated row counted"
    );
    assert_eq!(
        extract.places,
        Some(vec![0, offset(&extract.text, NOTES_CELL)?]),
        "each sheet's place is where its text starts"
    );
    assert_eq!(
        extract.hidden_runs,
        [run_over(
            &extract.text,
            WHITE_CELL,
            HiddenKind::BackgroundColor
        )?],
        "a cell's white text on the white sheet is hidden"
    );
    Ok(())
}

/// Asserts the long document's extract gives one place a page of its still, each at a paragraph's start.
async fn assert_long_extract(
    client: &RendererClient,
    source: &MockServer,
    size: usize,
) -> Result<()> {
    let still = office_target(LONG_ROUTE, FileKind::Document, RenditionKind::Still);
    let (_, facts) = render_office(client, source, still, DOCX, size).await?;
    let pages = facts
        .pages
        .context("a document's still gives its page count")?;
    assert!(pages > 1, "the long document spans several pages");

    let target = office_target(LONG_ROUTE, FileKind::Document, RenditionKind::Extract);
    let extract = extract_office(client, source, target, DOCX, size).await?;
    let places = extract
        .places
        .as_ref()
        .context("the long document's pages are laid out in time")?;
    assert_eq!(
        places.len(),
        usize::try_from(pages)?,
        "each page has its place"
    );
    assert_eq!(places.first(), Some(&0), "the first page starts the text");
    assert!(
        places.windows(2).all(|pair| pair[0] < pair[1]),
        "each page of the long document starts after the page before it"
    );
    let numbers = places
        .iter()
        .map(|&place| paragraph_at(&extract.text, place))
        .collect::<Option<Vec<_>>>()
        .context("each page starts at a paragraph's line")?;
    let per_page = numbers
        .get(1)
        .copied()
        .context("the document has a second page")?;
    assert_eq!(
        numbers,
        (0..numbers.len())
            .map(|page| page * per_page)
            .collect::<Vec<_>>(),
        "each place is its page's first paragraph, as equal one-line paragraphs fill each page alike"
    );
    Ok(())
}

/// Asserts a document's date and time fields that update themselves extract as stand-ins, alike on each conversion,
/// and a fixed field as its own text.
async fn assert_live_fields(
    client: &RendererClient,
    source: &MockServer,
    target: Target,
    extension: &str,
    size: usize,
) -> Result<()> {
    let first = extract_office(client, source, target, extension, size).await?;
    let second = extract_office(client, source, target, extension, size).await?;
    assert_eq!(
        first, second,
        "two conversions of live fields give the same text, runs and hash"
    );
    assert_eq!(
        first.text, LIVE_FIELDS_TEXT,
        "a live date or time field shows its stand-in, and a fixed field its own text"
    );
    assert_eq!(
        first.hidden_runs,
        [run_over(
            &first.text,
            DATE_STAND_IN,
            HiddenKind::BackgroundColor
        )?],
        "a stand-in is hidden as its field's text would be"
    );
    Ok(())
}

/// Asserts cells whose formulas read the clock extract as their formulas, and a random cell alike on each conversion.
async fn assert_live_cells(client: &RendererClient, source: &MockServer) -> Result<()> {
    let target = office_target(
        LIVE_CELLS_ROUTE,
        FileKind::Spreadsheet,
        RenditionKind::Extract,
    );
    let size = LIVE_CELLS_FODS.len();
    let first = extract_office(client, source, target, FODS, size).await?;
    let second = extract_office(client, source, target, FODS, size).await?;
    assert_eq!(
        first, second,
        "two conversions of clock and random cells give the same text, runs and hash"
    );
    let random = first
        .text
        .strip_prefix(CLOCK_CELLS)
        .context("each clock cell shows its formula, in its row")?;
    assert!(
        random
            .parse::<f64>()
            .is_ok_and(|value| (0.0..1.0).contains(&value)),
        "a random cell shows its value"
    );
    assert_eq!(
        first.hidden_runs,
        [run_over(
            &first.text,
            TODAY_FORMULA,
            HiddenKind::BackgroundColor
        )?],
        "a clock cell's formula is hidden as its value would be"
    );
    Ok(())
}

fn office_request(
    source: &MockServer,
    target: Target,
    extension: &str,
    size: usize,
) -> Result<RenderRequest> {
    let mut request = render_request(source, target, size, target.rendition_kind.bound_limit())?;
    request.extension = Some(extension.to_owned());
    Ok(request)
}

fn office_target(
    route: &'static str,
    file_kind: FileKind,
    rendition_kind: RenditionKind,
) -> Target {
    Target::builder()
        .route(route)
        .kind(PreviewKind::Office)
        .file_kind(file_kind)
        .rendition_kind(rendition_kind)
        .build()
}

/// Asserts each of the two pages' view at `view_side` px on its long side and its strip at 160 px.
fn assert_page_parts(pack: &[u8], view_side: u32) -> Result<()> {
    let parts = read_pack(pack)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, PAGE_PARTS, "each page has a view and a strip");
    for part in parts {
        let image = load_from_memory(part.bytes)?;
        let side = if part.name.ends_with(STRIP_SUFFIX) {
            STRIP_SIDE
        } else {
            view_side
        };
        assert_eq!(
            image.width().max(image.height()),
            side,
            "each view has its pass's long side, and each strip 160 px"
        );
    }
    Ok(())
}

/// Asserts the still's three PNG parts, the largest at its advertised width and showing more than a blank page.
fn assert_still(pack: &[u8]) -> Result<()> {
    let parts = read_pack(pack)?;
    let names: Vec<_> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names, STILL_PARTS, "callers choose a still size");
    assert!(
        parts.iter().all(|part| part.media_type == PNG),
        "a page's still is a PNG, which keeps text sharp"
    );
    let largest = parts
        .iter()
        .find(|part| part.name == LARGEST_STILL_PART)
        .context("the still has its largest size")?;
    let image = load_from_memory(largest.bytes)?.to_rgba8();
    assert_eq!(
        image.width(),
        STILL_WIDTH,
        "the largest still has its advertised width"
    );
    let corner = image
        .get_pixel_checked(0, 0)
        .context("the still has a top-left corner")?;
    assert!(
        image.pixels().any(|pixel| pixel != corner),
        "the still shows the file's own content, not a blank page"
    );
    Ok(())
}

fn long_paragraphs() -> String {
    (0..LONG_PARAGRAPHS)
        .map(|index| format!("<text:p>Paragraph {index} {LONG_WORDS}</text:p>"))
        .collect()
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn offset(text: &str, needle: &str) -> Result<u64> {
    let start = text
        .find(needle)
        .context("the extract's text holds the words")?;
    Ok(u64::try_from(start)?)
}

/// The hidden run of `kind` over the first `needle` in `text`.
fn run_over(text: &str, needle: &str, kind: HiddenKind) -> Result<ExtractedRun> {
    let start = offset(text, needle)?;
    Ok(ExtractedRun::builder()
        .start(start)
        .end(start + u64::try_from(needle.len())?)
        .kind(kind)
        .build())
}

/// The number of the `Paragraph <n>` line starting at `place`, when one starts there.
fn paragraph_at(text: &str, place: u64) -> Option<usize> {
    let place = usize::try_from(place).ok()?;
    let line_start = place == 0 || text.get(..place)?.ends_with('\n');
    let number = text
        .get(place..)?
        .strip_prefix(LONG_LINE_START)?
        .split(' ')
        .next()?;
    number.parse().ok().filter(|_| line_start)
}

const CLOCK_CELLS: &str = "=NOW()\n=TODAY()\n";
const COMMENT_PARAGRAPH: &str = "<text:p>Note &lt;!-- hidden --&gt; end</text:p>";
const COMMENT_ROUTE: &str = "/render-sources/comment-docx";
const COMMENT_TEXT: &str = "Note <!-- hidden --> end";
const DATE_STAND_IN: &str = "[date]";
const DECK_ROUTE: &str = "/render-sources/deck-fodp";
const DECK_TEXT: &str = "First slide\nOff slide words\nSecond slide";
const DOCUMENT_LINES: [&str; 4] = [
    "Quarterly plan",
    "Visible words white words and tiny words and gone words.",
    "Order\u{202E}fed pass\u{200B}word caf\u{200E}e",
    SECOND_PAGE,
];
const DOCX: &str = "docx";
const DOCX_ROUTE: &str = "/render-sources/document-docx";
const FODP: &str = "fodp";
const FODS: &str = "fods";
const FODT: &str = "fodt";
const GONE_WORDS: &str = "gone words";
const HIDDEN_SLIDE_ROUTE: &str = "/render-sources/hidden-slide-fodp";
const HIDDEN_SLIDE_TEXT: &str = "First slide\nHidden slide words\nThird slide";
const HIDDEN_SLIDE_WORDS: &str = "Hidden slide words";
const HTML_COMMENT: &str = "<!-- hidden -->";
const JSON: &str = "application/json";
const LARGEST_STILL_PART: &str = "960";
const LIVE_CELLS_ROUTE: &str = "/render-sources/live-cells-fods";
const LIVE_DOCX_ROUTE: &str = "/render-sources/live-fields-docx";
const LIVE_FIELDS_ROUTE: &str = "/render-sources/live-fields-fodt";
const LIVE_FIELDS_TEXT: &str = "Dated [date] here\nTimed [time] here\nFixed 1/1/20 here";
const LONG_LINE_START: &str = "Paragraph ";
// Enough paragraphs of nearly a line each to fill several pages.
const LONG_PARAGRAPHS: usize = 300;
const LONG_ROUTE: &str = "/render-sources/long-docx";
const LONG_WORDS: &str = "with enough words to take most of a line on the page here.";
const NOTES_CELL: &str = "note";
const OFF_SLIDE: &str = "Off slide words";
const OWN_BOOKMARKS_ROUTE: &str = "/render-sources/own-bookmarks-fodt";
const OWN_BOOKMARKS_TEXT: &str = "First page with its own bookmarks\nSecond page\nThird page";
const PAGE_PARTS: [&str; 4] = ["1", "1/strip", "2", "2/strip"];
const PNG: &str = "image/png";
const RIGHT_TO_LEFT_OVERRIDE: &str = "\u{202E}";
const SECOND_PAGE: &str = "Second page";
const SECOND_SLIDE: &str = "Second slide";
const SHEET_ROUTE: &str = "/render-sources/sheet-fods";
const SHEET_TEXT: &str = "Item\tCost\nLamp\t12\nnote\nnote\nnote";
const STILL_PARTS: [&str; 3] = ["240", "480", "960"];
const STILL_WIDTH: u32 = 960;
const STRIP_SIDE: u32 = 160;
const STRIP_SUFFIX: &str = "/strip";
// Below the tall sheet's 2,097,151 bytes of text.
const TALL_BOUND: u64 = 1_000_000;
const TALL_CELL: &str = "x";
const TALL_ROUTE: &str = "/render-sources/tall-fods";
const TALL_ROWS: usize = 1_048_576;
const THIRD_PAGE: &str = "Third page";
const THIRD_SLIDE: &str = "Third slide";
const TINY_WORDS: &str = "tiny words";
const TODAY_FORMULA: &str = "=TODAY()";
const TRACKED_ROUTE: &str = "/render-sources/tracked-fodt";
const TRACKED_TEXT: &str = "First page\nSecond page";
const VIEW_SIDE: u32 = 1_600;
const WHITE_CELL: &str = "Cost";
const WHITE_WORDS: &str = "white words";
const ZERO_WIDTH_SPACE: &str = "\u{200B}";
