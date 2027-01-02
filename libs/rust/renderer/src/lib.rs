//! The preview renderer client, port and sidecar.

#[cfg(feature = "sidecar")]
pub use cli::run_cli;
pub use client::*;
pub use config::*;
pub use cut::{Cut, CutUnit};
pub use lines::{
    Breaks, LINES_MAX_BYTES, Line, LineLimits, LinesText, Mark, PreviewText, SPAN_COST, Span,
    Token, hidden_parts, lines, merged_runs, runs_over, shown_text,
};
pub use listing::{ArchiveListing, EntryKind, LISTING_PART, ListedEntry};
pub use markdown::{Block, BlockKind, MarkdownText};
#[cfg(feature = "sidecar")]
pub use messages::*;
pub use pack::*;
pub use raster::{Encoded, JPEG_QUALITY, add_still, encode, encode_png};
pub use renderer::*;
pub use rendition::*;
#[cfg(feature = "sidecar")]
pub use sidecar::serve_sidecar;
#[cfg(feature = "sidecar")]
pub use stdio::convert;
pub use table::{TABLE_MAX_BYTES, TABLE_MAX_ROWS, TableSheet, TableText, table};
pub use wire::{REASON_SOURCE_TOO_LARGE, RENDER_UNAVAILABLE_CODE};

#[cfg(feature = "sidecar")]
mod api;
#[cfg(feature = "sidecar")]
mod archive;
#[cfg(feature = "sidecar")]
mod capacity;
#[cfg(feature = "sidecar")]
mod cli;
mod client;
mod config;
#[cfg(feature = "sidecar")]
mod convert;
mod cut;
#[cfg(feature = "sidecar")]
mod hidden;
#[cfg(feature = "sidecar")]
mod job;
mod lines;
mod listing;
mod markdown;
#[cfg(feature = "sidecar")]
mod media;
#[cfg(feature = "sidecar")]
mod messages;
#[cfg(feature = "sidecar")]
mod metrics;
#[cfg(feature = "sidecar")]
mod odf;
#[cfg(feature = "sidecar")]
mod odf_shape;
#[cfg(feature = "sidecar")]
mod odf_style;
#[cfg(feature = "sidecar")]
mod office;
mod pack;
#[cfg(feature = "sidecar")]
mod page;
#[cfg(feature = "sidecar")]
mod pdf;
#[cfg(feature = "sidecar")]
mod places;
#[cfg(feature = "sidecar")]
mod probe;
#[cfg(feature = "sidecar")]
mod problems;
mod raster;
mod renderer;
mod rendition;
#[cfg(feature = "sidecar")]
mod runtime;
#[cfg(feature = "sidecar")]
mod sandbox;
#[cfg(feature = "sidecar")]
mod scriptless;
#[cfg(feature = "sidecar")]
mod sidecar;
#[cfg(feature = "sidecar")]
mod source;
#[cfg(feature = "sidecar")]
mod stdio;
#[cfg(feature = "sidecar")]
mod sweeper;
mod table;
#[cfg(feature = "sidecar")]
mod text;
#[cfg(feature = "sidecar")]
mod tool;
mod wire;
