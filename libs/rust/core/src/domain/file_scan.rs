use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::str;

use lopdf::content::{Content, Operation};
use lopdf::{
    Dictionary, Document, Encoding, Error, LoadOptions, Object, ObjectId, Stream, dictionary,
};
use lorebay_messages::{Value, message};
use lorebay_renderer::{ExtractedRun, HiddenKind, PageText};
use lorebay_storage::StorageError;
use lorebay_types::{TextHiddenKind, TextHiddenRun, character_hidden_runs};
use typed_builder::TypedBuilder;

use super::AgentFileError;
use crate::messages;
use crate::text_safety::find_first_secret;

pub(crate) const AGENT_TEXT_LIMIT: usize = 1_000_000;
// Joined page text stays within a single in-memory scanning budget.
pub(crate) const MAX_PDF_TEXT_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const RUNS_LEN_BYTES: usize = 8;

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
    NotUtf8,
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

impl Verdict {
    pub fn refusal(&self, file_name: &str) -> Option<AgentFileError> {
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
                        place = Value::Text(place.to_owned()),
                        file = Value::Text(file_name.to_owned()),
                        number = Value::Count(i64::try_from(number).unwrap_or(i64::MAX)),
                    ),
                })
            }
            Self::CannotScan(reason) => {
                let why = match reason {
                    Reason::Encrypted => "encrypted",
                    Reason::NotUtf8 => "not_utf8",
                    Reason::TextLayerUnreadable => "text_layer",
                };
                Some(AgentFileError::ScanUnfinished {
                    detail: message!(
                        messages,
                        "file-scan-unfinished",
                        why = Value::Text(why.to_owned()),
                        file = Value::Text(file_name.to_owned()),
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

/// Extracts and checks raw text; callers run this CPU-bound work on a blocking thread.
pub(crate) fn scan_and_extract(file_name: &str, bytes: &[u8]) -> ScanOutcome {
    let kind = classify_file_kind(file_name);
    if kind == "pdf" {
        return scan_pdf(bytes);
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
    ScanOutcome {
        verdict: Verdict::Clean,
        extracted: is_own_text(kind).then(|| ExtractedText {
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
) -> VisibleReadPlan {
    let total_hidden: u64 = merged.iter().map(|span| span.end - span.start).sum();
    let total_stripped_bytes = raw_len.saturating_sub(total_hidden);
    let mut needed = Vec::new();
    let mut remaining = AGENT_TEXT_LIMIT as u64;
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
) -> Result<RenderedAgentText, AgentFileError> {
    let merged = merged_hidden_spans(runs, raw_text.len() as u64)?;
    let mut stripped = String::with_capacity(raw_text.len().min(AGENT_TEXT_LIMIT));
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
    let text_cut = if stripped.len() > AGENT_TEXT_LIMIT {
        let end = stripped.floor_char_boundary(AGENT_TEXT_LIMIT);
        stripped.truncate(end);
        Some(format_text_cut(total_stripped_bytes))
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
) -> Result<RenderedAgentText, AgentFileError> {
    let cap = usize::try_from(total_stripped_bytes.min(AGENT_TEXT_LIMIT as u64))
        .unwrap_or(AGENT_TEXT_LIMIT);
    let mut visible = Vec::with_capacity(cap);
    for (base, bytes) in chunks {
        collect_chunk_visible(&mut visible, *base, bytes, merged);
    }
    let truncated = total_stripped_bytes > AGENT_TEXT_LIMIT as u64;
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
        text_cut: truncated.then(|| format_text_cut(total_stripped_bytes)),
    })
}

pub(crate) fn decimal_mb_tenths(bytes: u64) -> u64 {
    bytes.div_ceil(TEXT_CUT_STEP_BYTES)
}

pub(crate) fn format_text_cut(total_stripped_bytes: u64) -> String {
    let tenths = decimal_mb_tenths(total_stripped_bytes).max(MIN_OVER_LIMIT_TENTHS);
    format!("first 1 MB of {}.{} MB", tenths / 10, tenths % 10)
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

// Upload scanning must bound inflated object and cross-reference streams before extraction.
const MAX_PDF_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;
// Bounds recursive Form XObject inspection during gap detection.
const MAX_FORM_DEPTH: usize = 8;
// lopdf rebuilds the page tree per extraction call, so cap that quadratic work.
const MAX_PDF_PAGES: usize = 1024;
const MIN_OVER_LIMIT_TENTHS: u64 = 11;
const TEXT_CUT_STEP_BYTES: u64 = 100_000;

/// Allows backspace, tab, LF, form feed, CR and ESC alongside printable and non-ASCII UTF-8 bytes.
fn is_text_byte(byte: u8) -> bool {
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

/// Re-reads `bytes` and substitutes `rendered` text only on pages with gaps that it safely recovers.
pub(crate) fn reread_pdf(
    bytes: &[u8],
    rendered: &[PageText],
) -> Option<Result<ExtractedText, usize>> {
    let mut pages = pdf_pages(bytes).ok()?;
    if pages.len() != rendered.len() {
        return None;
    }
    let mut changed = false;
    for (page, candidate) in pages.iter_mut().zip(rendered) {
        if apply_rendered_page(page, candidate) {
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    match compose(&pages) {
        Ok(extracted) => Some(Ok(extracted)),
        Err(ComposeError::Secret(page)) => Some(Err(page)),
        Err(ComposeError::TooLarge) => None,
    }
}

fn scan_pdf(bytes: &[u8]) -> ScanOutcome {
    let pages = match pdf_pages(bytes) {
        Ok(pages) => pages,
        Err(verdict) => {
            return ScanOutcome {
                verdict,
                extracted: None,
            };
        }
    };
    match compose(&pages) {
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

fn pdf_pages(bytes: &[u8]) -> Result<Vec<PdfPage>, Verdict> {
    let mut document = load_pdf(bytes)?;
    let pages = document.get_pages();
    if pages.is_empty() || pages.len() > MAX_PDF_PAGES {
        return Err(Verdict::CannotScan(Reason::TextLayerUnreadable));
    }
    let raw_pages = extract_raw_pages(&document, &pages)?;
    check_raw_secrets(&raw_pages)?;
    Ok(mark_page_gaps(&mut document, raw_pages))
}

fn load_pdf(bytes: &[u8]) -> Result<Document, Verdict> {
    let document = match Document::load_mem_with_options(
        bytes,
        LoadOptions::with_max_decompressed_size(MAX_PDF_DECOMPRESSED_BYTES),
    ) {
        Ok(document) => document,
        Err(Error::Decryption(_)) => return Err(Verdict::CannotScan(Reason::Encrypted)),
        Err(_) => return Err(Verdict::CannotScan(Reason::TextLayerUnreadable)),
    };
    if document.is_encrypted() {
        return Err(Verdict::CannotScan(Reason::Encrypted));
    }
    Ok(document)
}

fn extract_raw_pages(
    document: &Document,
    pages: &BTreeMap<u32, ObjectId>,
) -> Result<Vec<(u32, ObjectId, String)>, Verdict> {
    let mut used = 0_usize;
    let mut result = Vec::with_capacity(pages.len());
    for (&page_num, &page_id) in pages {
        if !result.is_empty() {
            used = used.saturating_add(1);
        }
        let Some(remaining) = MAX_PDF_TEXT_BYTES.checked_sub(used) else {
            return Err(Verdict::CannotScan(Reason::TextLayerUnreadable));
        };
        let Ok(page_text) = document.extract_text_with_limit(&[page_num], remaining) else {
            return Err(Verdict::CannotScan(Reason::TextLayerUnreadable));
        };
        if page_text.len() > remaining {
            return Err(Verdict::CannotScan(Reason::TextLayerUnreadable));
        }
        used += page_text.len();
        result.push((page_num, page_id, page_text));
    }
    Ok(result)
}

fn check_raw_secrets(raw_pages: &[(u32, ObjectId, String)]) -> Result<(), Verdict> {
    let mut joined = String::new();
    let mut page_starts = Vec::with_capacity(raw_pages.len());
    for (_, _, page_text) in raw_pages {
        if !page_starts.is_empty() {
            joined.push('\n');
        }
        page_starts.push(joined.len());
        joined.push_str(page_text);
    }
    if let Some(secret) = find_first_secret(&joined) {
        let page = page_starts.partition_point(|start| *start <= secret.range.start);
        return Err(Verdict::Secret(Place::Page(page)));
    }
    Ok(())
}

fn mark_page_gaps(
    document: &mut Document,
    raw_pages: Vec<(u32, ObjectId, String)>,
) -> Vec<PdfPage> {
    // Inspect original streams before any temporary page-local re-extraction.
    let inspected: Vec<PageInspection> = raw_pages
        .iter()
        .map(|(_, page_id, text)| inspect_page(document, *page_id, text))
        .collect();
    raw_pages
        .into_iter()
        .zip(inspected)
        .map(|((page_num, page_id, raw_text), inspection)| {
            finish_page_gap(document, (page_num, page_id), raw_text, inspection)
        })
        .collect()
}

enum PageInspection {
    Clean,
    Gap {
        filtered_ops: Option<Vec<Operation>>,
        form_gap: bool,
    },
    Whole,
}

fn inspect_page(document: &Document, page_id: ObjectId, raw_text: &str) -> PageInspection {
    let Ok(fonts) = document.get_page_fonts(page_id) else {
        return PageInspection::Whole;
    };
    let unmapped = unmapped_type0_fonts(document, &fonts);
    let has_xobjects = page_has_xobjects(document, page_id);
    if unmapped.is_empty() && !has_xobjects {
        return PageInspection::Clean;
    }
    let Ok(bytes) = document.get_page_content_with_limit(page_id, MAX_PDF_DECOMPRESSED_BYTES)
    else {
        return PageInspection::Whole;
    };
    let Ok(content) = Content::decode(&bytes) else {
        return PageInspection::Whole;
    };
    let mut visited = BTreeSet::new();
    let resources = document
        .get_page_resources(page_id)
        .ok()
        .and_then(|(dict, _)| dict);
    let scan = scan_operations(
        document,
        &content.operations,
        (&unmapped, resources),
        (raw_text, 0),
        &mut visited,
    );
    if scan.removed_any || scan.form_gap {
        PageInspection::Gap {
            filtered_ops: scan.removed_any.then_some(scan.kept),
            form_gap: scan.form_gap,
        }
    } else {
        PageInspection::Clean
    }
}

struct OpScan {
    kept: Vec<Operation>,
    removed_any: bool,
    form_gap: bool,
}

fn scan_operations(
    document: &Document,
    ops: &[Operation],
    (unmapped, resources): (&BTreeSet<Vec<u8>>, Option<&Dictionary>),
    (raw_text, depth): (&str, usize),
    visited: &mut BTreeSet<ObjectId>,
) -> OpScan {
    let mut kept = if unmapped.is_empty() {
        Vec::new()
    } else {
        Vec::with_capacity(ops.len())
    };
    let mut font_stack = Vec::new();
    let mut current_unmapped = false;
    let mut removed_any = false;
    let mut form_gap = false;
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
            "Tj" | "TJ" | "'" | "\"" if current_unmapped => {
                removed_any = true;
                continue;
            }
            "Do" if depth < MAX_FORM_DEPTH => {
                let name = op.operands.first().and_then(|obj| obj.as_name().ok());
                if let (Some(name), Some(res)) = (name, resources)
                    && form_xobject_has_gap(document, res, name, (raw_text, depth + 1), visited)
                {
                    form_gap = true;
                }
            }
            _ => {}
        }
        if !unmapped.is_empty() {
            kept.push(op.clone());
        }
    }
    OpScan {
        kept,
        removed_any,
        form_gap,
    }
}

fn finish_page_gap(
    document: &mut Document,
    (page_num, page_id): (u32, ObjectId),
    raw_text: String,
    inspection: PageInspection,
) -> PdfPage {
    match inspection {
        PageInspection::Whole => empty_whole_page(),
        PageInspection::Clean => strip_replacement_marks(raw_text, false),
        PageInspection::Gap {
            filtered_ops: None,
            form_gap,
        } => strip_replacement_marks(raw_text, form_gap),
        PageInspection::Gap {
            filtered_ops: Some(ops),
            ..
        } => match reextract_page(document, page_id, page_num, ops) {
            Some(text) => strip_replacement_marks(text, true),
            None => empty_whole_page(),
        },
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
    let extracted = document.extract_text_with_limit(&[page_num], MAX_PDF_TEXT_BYTES);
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
) -> BTreeSet<Vec<u8>> {
    fonts
        .iter()
        .filter(|(_, dict)| {
            dict.get(b"Subtype")
                .and_then(Object::as_name)
                .ok()
                .is_some_and(|subtype| subtype == b"Type0")
                && matches!(
                    dict.get_font_encoding_with_limit(document, MAX_PDF_DECOMPRESSED_BYTES),
                    Ok(Encoding::OneByteEncoding(_))
                )
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn page_has_xobjects(document: &Document, page_id: ObjectId) -> bool {
    document
        .get_page_resources(page_id)
        .ok()
        .and_then(|(dict, _)| dict)
        .and_then(|res| res.get_deref(b"XObject", document).ok())
        .and_then(|obj| obj.as_dict().ok())
        .is_some_and(|dict| !dict.is_empty())
}

fn form_xobject_has_gap(
    document: &Document,
    resources: &Dictionary,
    name: &[u8],
    (raw_text, depth): (&str, usize),
    visited: &mut BTreeSet<ObjectId>,
) -> bool {
    let Ok(xobjs) = resources
        .get_deref(b"XObject", document)
        .and_then(Object::as_dict)
    else {
        return false;
    };
    let Ok(Object::Reference(form_id)) = xobjs.get(name) else {
        return false;
    };
    if !visited.insert(*form_id) {
        return false;
    }
    let Ok(stream) = document.get_object(*form_id).and_then(Object::as_stream) else {
        return false;
    };
    if stream.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
        return false;
    }
    let Ok(bytes) = stream.decompressed_content_with_limit(MAX_PDF_DECOMPRESSED_BYTES) else {
        return true;
    };
    let Ok(content) = Content::decode(&bytes) else {
        return true;
    };
    let form_res = stream
        .dict
        .get_deref(b"Resources", document)
        .and_then(Object::as_dict)
        .ok()
        .or(Some(resources));
    let form_fonts = form_res
        .map(|res| collect_fonts(document, res))
        .unwrap_or_default();
    let unmapped = unmapped_type0_fonts(document, &form_fonts);
    let has_text_op = content
        .operations
        .iter()
        .any(|op| matches!(op.operator.as_str(), "Tj" | "TJ" | "'" | "\""));
    if has_text_op && !has_non_whitespace(raw_text) {
        return true;
    }
    let scan = scan_operations(
        document,
        &content.operations,
        (&unmapped, form_res),
        (raw_text, depth),
        visited,
    );
    scan.removed_any || scan.form_gap
}

fn collect_fonts<'a>(
    document: &'a Document,
    resources: &'a Dictionary,
) -> BTreeMap<Vec<u8>, &'a Dictionary> {
    let mut fonts = BTreeMap::new();
    let Ok(font_dict) = resources
        .get_deref(b"Font", document)
        .and_then(Object::as_dict)
    else {
        return fonts;
    };
    for (name, value) in font_dict.iter() {
        let dict = match value {
            Object::Reference(id) => document.get_dictionary(*id).ok(),
            Object::Dictionary(dict) => Some(dict),
            _ => None,
        };
        if let Some(dict) = dict {
            fonts.insert(name.clone(), dict);
        }
    }
    fonts
}

fn compose(pages: &[PdfPage]) -> Result<ExtractedText, ComposeError> {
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
    let mut page_starts = Vec::with_capacity(pages.len());
    let mut hidden_runs = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            text.push('\n');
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
            }
            Gap::None => {
                rebase_runs(&mut hidden_runs, &page.hidden_runs, text.len() as u64);
                text.push_str(&page.text);
            }
        }
        if text.len() > MAX_PDF_TEXT_BYTES {
            return Err(ComposeError::TooLarge);
        }
    }
    hidden_runs.extend(character_hidden_runs(&text));
    hidden_runs.sort_by_key(|run| (run.start, run.end));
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
    if non_ws_count(visible) <= non_ws_count(&page.text) {
        return false;
    }
    if page.gap == Gap::Part && !preserves_tokens(&page.text, visible) {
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
                HiddenKind::BackgroundColor | HiddenKind::HiddenStyle => {
                    TextHiddenKind::HiddenStyle
                }
                HiddenKind::BidiControl => TextHiddenKind::BidiControl,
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
    let mut rest = candidate;
    for token in existing.split_whitespace() {
        let Some(pos) = rest.find(token) else {
            return false;
        };
        rest = &rest[pos + token.len()..];
    }
    true
}

#[cfg(test)]
mod tests {
    use std::iter::repeat_n;
    use std::ops::Range;

    use lopdf::{Document, Object, Stream, dictionary};
    use lorebay_types::character_hidden_runs;

    use super::{
        AGENT_TEXT_LIMIT, RenderedAgentText, VisibleReadPlan, classify_file_kind,
        merged_hidden_spans, render_agent_text, render_ranged_chunks, scan_and_extract,
        visible_read_plan,
    };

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
                "text layer",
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
            let refusal = scan_and_extract(name, bytes).verdict.refusal(name);
            let error = refusal.unwrap_or_else(|| panic!("{name} was accepted"));
            assert_eq!(error.code(), *code);
            assert!(error.to_string().contains(place), "{error}");
            assert!(!error.to_string().contains("secret12"));
        }
        assert_eq!(classify_file_kind("deploy/.env.production"), "code");
    }

    #[test]
    fn shared_content_and_reread_protect_latin_and_hidden_secrets() {
        use super::{Gap, pdf_pages, reread_pdf};
        use lorebay_renderer::{ExtractedRun, HiddenKind, PageText};

        let pdf = shared_content_pdf();
        let parsed = pdf_pages(&pdf).unwrap();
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
        assert_eq!(reread_pdf(&pdf, &secret_split).unwrap().unwrap_err(), 1);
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
        for (why, raw, expected_text, expected_count, expected_cut, expected_ranges) in
            render_cases()
        {
            let runs = character_hidden_runs(&raw);
            let rendered = render_agent_text(&raw, &runs).expect(why);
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
            let plan = visible_read_plan(&merged, raw.len() as u64, 65_536);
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
                "x".repeat(AGENT_TEXT_LIMIT + 1),
                "x".repeat(AGENT_TEXT_LIMIT),
                0,
                Some("first 1 MB of 1.1 MB".to_owned()),
                ranges(&[(0, AGENT_TEXT_LIMIT as u64)]),
            ),
            (
                "2.4 MB text formats as 2.4 MB",
                "a".repeat(2_400_000),
                "a".repeat(AGENT_TEXT_LIMIT),
                0,
                Some("first 1 MB of 2.4 MB".to_owned()),
                ranges(&[(0, AGENT_TEXT_LIMIT as u64)]),
            ),
            (
                "multi-byte UTF-8 character at 1 MB boundary is not split",
                format!("{}é", "a".repeat(AGENT_TEXT_LIMIT - 1)),
                "a".repeat(AGENT_TEXT_LIMIT - 1),
                0,
                Some("first 1 MB of 1.1 MB".to_owned()),
                ranges(&[(0, AGENT_TEXT_LIMIT as u64)]),
            ),
            (
                "hidden block larger than coalesce gap splits into two range reads",
                format!("head<!--{}-->{}", "h".repeat(70_000), "b".repeat(1_199_996)),
                format!("head{}", "b".repeat(AGENT_TEXT_LIMIT - 4)),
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
