use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::str;
use std::time::Instant;

use lopdf::content::{Content, Operation};
use lopdf::{
    Dictionary, Document, Encoding, Error, LoadOptions, Object, ObjectId, Stream, dictionary,
};
use lorebay_messages::{Value, message};
use lorebay_renderer::{Extract, ExtractedRun, HiddenKind, PageText};
use lorebay_storage::StorageError;
use lorebay_types::{TextHiddenKind, TextHiddenRun, character_hidden_runs};
use typed_builder::TypedBuilder;

use self::line_moves::end_moved_lines;
use super::AgentFileError;
use super::metrics::workflow_metrics;
use crate::text_safety::find_first_secret;
use crate::{FileSettings, messages};

mod legacy_cmap;
mod line_moves;

pub(crate) const RUNS_LEN_BYTES: usize = 8;

const TEXT_UNREADABLE: Verdict = Verdict::CannotScan(Reason::TextLayerUnreadable);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Gap {
    None,
    Part,
    Whole,
}

#[derive(Clone, Debug)]
pub(crate) struct PdfPage {
    pub text: String,
    pub gap: Gap,
    pub hidden_runs: Vec<TextHiddenRun>,
}

#[derive(Debug)]
enum ComposeError {
    Secret(usize),
    TooLarge,
}

#[derive(Clone, Debug)]
pub(crate) struct PlainTextBuffer {
    bytes: Option<Vec<u8>>,
    validated: usize,
}

#[derive(Clone, Debug)]
pub enum Verdict {
    CannotScan(Reason),
    Clean,
    Secret(Place),
}

#[derive(Clone, Debug)]
pub enum Place {
    Line(usize),
    Page(usize),
}

