//! Asks the renderer sidecar for a rendition and hands on the pack it streams back, which is untrusted.

use anyhow::anyhow;
use bytes::BytesMut;
use futures_util::{FutureExt, StreamExt, TryStreamExt, stream};
use lorebay_renderer::{
    Facts, PackPrefix, PreviewRenderer, REASON_SOURCE_TOO_LARGE, RENDER_UNAVAILABLE_CODE,
    RenderError, RenderRequest, RenditionKind, read_pack_index,
};
use lorebay_storage::StorageError;
use lorebay_types::Secret;
use tokio::sync::oneshot;
use url::Url;
use uuid::Uuid;

use super::dispatch::AttemptFailure;
use super::kinds::{PreviewFileKind, Reason, extension, renderer_kind};
use super::renditions::{Rendition, RenditionStream};

/// The rendition of an attempt's file, its pack's index read and checked before anything is stored.
pub(super) async fn convert(
    renderer: &dyn PreviewRenderer,
    source_base: &Url,
    (attempt, grant): (Uuid, &Secret<String>),
    (name, size): (&str, u64),
    (file_kind, rendition): (PreviewFileKind, RenditionKind),
) -> Result<RenditionStream, AttemptFailure> {
    let (kind, file_kind) =
        renderer_kind(file_kind).ok_or_else(|| failed("no converter for this job"))?;
    let mut source = source_base.clone();
    source.set_path(&format!("/render-sources/{attempt}"));
    let request = RenderRequest::builder()
        .attempt_id(attempt)
        .kind(kind)
        .file_kind(file_kind)
        .size(size)
        .rendition_kind(rendition)
        .bound(rendition.bound_limit())
        .extension(Some(extension(name)))
        .source(source)
        .grant(grant.clone())
        .build();
    let mut rendered = renderer.render(&request).await.map_err(refusal)?;
    let mut head = BytesMut::new();
    let index = loop {
        match read_pack_index(&head).map_err(|_| failed("the renderer's pack is malformed"))? {
            PackPrefix::Index(index) => break index,
            PackPrefix::NeedsMore(_) => match rendered.bytes.next().await {
                Some(Ok(chunk)) => head.extend_from_slice(&chunk),
                None if head.is_empty() && rendition == RenditionKind::Playable => {
                    return playing_source(rendered.facts).await;
                }
                _ => return Err(failed("the renderer's stream ended before its index")),
            },
        }
    };
    // Sealing polls once past the end, which a renderer's stream need not allow.
    let rest = rendered
        .bytes
        .map_err(|_| StorageError::Other(anyhow!("the renderer's stream broke off")))
        .fuse();
    Ok(RenditionStream {
        parts: u32::try_from(index.parts.len())
            .map_err(|_| failed("the renderer's pack has too many parts"))?,
        size: index.size,
        bytes: stream::iter([Ok(head.freeze())]).chain(rest).boxed(),
        facts: rendered
            .facts
            .map(|facts| facts.map_err(|_| failed("the renderer sent no facts")))
            .boxed(),
    })
}

/// A `playable` answered with no bytes: its source plays as it is, so nothing is stored.
async fn playing_source(
    facts: oneshot::Receiver<Facts>,
) -> Result<RenditionStream, AttemptFailure> {
    let facts = facts
        .await
        .map_err(|_| failed("the renderer sent no facts"))?;
    if facts.plays_from_source != Some(true) {
        return Err(failed("the renderer sent no rendition"));
    }
    let empty = Rendition::builder()
        .bytes(Vec::new())
        .parts(0_u32)
        .facts(facts);
    Ok(empty.build().into())
}

/// Fixed sentences in place of the sidecar's words, which could repeat the grant into a log.
fn refusal(error: RenderError) -> AttemptFailure {
    match error {
        RenderError::Busy => AttemptFailure::Busy,
        RenderError::Refused { code } if code == RENDER_UNAVAILABLE_CODE => {
            AttemptFailure::Unreached(anyhow!("the renderer is unavailable"))
        }
        RenderError::Refused { .. } => failed("the renderer refused the request"),
        RenderError::Transport(error) if error.is_connect() => {
            AttemptFailure::Unreached(error.into())
        }
        RenderError::Unrenderable { reason } if reason == Reason::PasswordProtected.code() => {
            AttemptFailure::Locked
        }
        RenderError::Unrenderable { reason } if reason == REASON_SOURCE_TOO_LARGE => {
            AttemptFailure::SourceTooLarge
        }
        RenderError::Unrenderable { .. } => failed("the renderer could not render the file"),
        error => AttemptFailure::Failed(error.into()),
    }
}

fn failed(sentence: &'static str) -> AttemptFailure {
    AttemptFailure::Failed(anyhow!(sentence))
}
