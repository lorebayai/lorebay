use std::str;

use anyhow::Result;
use lorebay_renderer::{
    Breaks, Facts, HiddenRun, LINES_MAX_BYTES, LineLimits, PreviewText, RenditionKind, lines,
};
use lorebay_storage::StorageError;
use lorebay_types::{TextHiddenRun, character_hidden_runs};
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;

use super::super::agent_file_stores::{read_texts_prefix, scanned_text_ref};
use super::super::file_scan::text_line_count;
use super::dispatch::AttemptFailure;
use super::kinds::PreviewFileKind;
use super::renditions::{Rendition, pack_text};
use super::{code, markdown};
use crate::entity::space_agent_file_version as version;
use crate::{FileStreams, PreviewWork};

// The two extra bytes hold the CRLF that ends a line at the byte limit, the other three finish a character.
const KEPT_BYTES: u64 = LINES_MAX_BYTES as u64 + 5;

/// The start of a version's stored text, with the whole text's lines, bytes and hidden runs.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct StoredText {
    pub kept: String,
    pub lines: u64,
    pub bytes: u64,
    pub runs: Vec<HiddenRun>,
}

/// The `text` rendition of a plain-text, Markdown, code or JSON version: Core's stored text, cut, with its hidden
/// runs marked.
pub(super) async fn convert(
    streams: &FileStreams,
    row: &version::Model,
    (kind, name): (PreviewFileKind, String),
    work: PreviewWork,
) -> Result<Rendition, AttemptFailure> {
    let text = read_text(streams, row).await?;
    spawn_blocking(move || {
        let mut preview = preview_text(&text, kind, &work)?;
        if let PreviewText::Lines(shown) = &mut preview
            && matches!(kind, PreviewFileKind::Code | PreviewFileKind::Json)
        {
            code::highlight(shown, &name, &work);
        }
        pack_text(
            &preview,
            Facts::default(),
            work.rendition_bound(RenditionKind::Text),
        )
    })
    .await
    .map_err(|error| AttemptFailure::Failed(error.into()))?
}

/// The `StoredText` of a plain-text, Markdown, code or JSON file, made from the file's own bytes, which its upload
/// stores as its text.
pub(super) fn source_text(source: &[u8]) -> Result<StoredText> {
    let text = str::from_utf8(source)?;
    // The cut comes first: hidden runs found in a whole large file could fill the converter's memory.
    let end = text.floor_char_boundary(KEPT_BYTES as usize);
    let kept = text.get(..end).unwrap_or_default();
    let runs: Vec<HiddenRun> = character_hidden_runs(kept).iter().map(hidden_run).collect();
    Ok(StoredText::builder()
        .kept(kept)
        .lines(text_line_count(text))
        .bytes(source.len() as u64)
        .runs(runs)
        .build())
}

/// The text preview's content: `text` cut, with its hidden runs marked, and no syntax colors.
pub(super) fn preview_text(
    text: &StoredText,
    kind: PreviewFileKind,
    work: &PreviewWork,
) -> Result<PreviewText, AttemptFailure> {
    if kind == PreviewFileKind::Markdown {
        return Ok(PreviewText::Markdown(markdown::blocks(text, work)?));
    }
    let totals = (text.lines, text.bytes);
    let limits = LineLimits::default();
    let shown = lines(&text.kept, totals, &text.runs, Breaks::Terminator, limits)
        .ok_or(AttemptFailure::OverBound)?;
    Ok(PreviewText::Lines(shown))
}

async fn read_text(
    streams: &FileStreams,
    row: &version::Model,
) -> Result<StoredText, AttemptFailure> {
    let (location, size, chain) = scanned_text_ref(row)?.ok_or(StorageError::Corrupt)?;
    let key = streams.keys.for_read(&chain).await?;
    let text = read_texts_prefix(streams, &key, (&location, size), KEPT_BYTES).await?;
    let lines = row
        .text_lines
        .and_then(|lines| u64::try_from(lines).ok())
        .ok_or(StorageError::Corrupt)?;
    let runs: Vec<HiddenRun> = text.runs.iter().map(hidden_run).collect();
    Ok(StoredText::builder()
        .kept(whole_characters(text.kept, text.len)?)
        .lines(lines)
        .bytes(text.len)
        .runs(runs)
        .build())
}

/// `kept`, the start of a text of `total_bytes` bytes, without a character its end splits.
fn whole_characters(mut kept: Vec<u8>, total_bytes: u64) -> Result<String, StorageError> {
    if let Err(error) = str::from_utf8(&kept)
        && error.error_len().is_none()
        && (kept.len() as u64) < total_bytes
    {
        kept.truncate(error.valid_up_to());
    }
    String::from_utf8(kept).map_err(|_| StorageError::Corrupt)
}

fn hidden_run(run: &TextHiddenRun) -> HiddenRun {
    HiddenRun::builder().start(run.start).end(run.end).build()
}
