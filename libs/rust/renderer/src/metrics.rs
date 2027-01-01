use std::time::{Duration, Instant};

use futures_util::stream::BoxStream;
use futures_util::{Stream, StreamExt, stream};
use opentelemetry::metrics::{Counter, Histogram, UpDownCounter};
use opentelemetry::{KeyValue, global};

use crate::runtime::{JobError, RenditionCut};
use crate::{PreviewKind, RenditionKind};

#[derive(Clone, Debug)]
pub(crate) struct RenderMetrics {
    renders: Counter<u64>,
    duration: Histogram<f64>,
    sandboxes_active: UpDownCounter<i64>,
    orphans_removed: Counter<u64>,
}

pub(crate) struct RenderRecord {
    metrics: Option<RenderMetrics>,
    preview_kind: PreviewKind,
    rendition_kind: RenditionKind,
    started: Instant,
}

pub(crate) struct ActiveSandbox {
    metrics: RenderMetrics,
}

impl RenderMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter("lorebay-renderer");
        Self {
            renders: meter.u64_counter("lorebay.renderer.renders").build(),
            duration: meter
                .f64_histogram("lorebay.renderer.duration")
                .with_unit("s")
                .build(),
            sandboxes_active: meter
                .i64_up_down_counter("lorebay.renderer.sandboxes.active")
                .build(),
            orphans_removed: meter
                .u64_counter("lorebay.renderer.orphans_removed")
                .build(),
        }
    }

    pub(crate) fn record_render(
        &self,
        preview_kind: PreviewKind,
        rendition_kind: RenditionKind,
        outcome: &'static str,
        elapsed: Duration,
    ) {
        let attrs = [
            KeyValue::new("preview_kind", preview_kind_label(preview_kind)),
            KeyValue::new("rendition_kind", rendition_kind_label(rendition_kind)),
            KeyValue::new("outcome", outcome),
        ];
        self.renders.add(1, &attrs);
        self.duration.record(elapsed.as_secs_f64(), &attrs);
    }

    pub(crate) fn sandbox_started(&self) {
        self.sandboxes_active.add(1, &[]);
    }

    pub(crate) fn sandbox_stopped(&self) {
        self.sandboxes_active.add(-1, &[]);
    }

    pub(crate) fn orphan_removed(&self) {
        self.orphans_removed.add(1, &[]);
    }
}

impl RenderRecord {
    pub(crate) fn new(
        metrics: RenderMetrics,
        preview_kind: PreviewKind,
        rendition_kind: RenditionKind,
        started: Instant,
    ) -> Self {
        Self {
            metrics: Some(metrics),
            preview_kind,
            rendition_kind,
            started,
        }
    }

    pub(crate) fn finish(mut self, outcome: &'static str) {
        if let Some(metrics) = self.metrics.take() {
            metrics.record_render(
                self.preview_kind,
                self.rendition_kind,
                outcome,
                self.started.elapsed(),
            );
        }
    }
}

impl Drop for RenderRecord {
    fn drop(&mut self) {
        if let Some(metrics) = self.metrics.take() {
            metrics.record_render(
                self.preview_kind,
                self.rendition_kind,
                "cut",
                self.started.elapsed(),
            );
        }
    }
}

impl ActiveSandbox {
    pub(crate) fn new(metrics: RenderMetrics) -> Self {
        metrics.sandbox_started();
        Self { metrics }
    }
}

impl Drop for ActiveSandbox {
    fn drop(&mut self) {
        self.metrics.sandbox_stopped();
    }
}

pub(crate) fn cut_outcome(cut: &RenditionCut) -> &'static str {
    if cut.timed_out() { "timeout" } else { "cut" }
}

pub(crate) fn job_error_outcome(error: &JobError) -> &'static str {
    match error {
        JobError::Busy => "busy",
        JobError::Cut(cut) => cut_outcome(cut),
        JobError::NoSandbox(_) => "no_sandbox",
        JobError::PasswordProtected => "password_protected",
        JobError::Sandbox(_) => "sandbox_failed",
        JobError::ShuttingDown => "shutting_down",
        JobError::Source(_) => "source_failed",
        JobError::TextChanged => "text_changed",
    }
}

pub(crate) fn recorded_bytes<B>(
    bytes: BoxStream<'static, Result<B, RenditionCut>>,
    record: RenderRecord,
) -> impl Stream<Item = Result<B, RenditionCut>> {
    stream::unfold(Some((bytes, record)), |state| async move {
        let (mut bytes, record) = state?;
        match bytes.next().await {
            Some(Ok(chunk)) => Some((Ok(chunk), Some((bytes, record)))),
            Some(Err(error)) => {
                record.finish(cut_outcome(&error));
                Some((Err(error), None))
            }
            None => {
                record.finish("ok");
                None
            }
        }
    })
}

fn preview_kind_label(kind: PreviewKind) -> &'static str {
    match kind {
        PreviewKind::Archive => "archive",
        PreviewKind::Media => "media",
        PreviewKind::Office => "office",
        PreviewKind::Page => "page",
        PreviewKind::Pdf => "pdf",
    }
}

fn rendition_kind_label(kind: RenditionKind) -> &'static str {
    match kind {
        RenditionKind::Display => "display",
        RenditionKind::Extract => "extract",
        RenditionKind::Listing => "listing",
        RenditionKind::Pages => "pages",
        RenditionKind::Playable => "playable",
        RenditionKind::Scriptless => "scriptless",
        RenditionKind::Sprite => "sprite",
        RenditionKind::Still => "still",
        RenditionKind::Text => "text",
    }
}