#[derive(Clone, Debug)]
pub enum Reason {
    Encrypted,
    NotPdf,
    NotUtf8,
    OfficeUnreadable,
    TextLayerUnreadable,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ExtractedText {
    pub text: String,
    pub hidden_runs: Vec<TextHiddenRun>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RenderedAgentText {
    pub text: String,
    pub hidden_runs: u64,
    pub text_cut: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum FileReader {
    Agent,
    Person,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RefusalFile {
    pub name: String,
    pub reader: FileReader,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ScanOutcome {
    pub verdict: Verdict,
    pub extracted: Option<ExtractedText>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VisibleReadPlan {
    pub ranges: Vec<Range<u64>>,
    pub total_stripped_bytes: u64,
}

impl FileReader {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Person => "person",
        }
    }
}

impl Verdict {
    pub fn refusal(&self, file: &RefusalFile) -> Option<AgentFileError> {
        match self {
            Self::Clean => None,
            Self::Secret(place) => {
                let (place, number) = match place {
                    Place::Line(n) => ("line", *n),
                    Place::Page(n) => ("page", *n),
                };
                Some(AgentFileError::SecretFound {
                    detail: message!(
                        messages,
                        "file-secret-found",
                        reader = Value::Text(file.reader.as_str().to_owned()),
                        place = Value::Text(place.to_owned()),
                        file = Value::Text(file.name.clone()),
                        number = Value::Count(i64::try_from(number).unwrap_or(i64::MAX)),
                    ),
                })
            }
            Self::CannotScan(reason) => {
                let why = match reason {
                    Reason::Encrypted => "encrypted",
                    Reason::NotPdf => "not_pdf",
                    Reason::NotUtf8 => "not_utf8",
                    Reason::OfficeUnreadable => "office",
                    Reason::TextLayerUnreadable => "text_layer",
                };
                Some(AgentFileError::ScanUnfinished {
                    detail: message!(
                        messages,
                        "file-scan-unfinished",
                        why = Value::Text(why.to_owned()),
                        file = Value::Text(file.name.clone()),
                    ),
                })
            }
        }
    }
}

impl PlainTextBuffer {
    pub(crate) fn new() -> Self {
        Self {
            bytes: Some(Vec::new()),
            validated: 0,
        }
    }

    pub(crate) fn push(&mut self, chunk: &[u8]) {
        let Some(bytes) = self.bytes.as_mut() else {
            return;
        };
        if !chunk.iter().copied().all(is_text_byte) {
            self.bytes = None;
            return;
        }
        bytes.extend_from_slice(chunk);
        match str::from_utf8(&bytes[self.validated..]) {
            Ok(_) => self.validated = bytes.len(),
            Err(error) if error.error_len().is_none() => {
                self.validated += error.valid_up_to();
            }
            Err(_) => self.bytes = None,
        }
    }

    pub(crate) fn finish(self) -> Option<Vec<u8>> {
        let bytes = self.bytes?;
        (!bytes.is_empty() && self.validated == bytes.len()).then_some(bytes)
    }
}

pub(crate) fn is_named_inline(file_name: &str) -> bool {
    let kind = classify_file_kind(file_name);
    kind == "pdf" || is_own_text(kind)
}

/// Validates an untrusted renderer extract, scans its text for secrets, and returns the cleaned extract.
pub(crate) fn scan_extracted_office(extract: Extract) -> Option<ScanOutcome> {
    if !valid_extracted_office(&extract) {
        return None;
    }
    let hidden_runs = map_renderer_runs(&extract.hidden_runs);
    let secret_start = find_first_secret(&extract.text)
        .map(|secret| secret.range.start)
        .or_else(|| visible_secret_offset(&extract.text, &hidden_runs));
    if let Some(secret_start) = secret_start {
        let place = secret_place(&extract.text, extract.places.as_deref(), secret_start);
        return Some(ScanOutcome {
            verdict: Verdict::Secret(place),
            extracted: None,
        });
    }
    Some(ScanOutcome {
        verdict: Verdict::Clean,
        extracted: Some(ExtractedText {
            text: extract.text,
            hidden_runs,
        }),
    })
}

fn valid_extracted_office(extract: &Extract) -> bool {
    let text_len = extract.text.len();
    let mut previous: Option<(u64, u64)> = None;
    for run in &extract.hidden_runs {
        let (Ok(start), Ok(end)) = (usize::try_from(run.start), usize::try_from(run.end)) else {
            return false;
        };
        if start >= end
            || end > text_len
            || !extract.text.is_char_boundary(start)
            || !extract.text.is_char_boundary(end)
        {
            return false;
        }
        let current = (run.start, run.end);
        if previous.is_some_and(|prev| current < prev) {
            return false;
        }
        previous = Some(current);
    }
    if let Some(places) = &extract.places {
        let mut prev = 0_u64;
        for &place in places {
            if place < prev || place > text_len as u64 {
                return false;
            }
            prev = place;
        }
    }
    true
}

fn secret_place(text: &str, places: Option<&[u64]>, secret_start: usize) -> Place {
    let page = places
        .map(|places| places.partition_point(|&start| start <= secret_start as u64))
        .unwrap_or(0);
    if page > 0 {
        return Place::Page(page);
    }
    let line = text[..secret_start]
        .bytes()
        .filter(|&byte| byte == b'\n')
        .count()
        + 1;
    Place::Line(line)
}

/// Extracts and checks raw text; callers run this CPU-bound work on a blocking thread.
pub(crate) fn scan_and_extract(file_name: &str, bytes: &[u8], files: &FileSettings) -> ScanOutcome {
    let started = Instant::now();
    let kind = classify_file_kind(file_name);
    let outcome = scan_and_extract_inner(kind, bytes, files);
    let elapsed = started.elapsed();
    let verdict = match outcome.verdict {
        Verdict::CannotScan(_) => "cannot_scan",
        Verdict::Clean => "clean",
        Verdict::Secret(_) => "secret",
    };
    let duration_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    workflow_metrics().file_scan(verdict, elapsed);
    tracing::info!(kind, outcome = verdict, duration_ms, "file scan finished");
    outcome
}

fn scan_and_extract_inner(kind: &str, bytes: &[u8], files: &FileSettings) -> ScanOutcome {
    if kind == "pdf" {
        return scan_pdf(bytes, files);
    }
    let Ok(text) = str::from_utf8(bytes) else {
        return ScanOutcome {
            verdict: Verdict::CannotScan(Reason::NotUtf8),
            extracted: None,
        };
    };
    if let Some(secret) = find_first_secret(text) {
        return ScanOutcome {
            verdict: Verdict::Secret(Place::Line(secret.line)),
            extracted: None,
        };
    }
    // A stored extract records the check; an SVG's is empty, so agents and search get none of it.
    let kept = match kind {
        "svg" => Some(""),
        _ => is_own_text(kind).then_some(text),
    };
    ScanOutcome {
        verdict: Verdict::Clean,
        extracted: kept.map(|text| ExtractedText {
            text: text.to_owned(),
            hidden_runs: character_hidden_runs(text),
        }),
    }
}

pub(crate) fn encode_runs_header(
    runs: &[TextHiddenRun],
) -> Result<([u8; RUNS_LEN_BYTES], Vec<u8>), AgentFileError> {
    let runs_json = serde_json::to_vec(runs).map_err(anyhow::Error::from)?;
    let len = u64::try_from(runs_json.len()).map_err(anyhow::Error::from)?;
    Ok((len.to_be_bytes(), runs_json))
}

pub(crate) fn parse_runs_len(prefix: &[u8]) -> Result<u64, AgentFileError> {
    let header: [u8; RUNS_LEN_BYTES] = prefix
        .get(..RUNS_LEN_BYTES)
        .ok_or(StorageError::Corrupt)?
        .try_into()
        .map_err(|_| StorageError::Corrupt)?;
    Ok(u64::from_be_bytes(header))
}

pub(crate) fn parse_runs_json(bytes: &[u8]) -> Result<Vec<TextHiddenRun>, AgentFileError> {
    serde_json::from_slice(bytes).map_err(|_| StorageError::Corrupt.into())
}

/// The entries of a part of the runs' JSON array that ends with one; no run holds a brace, so each `}` ends an entry,
/// which follows its `[` or `,`.
pub(crate) fn parse_run_entries(
    part: &[u8],
) -> impl Iterator<Item = Result<TextHiddenRun, AgentFileError>> + '_ {
    part.split_inclusive(|&byte| byte == b'}').map(|entry| {
        serde_json::from_slice(entry.get(1..).unwrap_or_default())
            .map_err(|_| StorageError::Corrupt.into())
    })
}

pub(crate) fn merged_hidden_spans(
    runs: &[TextHiddenRun],
    raw_len: u64,
) -> Result<Vec<Range<u64>>, AgentFileError> {
    let mut spans = Vec::with_capacity(runs.len());
    for run in runs {
        if run.start > run.end || run.end > raw_len {
            return Err(StorageError::Corrupt.into());
        }
        if run.start < run.end {
            spans.push(run.start..run.end);
        }
    }
    spans.sort_unstable_by_key(|span| (span.start, span.end));
    let mut merged: Vec<Range<u64>> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = merged.last_mut()
            && span.start <= last.end
        {
            last.end = last.end.max(span.end);
        } else {
            merged.push(span);
        }
    }
    Ok(merged)
}

pub(crate) fn visible_read_plan(
    merged: &[Range<u64>],
    raw_len: u64,
    coalesce_gap: u64,
    limit: usize,
) -> VisibleReadPlan {
    let total_hidden: u64 = merged.iter().map(|span| span.end - span.start).sum();
    let total_stripped_bytes = raw_len.saturating_sub(total_hidden);
    let mut needed = Vec::new();
    let mut remaining = limit as u64;
    let mut pos = 0;
    for span in merged {
        push_visible_span(&mut needed, &mut remaining, pos..span.start);
        pos = pos.max(span.end);
    }
    push_visible_span(&mut needed, &mut remaining, pos..raw_len);
    let mut ranges: Vec<Range<u64>> = Vec::new();
    for span in needed {
        if let Some(last) = ranges.last_mut()
            && span.start - last.end < coalesce_gap
        {
            last.end = span.end;
        } else {
            ranges.push(span);
        }
    }
    VisibleReadPlan {
        ranges,
        total_stripped_bytes,
    }
}

pub(crate) fn render_agent_text(
    raw_text: &str,
    runs: &[TextHiddenRun],
    limit: usize,
) -> Result<RenderedAgentText, AgentFileError> {
    let merged = merged_hidden_spans(runs, raw_text.len() as u64)?;
    let mut stripped = String::with_capacity(raw_text.len().min(limit));
    let mut pos = 0usize;
    for span in &merged {
        let start = usize::try_from(span.start).map_err(|_| StorageError::Corrupt)?;
        let end = usize::try_from(span.end).map_err(|_| StorageError::Corrupt)?;
        if start > pos {
            stripped.push_str(raw_text.get(pos..start).ok_or(StorageError::Corrupt)?);
        }
        // Validate that the excised run ends on a UTF-8 character boundary.
        let _ = raw_text.get(start..end).ok_or(StorageError::Corrupt)?;
        pos = end;
    }
    if pos < raw_text.len() {
        stripped.push_str(
            raw_text
                .get(pos..raw_text.len())
                .ok_or(StorageError::Corrupt)?,
        );
    }
    let total_stripped_bytes = stripped.len() as u64;
    let text_cut = if stripped.len() > limit {
        let end = stripped.floor_char_boundary(limit);
        stripped.truncate(end);
        Some(format_text_cut(total_stripped_bytes, limit))
    } else {
        None
    };
    Ok(RenderedAgentText {
        text: stripped,
        hidden_runs: runs.len() as u64,
        text_cut,
    })
}

pub(crate) fn render_ranged_chunks(
    chunks: &[(u64, Vec<u8>)],
    merged: &[Range<u64>],
    total_stripped_bytes: u64,
    hidden_runs: u64,
    limit: usize,
) -> Result<RenderedAgentText, AgentFileError> {
    let cap = usize::try_from(total_stripped_bytes.min(limit as u64)).unwrap_or(limit);
    let mut visible = Vec::with_capacity(cap);
    for (base, bytes) in chunks {
        collect_chunk_visible(&mut visible, *base, bytes, merged);
    }
    let truncated = total_stripped_bytes > limit as u64;
    let text = match str::from_utf8(&visible) {
        Ok(valid) => valid.to_owned(),
        Err(error) if truncated && error.error_len().is_none() => {
            str::from_utf8(&visible[..error.valid_up_to()])
                .map_err(|_| StorageError::Corrupt)?
                .to_owned()
        }
        Err(_) => return Err(StorageError::Corrupt.into()),
    };
    Ok(RenderedAgentText {
        text,
        hidden_runs,
        text_cut: truncated.then(|| format_text_cut(total_stripped_bytes, limit)),
    })
}

/// A file's size in decimal megabytes, rounded up to a tenth, such as `11 MB` or `2.5 MB`.
pub(crate) fn format_decimal_mb(bytes: u64) -> String {
    let tenths = bytes.div_ceil(TENTH_MEGABYTE);
    match tenths % 10 {
        0 => format!("{} MB", tenths / 10),
        rest => format!("{}.{rest} MB", tenths / 10),
    }
}

/// How much of a longer text a read gives; both sizes are rounded up, so the total stays above.
fn format_text_cut(total_stripped_bytes: u64, limit: usize) -> String {
    let total = if total_stripped_bytes < 10 * TENTH_MEGABYTE {
        format!("{} KB", total_stripped_bytes.div_ceil(1_000))
    } else {
        let tenths = total_stripped_bytes.div_ceil(TENTH_MEGABYTE);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    };
    message!(
        messages,
        "file-text-cut",
        limit = Value::Size(limit as u64),
        total = Value::Text(total)
    )
    .english()
}

/// Markdown, plain text, code, JSON and CSV, whose text is their bytes.
pub(crate) fn is_own_text(kind: &str) -> bool {
    matches!(kind, "markdown" | "plain_text" | "code" | "json" | "csv")
}

/// Each LF ends a line, a CR before it belongs to the break, and a last line without one counts.
pub(crate) fn text_line_count(text: &str) -> u64 {
    text.bytes().filter(|&byte| byte == b'\n').count() as u64
        + u64::from(!text.is_empty() && !text.ends_with('\n'))
}

pub fn classify_file_kind(file_name: &str) -> &'static str {
    let base = file_name.rsplit('/').next().unwrap_or(file_name);
    let name = base.to_ascii_lowercase();
    if name == ".env" || name.starts_with(".env.") {
        return "code";
    }
    let extension = base
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif"
        | "heic" => "image",
        "svg" => "svg",
        "pdf" => "pdf",
        "md" | "markdown" | "mdx" => "markdown",
        "txt" | "log" => "plain_text",
        "csv" | "tsv" => "csv",
        "json" => "json",
        "doc" | "docx" | "odt" | "fodt" | "rtf" => "document",
        "ppt" | "pptx" | "odp" | "fodp" => "slides",
        "xls" | "xlsx" | "ods" | "fods" => "spreadsheet",
        "mp4" | "mov" | "webm" | "mkv" | "avi" => "video",
        "mp3" | "wav" | "ogg" | "m4a" | "flac" | "aac" => "audio",
        "html" | "htm" => "page",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" => "archive",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "rb" | "php" | "sh" | "bash" | "zsh" | "sql" | "yaml" | "yml" | "toml"
        | "xml" | "css" | "scss" | "env" | "ini" | "cfg" | "conf" | "properties" => "code",
        _ => "other",
    }
}

