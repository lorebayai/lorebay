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
use crate::{Config, FileKind, HiddenRun, RenderStream, RenditionKind};

/// The renderer kinds the sidecar image offers, for [`RendererClient::new`](crate::RendererClient::new).
pub const SIDECAR_KINDS: &[PreviewKind] = &[
    PreviewKind::Archive,
    PreviewKind::Media,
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
    /// At most 40,000,000 bytes for a rendition kind and 100,000,000 for `extract`.
    pub size: u64,
    pub rendition_kind: RenditionKind,
    /// The rendition's byte bound. Past it the render fails.
    pub bound: u64,
    /// At most 10,000 byte ranges of the extracted text that Core hides, `end` excluded.
    #[builder(default = Vec::new())]
    #[serde(default, deserialize_with = "deserialize_objects")]
    pub hidden_runs: Vec<HiddenRun>,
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

// TODO(#355): build the client when previews.renderer_url is set.
pub fn default_preview_renderer(_config: &Config) -> Arc<dyn PreviewRenderer> {
    Arc::new(NoPreviews)
}
