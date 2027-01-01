use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};

pub(crate) struct WorkflowMetrics {
    exports_builds: Counter<u64>,
    exports_build_duration: Histogram<f64>,
    previews_attempts: Counter<u64>,
    previews_attempt_duration: Histogram<f64>,
    files_scans: Counter<u64>,
    files_scan_duration: Histogram<f64>,
}

impl WorkflowMetrics {
    pub(crate) fn export_build(&self, outcome: &'static str, elapsed: Duration) {
        record_pair(
            &self.exports_builds,
            &self.exports_build_duration,
            outcome,
            elapsed,
        );
    }

    pub(crate) fn preview_attempt(&self, outcome: &'static str, elapsed: Duration) {
        record_pair(
            &self.previews_attempts,
            &self.previews_attempt_duration,
            outcome,
            elapsed,
        );
    }

    pub(crate) fn file_scan(&self, outcome: &'static str, elapsed: Duration) {
        record_pair(
            &self.files_scans,
            &self.files_scan_duration,
            outcome,
            elapsed,
        );
    }
}

pub(crate) fn workflow_metrics() -> &'static WorkflowMetrics {
    static METRICS: OnceLock<WorkflowMetrics> = OnceLock::new();
    METRICS.get_or_init(|| {
        let meter = global::meter("lorebay-core");
        WorkflowMetrics {
            exports_builds: meter.u64_counter("lorebay.exports.builds").build(),
            exports_build_duration: meter
                .f64_histogram("lorebay.exports.build.duration")
                .with_unit("s")
                .build(),
            previews_attempts: meter.u64_counter("lorebay.previews.attempts").build(),
            previews_attempt_duration: meter
                .f64_histogram("lorebay.previews.attempt.duration")
                .with_unit("s")
                .build(),
            files_scans: meter.u64_counter("lorebay.files.scans").build(),
            files_scan_duration: meter
                .f64_histogram("lorebay.files.scan.duration")
                .with_unit("s")
                .build(),
        }
    })
}

fn record_pair(
    counter: &Counter<u64>,
    histogram: &Histogram<f64>,
    outcome: &'static str,
    elapsed: Duration,
) {
    let attrs = [KeyValue::new("outcome", outcome)];
    counter.add(1, &attrs);
    histogram.record(elapsed.as_secs_f64(), &attrs);
}