const TENTH_MEGABYTE: u64 = 100_000;

/// Allows backspace, tab, LF, form feed, CR and ESC alongside printable and non-ASCII UTF-8 bytes.
pub(super) fn is_text_byte(byte: u8) -> bool {
    !matches!(byte, 0x00..=0x07 | 0x0B | 0x0E..=0x1A | 0x1C..=0x1F | 0x7F)
}

fn collect_chunk_visible(visible: &mut Vec<u8>, base: u64, bytes: &[u8], merged: &[Range<u64>]) {
    let end = base + bytes.len() as u64;
    let mut cursor = base;
    for span in merged {
        if span.end <= cursor {
            continue;
        }
        if span.start >= end {
            break;
        }
        if span.start > cursor {
            visible
                .extend_from_slice(&bytes[(cursor - base) as usize..(span.start - base) as usize]);
        }
        cursor = cursor.max(span.end);
    }
    if cursor < end {
        visible.extend_from_slice(&bytes[(cursor - base) as usize..]);
    }
}

fn push_visible_span(needed: &mut Vec<Range<u64>>, remaining: &mut u64, span: Range<u64>) {
    if *remaining == 0 || span.start >= span.end {
        return;
    }
    let take = (span.end - span.start).min(*remaining);
    needed.push(span.start..span.start + take);
    *remaining -= take;
}

/// Recovers readable text and applies the renderer's visibility where the page texts align.
pub(crate) fn reread_pdf(
    bytes: &[u8],
    rendered: &[PageText],
    files: &FileSettings,
) -> Option<Result<(ExtractedText, bool), usize>> {
    let mut pages = pdf_pages(bytes, files).ok()?;
    if pages.len() != rendered.len() {
        return None;
    }
    let mut changed = false;
    let mut verified = true;
    for (page, candidate) in pages.iter_mut().zip(rendered) {
        let (page_changed, page_verified) = reread_page(page, candidate);
        changed |= page_changed;
        verified &= page_verified;
    }
    if !changed && !verified {
        return None;
    }
    match compose(&pages, files.scanned_pdf_size) {
        Ok(extracted) => Some(Ok((extracted, verified))),
        Err(ComposeError::Secret(page)) => Some(Err(page)),
        Err(ComposeError::TooLarge) => None,
    }
}

fn reread_page(page: &mut PdfPage, candidate: &PageText) -> (bool, bool) {
    let verified = candidate.visibility_verified && !candidate.unread;
    if page.gap != Gap::None {
        let recovered = apply_rendered_page(page, candidate);
        return (recovered, recovered && verified);
    }
    let prefix = page.text.trim_end();
    if !valid_page_text(candidate) || prefix != candidate.text.trim_end() {
        return (false, false);
    }
    let end = prefix.len() as u64;
    let count = page.hidden_runs.len();
    page.hidden_runs.extend(
        map_renderer_runs(&candidate.hidden_runs)
            .into_iter()
            .filter(|run| run.start < end)
            .map(|run| TextHiddenRun {
                end: run.end.min(end),
                ..run
            }),
    );
    (page.hidden_runs.len() != count, verified)
}

fn scan_pdf(bytes: &[u8], files: &FileSettings) -> ScanOutcome {
    let pages = match pdf_pages(bytes, files) {
        Ok(pages) => pages,
        Err(verdict) => {
            return ScanOutcome {
                verdict,
                extracted: None,
            };
        }
    };
    match compose(&pages, files.scanned_pdf_size) {
        Ok(extracted) => ScanOutcome {
            verdict: Verdict::Clean,
            extracted: Some(extracted),
        },
        Err(ComposeError::Secret(page)) => ScanOutcome {
            verdict: Verdict::Secret(Place::Page(page)),
            extracted: None,
        },
        Err(ComposeError::TooLarge) => ScanOutcome {
            verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
            extracted: None,
        },
    }
}

fn pdf_pages(bytes: &[u8], files: &FileSettings) -> Result<Vec<PdfPage>, Verdict> {
    let mut document = load_pdf(bytes, files.scanned_pdf_size)?;
    let pages = document.get_pages();
    if pages.is_empty() {
        return Err(Verdict::CannotScan(Reason::NotPdf));
    }
    if pages.len() > files.scanned_pdf_pages {
        return Err(Verdict::CannotScan(Reason::TextLayerUnreadable));
    }
    let raw_pages = extract_raw_pages(&document, &pages, files)?;
    check_raw_secrets(&raw_pages)?;
    if raw_pages.iter().any(|page| page.decoded.is_some()) {
        for page in &raw_pages {
            if page.decoded.is_none() {
                legacy_cmap::check_other_page_graphics(&document, page.id, files.scanned_pdf_size)
                    .ok_or(TEXT_UNREADABLE)?;
            }
        }
    }
    mark_page_gaps(&mut document, raw_pages, files.scanned_pdf_size)
}

