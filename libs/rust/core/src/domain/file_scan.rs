use std::collections::BTreeMap;
use std::ops::Range;
use std::str;

use lopdf::{Document, Error, LoadOptions, ObjectId};
use lorebay_messages::{Value, message};
use lorebay_storage::StorageError;
use lorebay_types::{TextHiddenRun, character_hidden_runs};
use typed_builder::TypedBuilder;

use super::AgentFileError;
use crate::messages;
use crate::text_safety::find_first_secret;

pub(crate) const AGENT_TEXT_LIMIT: usize = 1_000_000;
/// Maximum size in bytes buffered to detect and scan plain text when the file name is not a
/// known text or PDF kind (matches the PDF text-extraction budget).
pub(crate) const MAX_TEXT_SCAN_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const RUNS_LEN_BYTES: usize = 8;

#[derive(Clone, Debug)]
pub enum ScanPath {
    Inline,
    Unscanned,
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

pub fn scan_path(file_name: &str, size: u64) -> ScanPath {
    if is_named_inline(file_name) || size <= MAX_TEXT_SCAN_BYTES as u64 {
        ScanPath::Inline
    } else {
        ScanPath::Unscanned
    }
}

/// Extracts and checks raw text; callers run this CPU-bound work on a blocking thread.
pub(crate) fn scan_and_extract(file_name: &str, bytes: &[u8]) -> ScanOutcome {
    let kind = classify_file_kind(file_name);
    if kind == "pdf" {
        return scan_pdf(bytes);
    }
    if is_own_text(kind) {
        let Ok(text) = str::from_utf8(bytes) else {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::NotUtf8),
                extracted: None,
            };
        };
        return scan_text(text);
    }
    if bytes.len() > MAX_TEXT_SCAN_BYTES {
        return unscanned();
    }
    let Some(text) = plain_text(bytes) else {
        return unscanned();
    };
    scan_text(text)
}

fn is_named_inline(file_name: &str) -> bool {
    let kind = classify_file_kind(file_name);
    kind == "pdf" || is_own_text(kind)
}

fn unscanned() -> ScanOutcome {
    ScanOutcome {
        verdict: Verdict::Clean,
        extracted: None,
    }
}

fn plain_text(bytes: &[u8]) -> Option<&str> {
    if bytes.is_empty()
        || bytes
            .iter()
            .any(|&b| matches!(b, 0x00..=0x08 | 0x0B..=0x0C | 0x0E..=0x1F | 0x7F))
    {
        return None;
    }
    str::from_utf8(bytes).ok()
}

fn scan_text(text: &str) -> ScanOutcome {
    if let Some(secret) = find_first_secret(text) {
        return ScanOutcome {
            verdict: Verdict::Secret(Place::Line(secret.line)),
            extracted: None,
        };
    }
    ScanOutcome {
        verdict: Verdict::Clean,
        extracted: Some(ExtractedText {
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
// Joined page text stays within a single in-memory scanning budget.
const MAX_PDF_TEXT_BYTES: usize = MAX_TEXT_SCAN_BYTES;
// lopdf rebuilds the page tree per extraction call, so cap that quadratic work.
const MAX_PDF_PAGES: usize = 1024;
const MIN_OVER_LIMIT_TENTHS: u64 = 11;
const TEXT_CUT_STEP_BYTES: u64 = 100_000;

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

fn scan_pdf(bytes: &[u8]) -> ScanOutcome {
    let document = match Document::load_mem_with_options(
        bytes,
        LoadOptions::with_max_decompressed_size(MAX_PDF_DECOMPRESSED_BYTES),
    ) {
        Ok(document) => document,
        Err(Error::Decryption(_)) => {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::Encrypted),
                extracted: None,
            };
        }
        Err(_) => {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
                extracted: None,
            };
        }
    };
    if document.is_encrypted() {
        return ScanOutcome {
            verdict: Verdict::CannotScan(Reason::Encrypted),
            extracted: None,
        };
    }
    let pages = document.get_pages();
    if pages.is_empty() || pages.len() > MAX_PDF_PAGES {
        return ScanOutcome {
            verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
            extracted: None,
        };
    }
    extract_pdf_pages(&document, &pages)
}

fn extract_pdf_pages(document: &Document, pages: &BTreeMap<u32, ObjectId>) -> ScanOutcome {
    let mut text = String::new();
    let mut page_starts = Vec::new();
    let mut had_text = false;
    for page in pages.keys() {
        if !page_starts.is_empty() {
            text.push('\n');
        }
        page_starts.push(text.len());
        let Some(remaining) = MAX_PDF_TEXT_BYTES.checked_sub(text.len()) else {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
                extracted: None,
            };
        };
        let Ok(page_text) = document.extract_text_with_limit(&[*page], remaining) else {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
                extracted: None,
            };
        };
        if page_text.len() > remaining {
            return ScanOutcome {
                verdict: Verdict::CannotScan(Reason::TextLayerUnreadable),
                extracted: None,
            };
        }
        if !page_text.is_empty() {
            had_text = true;
        }
        text.push_str(&page_text);
    }
    if let Some(secret) = find_first_secret(&text) {
        return ScanOutcome {
            verdict: Verdict::Secret(Place::Page(
                page_starts.partition_point(|start| *start <= secret.range.start),
            )),
            extracted: None,
        };
    }
    if !had_text {
        text.clear();
    }
    let hidden_runs = character_hidden_runs(&text);
    ScanOutcome {
        verdict: Verdict::Clean,
        extracted: Some(ExtractedText { text, hidden_runs }),
    }
}

