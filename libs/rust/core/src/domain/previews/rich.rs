//! Asks the renderer sidecar for a rendition and hands on the pack it streams back, which is untrusted.

use anyhow::anyhow;
use bytes::BytesMut;
use futures_util::{FutureExt, StreamExt, TryStreamExt, stream};
use lorebay_renderer::{
    PackPrefix, PreviewRenderer, RENDER_UNAVAILABLE_CODE, RenderError, RenderRequest,
    RenditionKind, read_pack_index,
};
use lorebay_storage::StorageError;
use lorebay_types::Secret;
use url::Url;
use uuid::Uuid;

use super::dispatch::AttemptFailure;
use super::kinds::{PreviewFileKind, Reason, extension, renderer_kind};
use super::renditions::RenditionStream;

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
            PackPrefix::NeedsMore(_) => {
                let chunk = rendered.bytes.next().await.and_then(Result::ok);
                let chunk =
                    chunk.ok_or_else(|| failed("the renderer's stream ended before its index"))?;
                head.extend_from_slice(&chunk);
            }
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
        RenderError::Unrenderable { .. } => failed("the renderer could not render the file"),
        error => AttemptFailure::Failed(error.into()),
    }
}

fn failed(sentence: &'static str) -> AttemptFailure {
    AttemptFailure::Failed(anyhow!(sentence))
}