fn load_pdf(bytes: &[u8], text_limit: usize) -> Result<Document, Verdict> {
    let document = match Document::load_mem_with_options(
        bytes,
        LoadOptions::with_max_decompressed_size(text_limit),
    ) {
        Ok(document) => document,
        Err(Error::Decryption(_)) => return Err(Verdict::CannotScan(Reason::Encrypted)),
        Err(_) => return Err(Verdict::CannotScan(Reason::NotPdf)),
    };
    if document.is_encrypted() {
        return Err(Verdict::CannotScan(Reason::Encrypted));
    }
    Ok(document)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RawPage {
    number: u32,
    id: ObjectId,
    text: String,
    decoded: Option<PdfPage>,
    projection_has_secret: bool,
}

fn extract_raw_pages(
    document: &Document,
    pages: &BTreeMap<u32, ObjectId>,
    files: &FileSettings,
) -> Result<Vec<RawPage>, Verdict> {
    let mut used = 0_usize;
    let mut result = Vec::with_capacity(pages.len());
    for (&page_num, &page_id) in pages {
        if !result.is_empty() {
            used = used.saturating_add(1);
        }
        let remaining = files
            .scanned_pdf_size
            .checked_sub(used)
            .ok_or(TEXT_UNREADABLE)?;
        let (text, decoded, projection_has_secret) =
            match legacy_cmap::read_page(document, page_id, remaining)? {
                Some(reading) => (
                    reading.raw,
                    Some(reading.page),
                    reading.projection_has_secret,
                ),
                None => (
                    document
                        .extract_text_with_limit(&[page_num], remaining)
                        .map_err(|_| TEXT_UNREADABLE)?,
                    None,
                    false,
                ),
            };
        if text.len() > remaining {
            return Err(TEXT_UNREADABLE);
        }
        used += text.len();
        result.push(
            RawPage::builder()
                .number(page_num)
                .id(page_id)
                .text(text)
                .decoded(decoded)
                .projection_has_secret(projection_has_secret)
                .build(),
        );
    }
    Ok(result)
}

fn check_raw_secrets(raw_pages: &[RawPage]) -> Result<(), Verdict> {
    let mut joined = String::new();
    let mut page_starts = Vec::with_capacity(raw_pages.len());
    for page in raw_pages {
        if !page_starts.is_empty() {
            joined.push('\n');
        }
        page_starts.push(joined.len());
        joined.push_str(&page.text);
    }
    if let Some(secret) = find_first_secret(&joined) {
        return Err(Verdict::Secret(Place::Page(page_for(
            &page_starts,
            secret.range.start,
        ))));
    }
    for (index, raw) in raw_pages.iter().enumerate() {
        if raw.projection_has_secret {
            return Err(Verdict::Secret(Place::Page(index + 1)));
        }
    }
    Ok(())
}

fn mark_page_gaps(
    document: &mut Document,
    raw_pages: Vec<RawPage>,
    text_limit: usize,
) -> Result<Vec<PdfPage>, Verdict> {
    // Finish one page at a time so cloned drawing operations never accumulate across pages;
    // reextract_page only swaps the page's Contents reference temporarily and never mutates streams.
    let mut remaining = text_limit;
    let mut pages = Vec::with_capacity(raw_pages.len());
    for raw in raw_pages {
        if !pages.is_empty() {
            remaining = remaining.checked_sub(1).ok_or(TEXT_UNREADABLE)?;
        }
        let page = raw.decoded.unwrap_or_else(|| {
            let inspection = inspect_page(document, raw.id, text_limit);
            finish_page_gap(
                document,
                (raw.number, raw.id),
                raw.text,
                inspection,
                remaining,
            )
        });
        remaining = remaining
            .checked_sub(page.text.len())
            .ok_or(TEXT_UNREADABLE)?;
        pages.push(page);
    }
    Ok(pages)
}

enum PageInspection {
    Clean,
    Filtered(Vec<Operation>),
    Relined(Vec<Operation>),
    Whole,
}

fn inspect_page(document: &Document, page_id: ObjectId, text_limit: usize) -> PageInspection {
    let Ok(fonts) = document.get_page_fonts(page_id) else {
        return PageInspection::Whole;
    };
    let unmapped = unmapped_type0_fonts(document, &fonts, text_limit);
    let Some(content) = document
        .get_page_content_with_limit(page_id, text_limit)
        .ok()
        .and_then(|bytes| Content::decode(&bytes).ok())
    else {
        return if unmapped.is_empty() {
            PageInspection::Clean
        } else {
            PageInspection::Whole
        };
    };
    let (kept, removed_any) = filter_unmapped_operations(&content.operations, &unmapped);
    let kept_count = kept.len();
    let lined = end_moved_lines(kept);
    if removed_any {
        PageInspection::Filtered(lined)
    } else if lined.len() > kept_count {
        PageInspection::Relined(lined)
    } else {
        PageInspection::Clean
    }
}

fn filter_unmapped_operations(
    ops: &[Operation],
    unmapped: &BTreeSet<Vec<u8>>,
) -> (Vec<Operation>, bool) {
    let mut kept = Vec::with_capacity(ops.len());
    let mut font_stack = Vec::new();
    let mut current_unmapped = false;
    let mut removed_any = false;
    for op in ops {
        match op.operator.as_str() {
            "q" => font_stack.push(current_unmapped),
            "Q" => current_unmapped = font_stack.pop().unwrap_or(false),
            "Tf" => {
                current_unmapped = op
                    .operands
                    .first()
                    .and_then(|obj| obj.as_name().ok())
                    .is_some_and(|name| unmapped.contains(name));
            }
            "Tj" | "TJ" | "'" | "\"" if current_unmapped && has_text_bytes(op) => {
                removed_any = true;
                continue;
            }
            _ => {}
        }
        kept.push(op.clone());
    }
    (kept, removed_any)
}

fn has_text_bytes(op: &Operation) -> bool {
    match op.operator.as_str() {
        "Tj" | "'" => matches!(
            op.operands.first(),
            Some(Object::String(bytes, _)) if !bytes.is_empty()
        ),
        "\"" => matches!(
            op.operands.get(2),
            Some(Object::String(bytes, _)) if !bytes.is_empty()
        ),
        "TJ" => matches!(
            op.operands.first(),
            Some(Object::Array(items))
                if items
                    .iter()
                    .any(|item| matches!(item, Object::String(bytes, _) if !bytes.is_empty()))
        ),
        _ => false,
    }
}

fn finish_page_gap(
    document: &mut Document,
    (page_num, page_id): (u32, ObjectId),
    raw_text: String,
    inspection: PageInspection,
    text_limit: usize,
) -> PdfPage {
    match inspection {
        PageInspection::Whole => empty_whole_page(),
        PageInspection::Clean => strip_replacement_marks(raw_text, false),
        PageInspection::Relined(ops) => {
            let relined = reextract_page(document, page_id, page_num, ops, text_limit)
                .filter(|text| text.replace('\n', "") == raw_text.replace('\n', ""));
            strip_replacement_marks(relined.unwrap_or(raw_text), false)
        }
        PageInspection::Filtered(ops) => {
            match reextract_page(document, page_id, page_num, ops, text_limit) {
                Some(text) => strip_replacement_marks(text, true),
                None => empty_whole_page(),
            }
        }
    }
}

fn empty_whole_page() -> PdfPage {
    PdfPage {
        text: String::new(),
        gap: Gap::Whole,
        hidden_runs: Vec::new(),
    }
}

fn strip_replacement_marks(text: String, force_gap: bool) -> PdfPage {
    let had_replacement = text.contains('\u{FFFD}');
    if !force_gap && !had_replacement {
        return PdfPage {
            text,
            gap: Gap::None,
            hidden_runs: Vec::new(),
        };
    }
    let cleaned = if had_replacement {
        text.replace('\u{FFFD}', "")
    } else {
        text
    };
    if has_non_whitespace(&cleaned) {
        PdfPage {
            text: cleaned,
            gap: Gap::Part,
            hidden_runs: Vec::new(),
        }
    } else {
        empty_whole_page()
    }
}

fn reextract_page(
    document: &mut Document,
    page_id: ObjectId,
    page_num: u32,
    operations: Vec<Operation>,
    text_limit: usize,
) -> Option<String> {
    let encoded = Content { operations }.encode().ok()?;
    let orig_contents = document
        .get_dictionary(page_id)
        .ok()
        .and_then(|dict| dict.get(b"Contents").ok().cloned());
    let temp_id = document.add_object(Stream::new(dictionary! {}, encoded));
    document
        .get_dictionary_mut(page_id)
        .ok()?
        .set("Contents", Object::Reference(temp_id));
    let extracted = document.extract_text_with_limit(&[page_num], text_limit);
    if let Ok(dict) = document.get_dictionary_mut(page_id) {
        match orig_contents {
            Some(orig) => dict.set("Contents", orig),
            None => {
                dict.remove(b"Contents");
            }
        }
    }
    document.objects.remove(&temp_id);
    extracted.ok()
}

fn unmapped_type0_fonts(
    document: &Document,
    fonts: &BTreeMap<Vec<u8>, &Dictionary>,
    text_limit: usize,
) -> BTreeSet<Vec<u8>> {
    fonts
        .iter()
        .filter(|(_, dict)| {
            dict.get(b"Subtype")
                .and_then(Object::as_name)
                .ok()
                .is_some_and(|subtype| subtype == b"Type0")
                && matches!(
                    dict.get_font_encoding_with_limit(document, text_limit),
                    Ok(Encoding::OneByteEncoding(_))
                )
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn compose(pages: &[PdfPage], text_limit: usize) -> Result<ExtractedText, ComposeError> {
    let any_content = pages
        .iter()
        .any(|page| page.gap != Gap::None || !page.text.is_empty());
    if !any_content {
        return Ok(ExtractedText {
            text: String::new(),
            hidden_runs: Vec::new(),
        });
    }
    let mut text = String::new();
    // Charge only extracted bytes against the PDF text budget so server-added unread notes never
    // turn a valid upload into a refusal; each page gets at most one bounded note line.
    let mut extracted_bytes = 0_usize;
    let mut page_starts = Vec::with_capacity(pages.len());
    let mut hidden_runs = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            text.push('\n');
            extracted_bytes = extracted_bytes.saturating_add(1);
        }
        page_starts.push(text.len());
        let page_num = index + 1;
        match page.gap {
            Gap::Whole => text.push_str(&unread_note(page_num, Gap::Whole)),
            Gap::Part => {
                text.push_str(&unread_note(page_num, Gap::Part));
                text.push('\n');
                rebase_runs(&mut hidden_runs, &page.hidden_runs, text.len() as u64);
                text.push_str(&page.text);
                extracted_bytes = extracted_bytes.saturating_add(page.text.len());
            }
            Gap::None => {
                rebase_runs(&mut hidden_runs, &page.hidden_runs, text.len() as u64);
                text.push_str(&page.text);
                extracted_bytes = extracted_bytes.saturating_add(page.text.len());
            }
        }
        if extracted_bytes > text_limit {
            return Err(ComposeError::TooLarge);
        }
    }
    hidden_runs.extend(character_hidden_runs(&text));
    hidden_runs.sort_by_key(|run| (run.start, run.end, run.kind as u8));
    hidden_runs.dedup();
    if let Some(secret) = find_first_secret(&text) {
        return Err(ComposeError::Secret(page_for(
            &page_starts,
            secret.range.start,
        )));
    }
    if let Some(secret_offset) = visible_secret_offset(&text, &hidden_runs) {
        return Err(ComposeError::Secret(page_for(&page_starts, secret_offset)));
    }
    Ok(ExtractedText { text, hidden_runs })
}

fn strip_hidden(text: &str, runs: &[TextHiddenRun]) -> Option<(String, Vec<(usize, usize)>)> {
    let merged = merged_hidden_spans(runs, text.len() as u64).ok()?;
    if merged.is_empty() {
        return None;
    }
    let mut visible = String::with_capacity(text.len());
    let mut offsets: Vec<(usize, usize)> = Vec::new();
    let mut pos = 0_usize;
    for span in merged {
        let start = usize::try_from(span.start).ok()?;
        let end = usize::try_from(span.end).ok()?;
        if start > pos {
            offsets.push((visible.len(), pos));
            visible.push_str(text.get(pos..start)?);
        }
        pos = end;
    }
    if pos < text.len() {
        offsets.push((visible.len(), pos));
        visible.push_str(text.get(pos..)?);
    }
    Some((visible, offsets))
}

fn visible_secret_offset(text: &str, runs: &[TextHiddenRun]) -> Option<usize> {
    if runs.is_empty() {
        return None;
    }
    let (visible, offsets) = strip_hidden(text, runs)?;
    let secret = find_first_secret(&visible)?;
    let idx = offsets
        .partition_point(|(vis_start, _)| *vis_start <= secret.range.start)
        .saturating_sub(1);
    let (vis_start, raw_start) = offsets.get(idx).copied()?;
    Some(raw_start + (secret.range.start - vis_start))
}

fn page_for(page_starts: &[usize], offset: usize) -> usize {
    page_starts.partition_point(|start| *start <= offset)
}

fn rebase_runs(target: &mut Vec<TextHiddenRun>, runs: &[TextHiddenRun], offset: u64) {
    target.extend(runs.iter().map(|run| TextHiddenRun {
        start: run.start + offset,
        end: run.end + offset,
        kind: run.kind,
    }));
}

fn unread_note(page: usize, gap: Gap) -> String {
    let kind = match gap {
        Gap::Part => "part",
        Gap::Whole | Gap::None => "whole",
    };
    let line = message!(
        messages,
        "file-page-unread",
        gap = Value::Text(kind.to_owned()),
        page = Value::Count(i64::try_from(page).unwrap_or(i64::MAX)),
    )
    .english();
    format!("[{line}]")
}

fn apply_rendered_page(page: &mut PdfPage, candidate: &PageText) -> bool {
    if page.gap == Gap::None || !valid_page_text(candidate) {
        return false;
    }
    let mapped_runs = map_renderer_runs(&candidate.hidden_runs);
    let mut check_runs = mapped_runs.clone();
    check_runs.extend(character_hidden_runs(&candidate.text));
    let stripped = strip_hidden(&candidate.text, &check_runs);
    let visible = stripped
        .as_ref()
        .map_or(candidate.text.as_str(), |(text, _)| text.as_str());
    let existing = strip_hidden(&page.text, &page.hidden_runs);
    let existing = existing
        .as_ref()
        .map_or(page.text.as_str(), |(text, _)| text.as_str());
    if non_ws_count(visible) <= non_ws_count(existing) {
        return false;
    }
    if page.gap == Gap::Part && !preserves_tokens(existing, visible) {
        return false;
    }
    page.text.clone_from(&candidate.text);
    page.hidden_runs = mapped_runs;
    page.gap = if candidate.unread {
        Gap::Part
    } else {
        Gap::None
    };
    true
}

fn valid_page_text(candidate: &PageText) -> bool {
    if candidate.text.chars().any(|ch| {
        matches!(ch, '\0' | '\u{FFFD}' | '\u{FFFE}')
            || (ch.is_control() && !matches!(ch, '\n' | '\t'))
    }) {
        return false;
    }
    candidate.hidden_runs.iter().all(|run| {
        let (Ok(start), Ok(end)) = (usize::try_from(run.start), usize::try_from(run.end)) else {
            return false;
        };
        start <= end
            && end <= candidate.text.len()
            && candidate.text.is_char_boundary(start)
            && candidate.text.is_char_boundary(end)
    })
}

fn map_renderer_runs(runs: &[ExtractedRun]) -> Vec<TextHiddenRun> {
    runs.iter()
        .map(|run| TextHiddenRun {
            start: run.start,
            end: run.end,
            kind: match run.kind {
                HiddenKind::BackgroundColor => TextHiddenKind::BackgroundColor,
                HiddenKind::BidiControl => TextHiddenKind::BidiControl,
                HiddenKind::HiddenStyle => TextHiddenKind::HiddenStyle,
                HiddenKind::HtmlComment => TextHiddenKind::HtmlComment,
                HiddenKind::OffPage => TextHiddenKind::OffPage,
                HiddenKind::TinyFont => TextHiddenKind::TinyFont,
                HiddenKind::ZeroWidth => TextHiddenKind::ZeroWidth,
            },
        })
        .collect()
}

fn has_non_whitespace(text: &str) -> bool {
    text.chars().any(|ch| !ch.is_whitespace())
}

fn non_ws_count(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

fn preserves_tokens(existing: &str, candidate: &str) -> bool {
    let mut candidate_chars = candidate.chars().filter(|ch| !ch.is_whitespace());
    for needed in existing.chars().filter(|ch| !ch.is_whitespace()) {
        if !candidate_chars.any(|ch| ch == needed) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{FileReader, RefusalFile};
    use std::iter::repeat_n;
    use std::ops::Range;

    use lopdf::{Document, Object, ObjectId, Stream, dictionary};
    use lorebay_types::character_hidden_runs;

    use super::{
        RenderedAgentText, VisibleReadPlan, classify_file_kind, merged_hidden_spans,
        render_agent_text, render_ranged_chunks, scan_and_extract, visible_read_plan,
    };
    use crate::FileSettings;

    #[test]
    fn scan_attributes_raw_secrets_and_explains_unreadable_text() {
        let budget_pdf = pdf_over_text_budget();
        let cases: &[(&str, &[u8], &str, &str)] = &[
            ("large.pdf", &budget_pdf, "file.scan_unfinished", "text layer"),
            (
                "deploy/.env.production",
                b"password=secret12",
                "file.secret_found",
                "line 1",
            ),
            (
                "broken.pdf",
                b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\nxref\n0 2\n0000000000 65535 f \n0000000009 00000 n \ntrailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n38\n%%EOF\n",
                "file.scan_unfinished",
                "as a PDF",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/first-secret.pdf"),
                "file.secret_found",
                "page 1",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/secret.pdf"),
                "file.secret_found",
                "page 2",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/after-empty.pdf"),
                "file.secret_found",
                "page 2",
            ),
            (
                "file.pdf",
                include_bytes!("../../tests/fixtures/spanning.pdf"),
                "file.secret_found",
                "page 2",
            ),
        ];
        for (name, bytes, code, place) in cases {
            let files = FileSettings::default();
            let refusal = scan_and_extract(name, bytes, &files)
                .verdict
                .refusal(&RefusalFile {
                    name: (*name).to_owned(),
                    reader: FileReader::Agent,
                });
            let error = refusal.unwrap_or_else(|| panic!("{name} was accepted"));
            assert_eq!(error.code(), *code);
            assert!(error.to_string().contains(place), "{error}");
            assert!(!error.to_string().contains("secret12"));
            assert!(!error.to_string().contains("store it again"), "{error}");
        }
        assert_eq!(classify_file_kind("deploy/.env.production"), "code");
    }

    enum LegacyScan {
        Refused,
        Secret,
        Text(&'static str),
    }

    const LEGACY_SCANS: &[(&str, &[&str], LegacyScan)] = &[
        ("GBK-EUC-H", &["<D6D0CEC4> Tj"], LegacyScan::Text("中文\n")),
        ("GBK2K-H", &["<82308130> Tj"], LegacyScan::Text("㒣\n")),
        ("ETen-B5-H", &["<A4A4A4E5> Tj"], LegacyScan::Text("中文\n")),
        ("HKscs-B5-H", &["<8740> Tj"], LegacyScan::Text("䏰\n")),
        (
            "90ms-RKSJ-H",
            &["<93FA967B> Tj"],
            LegacyScan::Text("日本\n"),
        ),
        ("Ext-RKSJ-H", &["<93FA967B> Tj"], LegacyScan::Text("日本\n")),
        ("Add-RKSJ-H", &["<93FA967B> Tj"], LegacyScan::Text("日本\n")),
        ("EUC-V", &["<C6FCCBDC> Tj"], LegacyScan::Text("日本\n")),
        (
            "KSCms-UHC-H",
            &["<C7D1B1DB> Tj"],
            LegacyScan::Text("한글\n"),
        ),
        (
            "GBK-EUC-H",
            &["[<D6D0CEC4>] TJ (Example) Tj"],
            LegacyScan::Text("中文 Example\n"),
        ),
        (
            "GBK-EUC-H",
            &["[<D6D0CEC4> ( password=REDACTED)] TJ 200 0 Td (Notes) Tj"],
            LegacyScan::Text("中文 password=REDACTED Notes\n"),
        ),
        (
            "GBK-EUC-H",
            &[
                "<D6D0CEC4> Tj",
                "/F2 12 Tf q /F1 12 Tf <D6D0CEC4> Tj Q ( Kept) Tj /F3 12 Tf <0001> Tj",
            ],
            LegacyScan::Text("中文\n\n[Page 2: some of its text can't be read]\n中文 Kept\n"),
        ),
        ("GBK-EUC-H", &["() Tj"], LegacyScan::Refused),
        ("GBK-EUC-H", &["[() 200 ()] TJ"], LegacyScan::Refused),
        ("GBK-EUC-H", &["<D6> Tj"], LegacyScan::Refused),
        (
            "Ext-RKSJ-H",
            &["<93FA967B8CEA938C8B9E> Tj"],
            LegacyScan::Text("日本語東京\n"),
        ),
        (
            "90ms-RKSJ-H",
            &["<816781688740955C7E> Tj"],
            LegacyScan::Text("“”①表~\n"),
        ),
        ("ETen-B5-H", &["<A2AF> Tj"], LegacyScan::Text("０\n")),
        ("GBK-EUC-H", &["($100) Tj"], LegacyScan::Text("¥100\n")),
        (
            "KSC-EUC-H",
            &[r#"("password": "ab\\"cdefgh") Tj"#],
            LegacyScan::Refused,
        ),
        ("GBK-EUC-H", &["<7E> Tj"], LegacyScan::Refused),
        ("90ms-RKSJ-H", &["<5C> Tj"], LegacyScan::Refused),
        ("B5pc-H", &["<FD41636D65> Tj"], LegacyScan::Refused),
        ("KSCpc-EUC-H", &["<81B0A1FE> Tj"], LegacyScan::Refused),
        ("KSCpc-EUC-H", &["<A141> Tj"], LegacyScan::Refused),
        ("CNS-EUC-H", &["<A1A1> Tj"], LegacyScan::Refused),
        (
            "GBK-EUC-H",
            &[
                "/F2 12 Tf (Latin) Tj",
                "<D6D0CEC4> Tj (password=secret12) Tj",
            ],
            LegacyScan::Secret,
        ),
        (
            "GBK-EUC-H",
            &[
                "/F2 12 Tf (Latin) Tj",
                "<D6D0CEC4> Tj [(pass)] TJ /F2 12 Tf (word=secret12) Tj",
            ],
            LegacyScan::Secret,
        ),
        (
            "GBK-EUC-H",
            &[
                "/F2 12 Tf (Latin) Tj",
                "<D6D0CEC4> Tj [(Summary)] TJ (Bearer secret12secret12) Tj",
            ],
            LegacyScan::Secret,
        ),
        (
            "GBK-EUC-H",
            &[
                "/F2 12 Tf (Latin) Tj",
                "<D6D0CEC4> Tj (pass) Tj 3 Tr (hidden) Tj 0 Tr (word=secret12) Tj",
            ],
            LegacyScan::Secret,
        ),
        (
            "GBK-EUC-H",
            &[
                "/F2 12 Tf (Latin) Tj",
                "<D6D0CEC4> Tj (pass) Tj 24 0.01 Td (word=secret12) Tj",
            ],
            LegacyScan::Secret,
        ),
    ];

    #[test]
    fn scan_checks_legacy_cjk_encodings() {
        for (cmap, shows, expected) in LEGACY_SCANS {
            let pages: Vec<_> = shows
                .iter()
                .map(|show| format!("BT /F1 12 Tf {show} ET"))
                .collect();
            let pages: Vec<_> = pages.iter().map(String::as_str).collect();
            let pdf = legacy_pdf(cmap, &pages);
            let scan = scan_and_extract("file.pdf", &pdf, &FileSettings::default());
            let refusal = scan.verdict.refusal(&RefusalFile {
                name: "file.pdf".to_owned(),
                reader: FileReader::Agent,
            });
            match expected {
                LegacyScan::Text(text) => {
                    assert!(refusal.is_none(), "{cmap} {shows:?}: {:?}", scan.verdict);
                    assert_eq!(scan.extracted.unwrap().text, *text, "{cmap} {shows:?}");
                }
                LegacyScan::Refused => assert_eq!(
                    refusal
                        .unwrap_or_else(|| panic!("{cmap} {shows:?} was accepted"))
                        .code(),
                    "file.scan_unfinished",
                    "{cmap} {shows:?}"
                ),
                LegacyScan::Secret => {
                    let error = refusal.unwrap_or_else(|| panic!("{cmap} {shows:?} was accepted"));
                    assert_eq!(error.code(), "file.secret_found", "{cmap} {shows:?}");
                    assert!(error.to_string().contains("page 2"), "{error}");
                    assert!(!error.to_string().contains("secret12"));
                }
            }
        }
    }

    #[test]
    fn scan_ends_a_line_where_text_moves_to_another_line() {
        // /F2 is a Latin font and /F1 a legacy Chinese one, which has its own reader.
        let cases = [
            (
                "/F2 12 Tf (First) Tj 0 -14 Td (second) Tj 2 4 Td (nd) Tj 1 0 0 1 72 600 Tm (Third) Tj",
                "First\nsecondnd\nThird\n",
            ),
            (
                "/F1 12 Tf <D6D0CEC4> Tj 0 -14 Td <D6D0CEC4> Tj",
                "中文\n中文\n",
            ),
            (
                "/F2 12 Tf 14 TL 1 0 0 1 72 700 Tm (One) Tj T* (tw) Tj 1 0 0 1 84 686 Tm (o) Tj",
                "One\ntwo\n",
            ),
            (
                "/F2 12 Tf 0 1 -1 0 300 100 Tm (Turned) Tj 0 -14 Td (text) Tj",
                "Turned\ntext\n",
            ),
            (
                "/F2 12 Tf 14 TL 1 0 0 1 72 700 Tm (One) Tj q /F2 40 Tf 100 TL Q T* (tw) Tj 1 0 0 1 84 686 Tm (o) Tj 0 -14 Td (three) Tj",
                "One\ntwo\nthree\n",
            ),
        ];
        for (show, expected) in cases {
            let pdf = legacy_pdf("GBK-EUC-H", &[&format!("BT {show} ET")]);
            let scan = scan_and_extract("file.pdf", &pdf, &FileSettings::default());
            assert_eq!(scan.extracted.unwrap().text, expected, "{show}");
        }
    }

    #[test]
    fn scan_hides_invisible_legacy_text() {
        use lorebay_types::TextHiddenKind;

        let pdf = legacy_pdf(
            "GBK-EUC-H",
            &["BT /F1 12 Tf <D6D0> Tj q 3 Tr <CEC4> Tj Q <D6D0> Tj ET"],
        );
        let files = FileSettings::default();
        let extracted = scan_and_extract("file.pdf", &pdf, &files)
            .extracted
            .unwrap();
        assert_eq!(extracted.text, "中文中\n");
        assert_eq!(extracted.hidden_runs.len(), 1);
        assert_eq!(extracted.hidden_runs[0].kind, TextHiddenKind::HiddenStyle);
        let visible =
            render_agent_text(&extracted.text, &extracted.hidden_runs, files.scanned_text);
        assert_eq!(visible.unwrap().text, "中中\n");
    }

    fn legacy_pdf(cmap: &str, pages: &[&str]) -> Vec<u8> {
        let mut doc = Document::load_mem(&shared_content_pdf()).unwrap();
        let page_ids = doc.get_pages();
        for (&id, content) in page_ids.values().zip(pages) {
            let mut resources = doc
                .get_dictionary(id)
                .unwrap()
                .get(b"Resources")
                .unwrap()
                .as_dict()
                .unwrap()
                .clone();
            let fonts = resources.get_mut(b"Font").unwrap().as_dict_mut().unwrap();
            let identity = fonts.get(b"F1").unwrap().as_reference().unwrap();
            fonts.set("F1", legacy_font(&mut doc, identity, cmap));
            fonts.set("F3", identity);
            let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
            let page = doc.get_dictionary_mut(id).unwrap();
            page.set("Resources", resources);
            page.set("Contents", stream);
        }
        let parent = doc
            .get_dictionary(page_ids[&1])
            .unwrap()
            .get(b"Parent")
            .unwrap()
            .as_reference()
            .unwrap();
        let root = doc.get_dictionary_mut(parent).unwrap();
        root.set("Count", pages.len() as i64);
        root.set(
            "Kids",
            page_ids
                .values()
                .take(pages.len())
                .copied()
                .map(Object::Reference)
                .collect::<Vec<_>>(),
        );
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        pdf
    }

    fn legacy_font(doc: &mut Document, identity: ObjectId, cmap: &str) -> ObjectId {
        let mut font = doc.get_dictionary(identity).unwrap().clone();
        font.set("Encoding", Object::Name(cmap.as_bytes().to_vec()));
        let descendant_id = font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        let mut descendant = doc.get_dictionary(descendant_id).unwrap().clone();
        let ordering = match cmap {
            name if name.starts_with("GB") => "GB1",
            name if name.contains("-B5") || name.starts_with("B5") || name.starts_with("CNS") => {
                "CNS1"
            }
            name if name.starts_with("KSC") => "Korea1",
            _ => "Japan1",
        };
        descendant.set(
            "CIDSystemInfo",
            dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal(ordering),
                "Supplement" => 0,
            },
        );
        font.set(
            "DescendantFonts",
            vec![Object::Reference(doc.add_object(descendant))],
        );
        doc.add_object(font)
    }

    #[test]
    fn shared_content_and_reread_protect_latin_and_hidden_secrets() {
        use super::{Gap, pdf_pages, reread_pdf};
        use lorebay_renderer::{ExtractedRun, HiddenKind, PageText};

        let pdf = shared_content_pdf();
        let files = FileSettings::default();
        let parsed = pdf_pages(&pdf, &files).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(
            parsed
                .iter()
                .all(|page| page.gap == Gap::Part && page.text.contains("Kept"))
        );

        // A hidden run splitting a secret must still be refused after stripping.
        let secret_split = vec![
            PageText::builder()
                .text("Kept passHIDDENword=secret12".to_owned())
                .unread(false)
                .hidden_runs(vec![
                    ExtractedRun::builder()
                        .start(9_u64)
                        .end(15_u64)
                        .kind(HiddenKind::OffPage)
                        .build(),
                ])
                .build(),
            PageText::builder()
                .text("Kept more".to_owned())
                .unread(false)
                .build(),
        ];
        assert_eq!(
            reread_pdf(&pdf, &secret_split, &files)
                .unwrap()
                .unwrap_err(),
            1
        );
    }

    #[test]
    fn notes_past_text_budget_and_in_word_recovery_succeed() {
        use super::{Gap, PdfPage, apply_rendered_page, compose};
        use lorebay_renderer::PageText;

        let text_limit = FileSettings::default().scanned_pdf_size;
        let pages = vec![
            PdfPage {
                text: String::new(),
                gap: Gap::Whole,
                hidden_runs: Vec::new(),
            },
            PdfPage {
                text: "a".repeat(text_limit - 1),
                gap: Gap::None,
                hidden_runs: Vec::new(),
            },
        ];
        let composed =
            compose(&pages, text_limit).expect("notes do not exhaust extracted text budget");
        assert!(
            composed
                .text
                .starts_with("[Page 1: its text can't be read]\n")
        );
        assert!(composed.text.len() > text_limit);

        let mut partial = PdfPage {
            text: "日語".to_owned(),
            gap: Gap::Part,
            hidden_runs: Vec::new(),
        };
        let recovered = PageText::builder()
            .text("日本語".to_owned())
            .unread(false)
            .build();
        assert!(apply_rendered_page(&mut partial, &recovered));
        assert_eq!(partial.text, "日本語");
        assert_eq!(partial.gap, Gap::None);

        use super::filter_unmapped_operations;
        use lopdf::content::Content;
        use std::collections::BTreeSet;
        let content = Content::decode(b"BT /F1 12 Tf () Tj [100 -200 ()] TJ ET").unwrap();
        let unmapped = BTreeSet::from([b"F1".to_vec()]);
        let (_, removed) = filter_unmapped_operations(&content.operations, &unmapped);
        assert!(!removed);
        let nonempty = Content::decode(b"BT /F1 12 Tf <0041> Tj ET").unwrap();
        let (_, removed) = filter_unmapped_operations(&nonempty.operations, &unmapped);
        assert!(removed);
    }

    fn shared_content_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        let desc_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType0",
            "BaseFont" => "UnknownCID",
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
        });
        let unmapped = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "UnknownCID",
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![desc_id.into()],
        });
        let latin = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let shared = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F2 12 Tf q /F1 12 Tf <0001> Tj Q (Kept) Tj ET".to_vec(),
        ));
        let resources = dictionary! { "Font" => dictionary! { "F1" => unmapped, "F2" => latin } };
        let media_box = vec![0.into(), 0.into(), 612.into(), 792.into()];
        let p1 = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "MediaBox" => media_box.clone(),
            "Contents" => shared, "Resources" => resources.clone(),
        });
        let p2 = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "MediaBox" => media_box,
            "Contents" => shared, "Resources" => resources,
        });
        doc.objects.insert(
            pages_id,
            dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => vec![p1.into(), p2.into()] }
                .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        pdf
    }

    #[test]
    fn render_agent_text_and_range_plan_cut_and_strip_runs() {
        let scanned_text = FileSettings::default().scanned_text;
        for (why, raw, expected_text, expected_count, expected_cut, expected_ranges) in
            render_cases()
        {
            let runs = character_hidden_runs(&raw);
            let rendered = render_agent_text(&raw, &runs, scanned_text).expect(why);
            assert_eq!(
                rendered,
                RenderedAgentText {
                    text: expected_text.clone(),
                    hidden_runs: expected_count,
                    text_cut: expected_cut.clone(),
                },
                "{why}"
            );
            let merged = merged_hidden_spans(&runs, raw.len() as u64).expect(why);
            let plan = visible_read_plan(&merged, raw.len() as u64, 65_536, scanned_text);
            let total_stripped =
                raw.len() as u64 - merged.iter().map(|span| span.end - span.start).sum::<u64>();
            assert_eq!(
                plan,
                VisibleReadPlan {
                    ranges: expected_ranges,
                    total_stripped_bytes: total_stripped,
                },
                "{why}"
            );
            let chunks: Vec<_> = plan
                .ranges
                .iter()
                .map(|r| {
                    (
                        r.start,
                        raw.as_bytes()[r.start as usize..r.end as usize].to_vec(),
                    )
                })
                .collect();
            let ranged = render_ranged_chunks(
                &chunks,
                &merged,
                plan.total_stripped_bytes,
                runs.len() as u64,
                scanned_text,
            )
            .expect(why);
            assert_eq!(ranged, rendered, "{why}");
        }
    }

    type RenderCase = (
        &'static str,
        String,
        String,
        u64,
        Option<String>,
        Vec<Range<u64>>,
    );

    fn ranges(pairs: &[(u64, u64)]) -> Vec<Range<u64>> {
        pairs.iter().map(|&(start, end)| start..end).collect()
    }

    fn render_cases() -> Vec<RenderCase> {
        let scanned_text = FileSettings::default().scanned_text;
        vec![
            (
                "plain text stays unchanged with zero hidden runs",
                "hello world".to_owned(),
                "hello world".to_owned(),
                0,
                None,
                ranges(&[(0, 11)]),
            ),
            (
                "overlapping HTML comment and zero-width char merge and count both runs",
                "a<!--\u{200B}-->b\u{202E}c".to_owned(),
                "abc".to_owned(),
                3,
                None,
                ranges(&[(0, 16)]),
            ),
            (
                "text 1 byte past 1 MB formats as 1.1 MB",
                "x".repeat(scanned_text + 1),
                "x".repeat(scanned_text),
                0,
                Some("first 1 MB of 1.1 MB".to_owned()),
                ranges(&[(0, scanned_text as u64)]),
            ),
            (
                "2.4 MB text formats as 2.4 MB",
                "a".repeat(2_400_000),
                "a".repeat(scanned_text),
                0,
                Some("first 1 MB of 2.4 MB".to_owned()),
                ranges(&[(0, scanned_text as u64)]),
            ),
            (
                "multi-byte UTF-8 character at 1 MB boundary is not split",
                format!("{}é", "a".repeat(scanned_text - 1)),
                "a".repeat(scanned_text - 1),
                0,
                Some("first 1 MB of 1.1 MB".to_owned()),
                ranges(&[(0, scanned_text as u64)]),
            ),
            (
                "hidden block larger than coalesce gap splits into two range reads",
                format!("head<!--{}-->{}", "h".repeat(70_000), "b".repeat(1_199_996)),
                format!("head{}", "b".repeat(scanned_text - 4)),
                1,
                Some("first 1 MB of 1.2 MB".to_owned()),
                ranges(&[(0, 4), (70_011, 1_070_007)]),
            ),
        ]
    }

    fn pdf_over_text_budget() -> Vec<u8> {
        let mut document =
            Document::load_mem(include_bytes!("../../tests/fixtures/spanning.pdf")).unwrap();
        let mut content = b"BT /F1 12 Tf (".to_vec();
        content.extend(repeat_n(b'x', 9 * 1024 * 1024));
        content.extend_from_slice(b") Tj ET");
        let mut stream = Stream::new(dictionary! {}, content);
        stream.compress().unwrap();
        let content_id = document.add_object(stream);
        for page_id in document.get_pages().values() {
            document
                .get_dictionary_mut(*page_id)
                .unwrap()
                .set("Contents", content_id);
        }
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }
}
