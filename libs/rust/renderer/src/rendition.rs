use std::fmt::{self, Debug, Formatter};

use bytes::Bytes;
use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use typed_builder::TypedBuilder;
#[cfg(feature = "sidecar")]
use utoipa::ToSchema;

use crate::RenderError;

/// The file kinds a renderer takes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub enum FileKind {
    Archive,
    Audio,
    Document,
    Page,
    Pdf,
    Slides,
    Spreadsheet,
    Video,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub enum RenditionKind {
    Display,
    Extract,
    Listing,
    Pages,
    Playable,
    Scriptless,
    Sprite,
    Still,
    Text,
}

/// A span of hidden extracted text, in bytes, with `start` inclusive and `end` exclusive.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub struct HiddenRun {
    pub start: u64,
    pub end: u64,
}

/// A rendition's bytes as they arrive, then its facts once the bytes end.
#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RenderStream {
    pub bytes: BoxStream<'static, Result<Bytes, RenderError>>,
    pub facts: oneshot::Receiver<Facts>,
}

/// Facts a preview can show without opening the rendition. Each is absent where the kind has none.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = None, setter(strip_option, into)))]
pub struct Facts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheets: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_interval_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plays_from_source: Option<bool>,
}

impl RenditionKind {
    /// The maximum allowed rendition bound, in bytes.
    pub const fn bound_limit(self) -> u64 {
        match self {
            Self::Display => 40 * MEGABYTE,
            Self::Extract | Self::Pages | Self::Playable | Self::Scriptless => 100 * MEGABYTE,
            Self::Listing | Self::Text => 8 * MEGABYTE,
            Self::Sprite => 16 * MEGABYTE,
            Self::Still => 4 * MEGABYTE,
        }
    }
}

impl Debug for RenderStream {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderStream")
            .finish_non_exhaustive()
    }
}

const MEGABYTE: u64 = 1_000_000;
