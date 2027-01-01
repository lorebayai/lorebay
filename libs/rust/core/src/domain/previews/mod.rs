pub(crate) use backfill::PreviewBackfillJob;
pub(super) use consumer::create_jobs_for_version;
pub(in crate::domain) use consumer::pending_job;
pub use consumer::previews_consumer;
pub use dispatch::PreviewDispatchJob;
pub use image_process::run_image_child;
pub(in crate::domain) use kinds::{file_kind, rendition_name};
pub use lorebay_renderer::{
    ArchiveListing, Block, BlockKind, Cut, CutUnit, EntryKind, LinesText, ListedEntry, Mark,
    MarkdownText, PreviewText, Span, TableSheet, TableText, Token,
};
pub(crate) use purge::queue_rendition_bytes;
pub use purge::{render_job_location_owners, render_job_purge_functions};
pub use read::*;
pub use render_source::{read_render_source, read_store_render_source};
pub use versions::*;

mod backfill;
mod code;
mod consumer;
mod csv_table;
mod dispatch;
mod extract;
mod image;
mod image_process;
mod kinds;
mod markdown;
mod outage;
mod page_text;
mod plain_text;
mod purge;
mod read;
mod render_source;
mod renditions;
mod rich;
mod svg;
mod text_still;
mod versions;

const TEXT_PART: &str = "text";

#[derive(Clone, Copy)]
enum RenditionState {
    Failed,
    Pending,
    Recorded,
}

impl RenditionState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Pending => "pending",
            Self::Recorded => "recorded",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        match value {
            "failed" => Some(Self::Failed),
            "pending" => Some(Self::Pending),
            "recorded" => Some(Self::Recorded),
            _ => None,
        }
    }
    fn preview_state(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Pending => "preparing",
            Self::Recorded => "ready",
        }
    }
}