#[cfg(test)]
mod tests {
    use std::iter::repeat_n;
    use std::ops::Range;

    use lopdf::{Document, Stream, dictionary};
    use lorebay_types::character_hidden_runs;

    use super::{
        AGENT_TEXT_LIMIT, MAX_TEXT_SCAN_BYTES, RenderedAgentText, ScanPath, Verdict,
        VisibleReadPlan, classify_file_kind, merged_hidden_spans, render_agent_text,
        render_ranged_chunks, scan_and_extract, scan_path, visible_read_plan,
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
    fn plain_text_bytes_are_scanned_regardless_of_name() {
        let env_error = scan_and_extract(".env", b"password=secret12")
            .verdict
            .refusal(".env")
            .unwrap();
        let secret_cases: &[(&str, &[u8])] = &[
            ("credentials", b"password=secret12"),
            ("id_rsa.custom", b"line1\npassword=secret12"),
            ("notes.docx", b"password=secret12"),
        ];
        for (name, bytes) in secret_cases {
            let line = if bytes.contains(&b'\n') { 2 } else { 1 };
            let error = scan_and_extract(name, bytes)
                .verdict
                .refusal(name)
                .unwrap_or_else(|| panic!("{name} was accepted"));
            assert_eq!(error.code(), env_error.code(), "{name}");
            assert!(
                error.to_string().contains(&format!("line {line}")),
                "{error}"
            );
            assert!(!error.to_string().contains("secret12"), "{error}");
        }
        let clean = scan_and_extract("credentials", b"host=example.internal\n");
        assert!(matches!(clean.verdict, Verdict::Clean));
        assert!(clean.extracted.is_some());
        let unscanned_cases: &[(&str, &[u8])] = &[
            ("credentials", b""),
            ("credentials", b"\x00\x01\x02\x03"),
            ("notes.unknown", b"\xff\xfe"),
            ("notes.docx", b"PK\x03\x04"),
        ];
        for (name, bytes) in unscanned_cases {
            let outcome = scan_and_extract(name, bytes);
            assert!(matches!(outcome.verdict, Verdict::Clean), "{name}");
            assert!(outcome.extracted.is_none(), "{name}");
        }
        let limit = MAX_TEXT_SCAN_BYTES as u64;
        assert!(matches!(scan_path("notes.docx", limit), ScanPath::Inline));
        assert!(matches!(
            scan_path("notes.docx", limit + 1),
            ScanPath::Unscanned
        ));
        assert!(matches!(
            scan_path("notes.txt", limit + 1),
            ScanPath::Inline
        ));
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
