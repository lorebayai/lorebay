use std::fmt::{self, Debug, Formatter};
use std::ops::Not;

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

/// Why a run of an extract's text is hidden from a person reading the file.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub enum HiddenKind {
    /// Text colored within 16 of its background on every RGB channel.
    BackgroundColor,
    /// A bidirectional embedding, override or isolate control, U+202A to U+202E or U+2066 to U+2069.
    BidiControl,
    /// Text the file hides: a hidden font effect, `text:display="none"`, or a hidden slide, sheet, row or column.
    HiddenStyle,
    /// An HTML comment, from `<!--` to where an HTML parser ends it, or to the text's end.
    HtmlComment,
    /// Text in a frame or shape that lies wholly outside its page or slide.
    OffPage,
    /// Text set smaller than 3 points.
    TinyFont,
    /// A zero-width space or word joiner, a byte order mark inside the text, or a zero-width joiner or non-joiner
    /// anywhere but inside a word or an emoji sequence.
    ZeroWidth,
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
    /// Each slide's 64-bit difference hash as 16 lowercase hex digits, on a deck's `pages` facts for decks of up to
    /// 500 slides; compare by Hamming distance, since renders at different sizes differ by a few bits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_hashes: Option<Vec<String>>,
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

/// An office file's text, its hidden runs and where each page, slide or sheet starts, as byte offsets into text.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub struct Extract {
    /// Lines joined by `\n`: each paragraph, slide, sheet and sheet row starts one, as does a line break. A row's cells
    /// are joined by `\t` and keep their own line breaks; empty rows and cells are kept up to the last with text.
    pub text: String,
    /// The SHA-256 of the whole `text` as 64 lowercase hex digits, which a `text` render with hidden runs sends back.
    pub text_sha256: String,
    /// Sorted by `start`, then `end`; runs of different kinds may overlap.
    pub hidden_runs: Vec<ExtractedRun>,
    /// Where each page, slide or sheet starts, in order; the first is 0 unless hidden slides open the deck. A page
    /// where no paragraph starts repeats the previous place, and a hidden slide, which `pages` leaves out, has none.
    /// Null for a document whose pages LibreOffice can't lay out within 40 seconds of the job's start; decks and
    /// spreadsheets always have places.
    #[cfg_attr(feature = "sidecar", schema(required = true))]
    pub places: Option<Vec<u64>>,
}

/// Name of the optional JSON part in a PDF `pages` pack that carries each page's text.
pub const PAGE_TEXT_PART: &str = "text";

/// A PDF page's extracted text, mapping status, visibility check and hidden runs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub struct PageText {
    pub text: String,
    pub unread: bool,
    /// The renderer could establish the page background and check all of its text against it.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "Not::not")]
    pub visibility_verified: bool,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_runs: Vec<ExtractedRun>,
}

/// A span of an extract's text, in bytes, with `start` inclusive and `end` exclusive, and why it is hidden.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[cfg_attr(feature = "sidecar", derive(ToSchema))]
pub struct ExtractedRun {
    pub start: u64,
    pub end: u64,
    pub kind: HiddenKind,
}

impl Facts {
    /// Fills each absent fact from `other`.
    pub fn or(self, other: Self) -> Self {
        Self {
            width: self.width.or(other.width),
            height: self.height.or(other.height),
            pages: self.pages.or(other.pages),
            slide_hashes: self.slide_hashes.or(other.slide_hashes),
            duration_ms: self.duration_ms.or(other.duration_ms),
            rows: self.rows.or(other.rows),
            columns: self.columns.or(other.columns),
            sheets: self.sheets.or(other.sheets),
            entries: self.entries.or(other.entries),
            frame_interval_ms: self.frame_interval_ms.or(other.frame_interval_ms),
            plays_from_source: self.plays_from_source.or(other.plays_from_source),
        }
    }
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

impl HiddenRun {
    /// Whether this run and the half-open byte range `start..end` overlap: each starts before the other ends.
    pub fn overlaps(self, start: u64, end: u64) -> bool {
        self.start < end && start < self.end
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
