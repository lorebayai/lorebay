//! Re-reads scanned PDFs with the renderer's per-page text and visibility.

use std::time::SystemTime;

use lorebay_renderer::{PAGE_TEXT_PART, PageText};
use lorebay_storage::{Location, ObjectKind, PurgeClass, Scope, ScopeKind, record_bytes};
use tokio::task::spawn_blocking;
use uuid::Uuid;

use super::super::agent_file_stores::{
    PreparedText, collect_stream, encode_text, scope_chain, version_bytes, write_sealed_text,
};
use super::super::file_scan;
use super::super::request_decide::database_now;
use super::read::{RecordedRendition, read_pack_part};
use crate::entity::space_agent_file_version as version;
use crate::{FileStreams, LibraryState};

const JSON_TYPES: [&str; 1] = ["application/json"];

/// Prepares a replacement `texts` object from the just-stored `pages` pack.
/// Never fails the preview; logs warnings with IDs and page numbers only.
pub(super) async fn reread(
    (state, streams): (&LibraryState, &FileStreams),
    version: &version::Model,
    (location, rendition_size): (Location, u64),
) -> Option<PreparedText> {
    if version.scanned != Some(true) {
        return None;
    }
    let files = state.settings().core.files;
    let pages = read_page_texts(
        streams,
        version,
        location,
        rendition_size,
        files.scanned_pdf_size,
    )
    .await?;
    if !pages
        .iter()
        .any(|page| page.text.chars().any(|ch| !ch.is_whitespace()))
    {
        return None;
    }
    let bytes = match read_version_bytes(streams, version).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, version = %version.id, "could not read PDF bytes for text recovery");
            return None;
        }
    };
    let outcome = spawn_blocking(move || file_scan::reread_pdf(&bytes, &pages, &files))
        .await
        .ok()??;
    let (extracted, verified) = match outcome {
        Ok(extracted) => extracted,
        Err(page) => {
            tracing::warn!(
                version = %version.id,
                page,
                "rendered PDF text held a secret; keeping stored text"
            );
            return None;
        }
    };
    match store_text(state, streams, version, extracted).await {
        Ok(mut prepared) => {
            prepared.visibility_verified = verified;
            Some(prepared)
        }
        Err(error) => {
            tracing::warn!(%error, version = %version.id, "could not store recovered PDF text");
            None
        }
    }
}

async fn read_page_texts(
    streams: &FileStreams,
    version: &version::Model,
    location: Location,
    rendition_size: u64,
    text_limit: usize,
) -> Option<Vec<PageText>> {
    let chain = scope_chain(version).ok()?;
    let recorded = RecordedRendition::new(location, rendition_size, chain);
    let (_, length, stream) = match read_pack_part(streams, &recorded, PAGE_TEXT_PART, &JSON_TYPES)
        .await
    {
        Ok(Some(part)) => part,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, version = %version.id, "could not read PDF text part from pack");
            return None;
        }
    };
    if length > text_limit as u64 {
        tracing::warn!(version = %version.id, "PDF text part exceeded the text budget");
        return None;
    }
    let bytes = match collect_stream(stream, text_limit).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(%error, version = %version.id, "could not collect PDF text part");
            return None;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(pages) => Some(pages),
        Err(_) => {
            tracing::warn!(version = %version.id, "could not parse PDF text part");
            None
        }
    }
}

async fn read_version_bytes(
    streams: &FileStreams,
    version: &version::Model,
) -> anyhow::Result<Vec<u8>> {
    let limit = usize::try_from(version.size.unwrap_or(0))?;
    let stream = version_bytes(streams, version).await?;
    Ok(collect_stream(stream, limit).await?)
}

async fn store_text(
    state: &LibraryState,
    streams: &FileStreams,
    version: &version::Model,
    extracted: file_scan::ExtractedText,
) -> anyhow::Result<PreparedText> {
    let encoded = encode_text(extracted, false)?;
    let location = Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: version.tenant_id,
        },
        ObjectKind::Texts,
        Uuid::now_v7(),
    )?;
    let reserved = location.clone();
    let leftovers = state.settings().core.files.preview_work.leftovers;
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let tx = write.transaction();
            let due = SystemTime::from(database_now(tx).await?) + leftovers;
            record_bytes(tx, &reserved, PurgeClass::Hour, due).await?;
            write.finish_without_record();
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    Ok(write_sealed_text(streams, version, location, encoded).await?)
}
