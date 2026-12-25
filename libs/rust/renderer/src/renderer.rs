use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::Secret;
use reqwest::Error as ReqwestError;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::Url;
#[cfg(feature = "sidecar")]
use utoipa::ToSchema;
use uuid::Uuid;

use crate::wire::deserialize_objects;
use crate::{Config, FileKind, HiddenRun, RenderStream, RendererClient, RenditionKind};

/// The renderer kinds the sidecar image offers, for [`RendererClient::new`](crate::RendererClient::new).
pub const SIDECAR_KINDS: &[PreviewKind] = &[
    PreviewKind::Archive,
    PreviewKind::Media,
    PreviewKind::Office,
    PreviewKind::Page,
    PreviewKind::Pdf,
];

/// Turns a file version into a streamed rich preview rendition.
pub trait PreviewRenderer: Send + Sync {
    fn capabilities(&self) -> PreviewRendererCapabilities;

    /// The renderer kinds it offers.
    fn kinds(&self) -> Vec<PreviewKind>;

    /// Streams the rendition, then its facts. Refuses a kind absent from `kinds`.
    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>>;
}

/// Renderer kinds for capabilities and dispatch.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub enum PreviewKind {
    Archive,
    Media,
    Office,
    Page,
    Pdf,
}

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("every sandbox is busy")]
    Busy,
    /// A Host's own renderer reports that it is down with [`RENDER_UNAVAILABLE_CODE`](crate::RENDER_UNAVAILABLE_CODE).
    #[error("the renderer refused the request: {code}")]
    Refused { code: String },
    #[error("the render source failed")]
    SourceFailed,
    #[error(transparent)]
    Transport(#[from] ReqwestError),
    #[error("the sandbox could not render the file: {reason}")]
    Unrenderable { reason: String },
    #[error("the renderer does not offer this kind")]
    UnsupportedKind,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
#[builder(field_defaults(setter(into)))]
pub struct RenderRequest {
    #[cfg_attr(feature = "sidecar", schema(value_type = String, format = "uuid"))]
    pub attempt_id: Uuid,
    pub kind: PreviewKind,
    pub file_kind: FileKind,
    /// The source's bytes. The sidecar takes at most its `largest_source`, 40,000,000 by default, or
    /// `largest_text_source`, 100,000,000 by default, for `extract`; past it the render is unrenderable as
    /// `source_too_large`.
    pub size: u64,
    pub rendition_kind: RenditionKind,
    /// The rendition's byte bound. Past it the render fails.
    pub bound: u64,
    /// Byte ranges of the extracted text that Core hides, `end` excluded, at most the sidecar's `hidden_runs`, 10,000
    /// by default; an `extract` takes none.
    #[builder(default = Vec::new())]
    #[serde(default, deserialize_with = "deserialize_objects")]
    pub hidden_runs: Vec<HiddenRun>,
    /// The `text_sha256` of the extract the hidden runs came from, as 64 lowercase hex digits; required whenever
    /// `hidden_runs` is not empty. A `text` render whose text hashes otherwise answers `text_changed`. A file whose
    /// text changes at every conversion, such as a cell computed from one that reads the clock, answers it again after
    /// a fresh extract, so retry at most once.
    #[builder(default = None)]
    #[serde(default)]
    #[cfg_attr(feature = "sidecar", schema(pattern = "^[0-9a-f]{64}$"))]
    pub text_sha256: Option<String>,
    /// The file name's extension, without its dot.
    #[builder(default = None)]
    pub extension: Option<String>,
    /// Where the renderer reads the source, with `grant` as its bearer token.
    #[cfg_attr(feature = "sidecar", schema(value_type = String))]
    pub source: Url,
    #[cfg_attr(feature = "sidecar", schema(value_type = String))]
    pub grant: Secret<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewRendererCapabilities {
    pub kinds: Vec<PreviewKind>,
}

/// Renders no kind: files show plain previews.
pub struct NoPreviews;

impl PreviewRenderer for NoPreviews {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities {
            kinds: self.kinds(),
        }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        Vec::new()
    }

    fn render<'a>(
        &'a self,
        _request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        ready(Err(RenderError::UnsupportedKind)).boxed()
    }
}

/// The sidecar's client when `renderer_url` is set, else [`NoPreviews`]. Refuses when the client can't be built.
pub fn default_preview_renderer(config: &Config) -> Result<Arc<dyn PreviewRenderer>, RenderError> {
    Ok(match &config.renderer_url {
        Some(url) => Arc::new(RendererClient::new(url.clone(), SIDECAR_KINDS.to_vec())?),
        None => Arc::new(NoPreviews),
    })
}
