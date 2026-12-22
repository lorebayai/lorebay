use std::str;

use lorebay_renderer::{Breaks, Facts, HiddenRun, LINES_MAX_BYTES, PreviewText, lines};
use lorebay_storage::StorageError;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;

use super::super::agent_file_stores::{read_texts_prefix, scanned_text_ref};
use super::dispatch::AttemptFailure;
use super::kinds::PreviewFileKind;
use super::renditions::{Rendition, pack_text};
use super::{code, markdown};
use crate::FileStreams;
use crate::entity::space_agent_file_version as version;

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
) -> Result<Rendition, AttemptFailure> {
    let text = read_text(streams, row).await?;
    spawn_blocking(move || pack_text(&preview_text(&text, kind, &name)?, Facts::default()))
        .await
        .map_err(|error| AttemptFailure::Failed(error.into()))?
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
    let runs: Vec<HiddenRun> = text
        .runs
        .iter()
        .map(|run| HiddenRun::builder().start(run.start).end(run.end).build())
        .collect();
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

fn preview_text(
    text: &StoredText,
    kind: PreviewFileKind,
    name: &str,
) -> Result<PreviewText, AttemptFailure> {
    if kind == PreviewFileKind::Markdown {
        return Ok(PreviewText::Markdown(markdown::blocks(text)?));
    }
    let totals = (text.lines, text.bytes);
    let mut shown = lines(&text.kept, totals, &text.runs, Breaks::Terminator)
        .ok_or(AttemptFailure::OverBound)?;
    if matches!(kind, PreviewFileKind::Code | PreviewFileKind::Json) {
        code::highlight(&mut shown, name);
    }
    Ok(PreviewText::Lines(shown))
}
