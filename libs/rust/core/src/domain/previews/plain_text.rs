use std::str;

use anyhow::anyhow;
use lorebay_renderer::{
    Breaks, HiddenRun, LINES_MAX_BYTES, Pack, RenditionKind, lines, write_pack,
};
use lorebay_storage::StorageError;
use lorebay_types::TextHiddenRun;
use tokio::task::spawn_blocking;

use super::super::agent_file_stores::{read_texts_prefix, scanned_text_ref};
use super::TEXT_PART;
use super::dispatch::AttemptFailure;
use super::renditions::Rendition;
use crate::FileStreams;
use crate::entity::space_agent_file_version as version;

// The two extra bytes hold the CRLF that ends a line at the byte limit, the other three finish a character.
const KEPT_BYTES: u64 = LINES_MAX_BYTES as u64 + 5;

/// The `text` rendition of a plain-text version: Core's stored text, cut, with its hidden runs marked.
pub(super) async fn convert(
    streams: &FileStreams,
    row: &version::Model,
) -> Result<Rendition, AttemptFailure> {
    let (location, size, chain) = scanned_text_ref(row)?.ok_or(StorageError::Corrupt)?;
    let key = streams.keys.for_read(&chain).await?;
    let text = read_texts_prefix(streams, &key, (&location, size), KEPT_BYTES).await?;
    let total_lines = row
        .text_lines
        .and_then(|lines| u64::try_from(lines).ok())
        .ok_or(StorageError::Corrupt)?;
    spawn_blocking(move || pack(&text.kept, (total_lines, text.len), &text.runs))
        .await
        .map_err(|error| AttemptFailure::Failed(error.into()))?
}

/// Packs the `lines` of a text whose first bytes are `kept`, which may end inside a character.
fn pack(
    kept: &[u8],
    (total_lines, total_bytes): (u64, u64),
    runs: &[TextHiddenRun],
) -> Result<Rendition, AttemptFailure> {
    let kept = match str::from_utf8(kept) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() && (kept.len() as u64) < total_bytes => {
            str::from_utf8(&kept[..error.valid_up_to()]).map_err(|_| StorageError::Corrupt)?
        }
        Err(_) => return Err(StorageError::Corrupt.into()),
    };
    let runs: Vec<HiddenRun> = runs
        .iter()
        .map(|run| HiddenRun::builder().start(run.start).end(run.end).build())
        .collect();
    let text = lines(kept, (total_lines, total_bytes), &runs, Breaks::Terminator);
    let json = serde_json::to_vec(&text).map_err(|error| AttemptFailure::Failed(error.into()))?;
    let mut pack = Pack::default();
    pack.part(TEXT_PART, "application/json", json);
    let bytes =
        write_pack(pack).map_err(|error| AttemptFailure::Failed(anyhow!(error.to_string())))?;
    if bytes.len() as u64 > RenditionKind::Text.bound_limit() {
        return Err(AttemptFailure::OverBound);
    }
    Ok(Rendition { bytes, parts: 1 })
}
