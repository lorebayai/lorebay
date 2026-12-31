use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram, UpDownCounter};
use opentelemetry::{KeyValue, global};

use crate::EndReason;

#[derive(Clone, Debug)]
pub(crate) struct LiveMetrics {
    streams_active: UpDownCounter<i64>,
    streams_closed: Counter<u64>,
    mailbox_resyncs: Counter<u64>,
    #[cfg(feature = "postgres")]
    bus_disconnects: Counter<u64>,
    outbox_drain_duration: Histogram<f64>,
}

impl LiveMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter("lorebay-live");
        Self {
            streams_active: meter
                .i64_up_down_counter("lorebay.live.streams.active")
                .build(),
            streams_closed: meter.u64_counter("lorebay.live.streams.closed").build(),
            mailbox_resyncs: meter.u64_counter("lorebay.live.mailbox.resyncs").build(),
            #[cfg(feature = "postgres")]
            bus_disconnects: meter.u64_counter("lorebay.live.bus.disconnects").build(),
            outbox_drain_duration: meter
                .f64_histogram("lorebay.live.outbox.drain.duration")
                .with_unit("s")
                .build(),
        }
    }

    pub(crate) fn stream_opened(&self) {
        self.streams_active.add(1, &[]);
    }

    pub(crate) fn stream_closed(&self, end_reason: &'static str) {
        self.streams_active.add(-1, &[]);
        self.streams_closed
            .add(1, &[KeyValue::new("end_reason", end_reason)]);
    }

    pub(crate) fn resync(&self, reason: &'static str) {
        self.mailbox_resyncs
            .add(1, &[KeyValue::new("reason", reason)]);
    }

    #[cfg(feature = "postgres")]
    pub(crate) fn bus_disconnect(&self) {
        self.bus_disconnects.add(1, &[]);
    }

    pub(crate) fn outbox_drain_duration(&self, elapsed: Duration) {
        self.outbox_drain_duration
            .record(elapsed.as_secs_f64(), &[]);
    }
}

pub(crate) struct StreamGuard {
    metrics: Option<LiveMetrics>,
}

impl StreamGuard {
    pub(crate) fn new(metrics: LiveMetrics) -> Self {
        metrics.stream_opened();
        Self {
            metrics: Some(metrics),
        }
    }

    pub(crate) fn close(mut self, reason: EndReason) {
        if let Some(metrics) = self.metrics.take() {
            metrics.stream_closed(end_reason_label(reason));
        }
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        if let Some(metrics) = self.metrics.take() {
            metrics.stream_closed("client_closed");
        }
    }
}

fn end_reason_label(reason: EndReason) -> &'static str {
    match reason {
        EndReason::ScopeLost => "scope_lost",
        EndReason::Shutdown => "shutdown",
        EndReason::TokenExpired => "token_expired",
    }
}
