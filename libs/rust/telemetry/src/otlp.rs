use std::io::stdout;
use std::panic;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use lorebay_config::{Checks, SectionsError};
use opentelemetry::metrics::noop::NoopMeterProvider;
use opentelemetry::metrics::{Meter, MeterProvider};
use opentelemetry::trace::TracerProvider;
use opentelemetry::{Key, KeyValue, global};
use opentelemetry_otlp::{
    ExporterBuildError, MetricExporter, Protocol, SpanExporter, WithExportConfig,
};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkError;
use opentelemetry_sdk::metrics::{
    Aggregation, Instrument, PeriodicReader, SdkMeterProvider, Stream,
};
use opentelemetry_sdk::trace::{
    BatchConfigBuilder, BatchSpanProcessor, Sampler, SdkTracerProvider,
};
use thiserror::Error;
use tracing::{Metadata, Subscriber, error, warn};
use tracing_opentelemetry::OpenTelemetryLayer;
use tracing_subscriber::filter::{ParseError, filter_fn};
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt, registry};
use url::Url;
use uuid::Uuid;

use crate::trace_ids::{DispatchCapture, TraceIdJsonFormat};
use crate::{Config, LogFormat, ServiceInfo};

/// Failures while starting, installing or shutting down telemetry.
#[derive(Debug, Error)]
pub enum TelemetryError {
    /// An OTLP exporter could not be built.
    #[error(transparent)]
    Exporter(#[from] ExporterBuildError),
    /// `telemetry.log_filter` contains an invalid directive.
    #[error(transparent)]
    Filter(#[from] ParseError),
    /// The process already has a subscriber or a `log` logger.
    #[error("a global tracing subscriber or log logger is already installed")]
    Installed,
    /// `telemetry.environment` is empty or whitespace.
    #[error("telemetry.environment must be a nonempty environment name")]
    InvalidEnvironment,
    /// `telemetry.export_every` isn't a duration it allows.
    #[error("telemetry.export_every must be a duration from 1s to 3650d")]
    InvalidExportInterval,
    /// `telemetry.trace_sample_ratio` isn't a finite number from 0 to 1.
    #[error("telemetry.trace_sample_ratio must be a finite number from 0 to 1")]
    InvalidTraceSampleRatio,
    /// A provider failed to shut down.
    #[error(transparent)]
    Shutdown(#[from] OTelSdkError),
}

/// A subscriber and optional export pipelines owned by the caller.
#[derive(Debug)]
pub struct Telemetry {
    tracer_provider: Option<SdkTracerProvider>,
    meter_provider: Option<SdkMeterProvider>,
    log_filter: String,
    log_format: LogFormat,
}

/// Flushes buffered spans and metrics when dropped.
#[derive(Debug)]
#[must_use = "dropping the guard shuts telemetry down; hold it until the process exits"]
pub struct TelemetryGuard {
    telemetry: Option<Telemetry>,
}

impl Telemetry {
    /// Builds the log and export pipelines without installing anything process-wide.
    pub fn start(service: &ServiceInfo, config: &Config) -> Result<Self, TelemetryError> {
        EnvFilter::try_new(&config.log_filter)?;
        if config.environment.trim().is_empty() {
            return Err(TelemetryError::InvalidEnvironment);
        }
        let mut checks = Checks::new(Vec::new());
        let mut root = checks.root();
        let mut group = root.group("telemetry");
        let interval = config.export_every(&mut group);
        let sample_ratio = config.trace_sample_ratio(&mut group);
        if let Err(error) = checks.finish() {
            return Err(match error {
                SectionsError::Problems(problems)
                    if problems
                        .iter()
                        .any(|problem| problem.key() == "telemetry.trace_sample_ratio") =>
                {
                    TelemetryError::InvalidTraceSampleRatio
                }
                _ => TelemetryError::InvalidExportInterval,
            });
        }
        let (tracer_provider, meter_provider) = config
            .otlp_endpoint
            .as_ref()
            .map(|endpoint| {
                providers(
                    service,
                    &config.environment,
                    endpoint,
                    interval,
                    sample_ratio,
                )
            })
            .transpose()?
            .unzip();
        Ok(Self {
            tracer_provider,
            meter_provider,
            log_filter: config.log_filter.clone(),
            log_format: config.log_format,
        })
    }

    /// Returns a subscriber with the configured log filter, format and optional span export.
    pub fn subscriber(&self) -> impl Subscriber + Send + Sync + 'static + use<> {
        let filter = EnvFilter::builder().parse_lossy(&self.log_filter);
        let dispatch = Arc::new(OnceLock::new());
        let logs = fmt::layer().with_writer(stdout);
        let logs = match self.log_format {
            LogFormat::Json => logs
                .json()
                .event_format(TraceIdJsonFormat::new(dispatch.clone()))
                .boxed(),
            LogFormat::Text => logs.boxed(),
        }
        .with_filter(filter_fn(allow_telemetry_metadata));
        let spans = self.tracer_provider.as_ref().map(|provider| {
            OpenTelemetryLayer::new(provider.tracer(TRACER_SCOPE))
                .with_filter(filter_fn(allow_telemetry_metadata))
        });
        registry()
            .with(filter)
            .with(DispatchCapture(dispatch))
            .with(logs)
            .with(spans)
    }

    /// Returns a meter whose instruments record only when export is enabled.
    pub fn meter(&self, name: &'static str) -> Meter {
        self.meter_provider.as_ref().map_or_else(
            || NoopMeterProvider::new().meter(name),
            |provider| provider.meter(name),
        )
    }

    /// Flushes and stops the exporters.
    pub fn shutdown(self) -> Result<(), TelemetryError> {
        let spans = self
            .tracer_provider
            .map_or(Ok(()), |provider| provider.shutdown());
        let metrics = self
            .meter_provider
            .map_or(Ok(()), |provider| provider.shutdown());
        spans?;
        metrics?;
        Ok(())
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        if let Some(telemetry) = self.telemetry.take()
            && let Err(error) = telemetry.shutdown()
        {
            warn!(%error, "telemetry shutdown failed");
        }
    }
}

/// Installs the subscriber, panic hook and `log` bridge once per process, plus the meter provider when export is enabled.
pub fn init(service: &ServiceInfo, config: &Config) -> Result<TelemetryGuard, TelemetryError> {
    let telemetry = Telemetry::start(service, config)?;
    if telemetry.subscriber().try_init().is_err() {
        let _ = telemetry.shutdown();
        return Err(TelemetryError::Installed);
    }
    if let Some(provider) = &telemetry.meter_provider {
        global::set_meter_provider(provider.clone());
    }
    install_panic_hook();
    Ok(TelemetryGuard {
        telemetry: Some(telemetry),
    })
}

fn install_panic_hook() {
    panic::set_hook(Box::new(|info| {
        let location = info.location().map(|location| {
            format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        });
        let current = thread::current();
        let thread = current
            .name()
            .map_or_else(|| format!("{:?}", current.id()), str::to_owned);
        error!(location = location.as_deref(), thread, "panic");
    }));
}

// Only reviewed keys with code-bounded values are exported, so IDs, tokens, addresses and URLs never reach the collector.
const METRIC_ATTRIBUTE_KEYS: &[&str] = &[
    "backend",
    "bucket",
    "class",
    "consumer",
    "decision",
    "end_reason",
    "error.type",
    "error_kind",
    "flow",
    "http.request.method",
    "http.response.status_code",
    "http.route",
    "job",
    "key",
    "kind",
    "lane",
    "listener",
    "operation",
    "outcome",
    "pool",
    "preview_kind",
    "reason",
    "rendition_kind",
    "result",
    "state",
    "tool",
];
const TRACER_SCOPE: &str = env!("CARGO_PKG_NAME");
const TRACES_PATH: &str = "/v1/traces";
const METRICS_PATH: &str = "/v1/metrics";
const HTTP_DURATION_INSTRUMENTS: &[&str] = &[
    "http.server.request.duration",
    "lorebay.web_proxy.duration",
    "lorebay.notifications.provider.duration",
    "lorebay.storage.operation.duration",
    "lorebay.files.scan.duration",
];
// OpenTelemetry HTTP semantic conventions define short-operation duration buckets in seconds.
const HTTP_DURATION_BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];
const LONG_RUNNING_DURATION_INSTRUMENTS: &[&str] = &[
    "lorebay.mcp.tool.duration",
    "lorebay.live.outbox.drain.duration",
    "lorebay.jobs.step.duration",
    "lorebay.events.consumer.batch.duration",
    "lorebay.storage.orphan_scan.duration",
    "lorebay.exports.build.duration",
    "lorebay.previews.attempt.duration",
    "lorebay.renderer.duration",
];
// Long-running operation buckets in seconds cover background jobs, workflows and renders.
const LONG_RUNNING_DURATION_BUCKETS: &[f64] = &[
    0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0,
];
const DATABASE_DURATION_INSTRUMENTS: &[&str] =
    &["lorebay.db.write.duration", "lorebay.db.write.begin_wait"];
// OpenTelemetry database semantic conventions define duration buckets in seconds.
const DATABASE_DURATION_BUCKETS: &[f64] = &[
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

// rmcp 3.12.1 logs full RPC payloads (including `?result` and `?message`) at trace/debug/info.
fn allow_telemetry_metadata(metadata: &Metadata<'_>) -> bool {
    !(metadata.is_event()
        && metadata.target().starts_with("rmcp")
        && metadata.fields().iter().any(|field| {
            matches!(
                field.name(),
                "result" | "request" | "message" | "notification" | "evt"
            )
        }))
}

fn providers(
    service: &ServiceInfo,
    environment: &str,
    endpoint: &Url,
    interval: Duration,
    sample_ratio: f64,
) -> Result<(SdkTracerProvider, SdkMeterProvider), ExporterBuildError> {
    let spans = SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(signal_endpoint(endpoint, TRACES_PATH))
        .build()?;
    let metrics = MetricExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(signal_endpoint(endpoint, METRICS_PATH))
        .build()?;

    // The empty builder leaves service identity independent of OTEL_* resource detectors.
    let resource = Resource::builder_empty()
        .with_service_name(service.name.clone())
        .with_attributes([
            KeyValue::new("service.version", service.version.clone()),
            KeyValue::new("service.instance.id", Uuid::now_v7().to_string()),
            KeyValue::new("deployment.environment.name", environment.to_owned()),
        ])
        .build();
    let batch = BatchConfigBuilder::default()
        .with_scheduled_delay(interval)
        .build();
    let processor = BatchSpanProcessor::builder(spans)
        .with_batch_config(batch)
        .build();
    let reader = PeriodicReader::builder(metrics)
        .with_interval(interval)
        .build();
    let tracer_provider = SdkTracerProvider::builder()
        .with_sampler(Sampler::TraceIdRatioBased(sample_ratio))
        .with_span_processor(processor)
        .with_resource(resource.clone())
        .build();
    let meter_provider = SdkMeterProvider::builder()
        .with_view(metric_view)
        .with_reader(reader)
        .with_resource(resource)
        .build();
    Ok((tracer_provider, meter_provider))
}

fn allowed_attribute_keys() -> impl Iterator<Item = Key> {
    METRIC_ATTRIBUTE_KEYS
        .iter()
        .copied()
        .map(Key::from_static_str)
}

fn duration_buckets(name: &str) -> Option<&'static [f64]> {
    [
        (HTTP_DURATION_INSTRUMENTS, HTTP_DURATION_BUCKETS),
        (
            LONG_RUNNING_DURATION_INSTRUMENTS,
            LONG_RUNNING_DURATION_BUCKETS,
        ),
        (DATABASE_DURATION_INSTRUMENTS, DATABASE_DURATION_BUCKETS),
    ]
    .into_iter()
    .find_map(|(names, buckets)| names.contains(&name).then_some(buckets))
}

fn metric_view(instrument: &Instrument) -> Option<Stream> {
    if let Some(buckets) = duration_buckets(instrument.name()) {
        match Stream::builder()
            .with_allowed_attribute_keys(allowed_attribute_keys())
            .with_aggregation(Aggregation::ExplicitBucketHistogram {
                boundaries: buckets.to_vec(),
                record_min_max: true,
            })
            .build()
        {
            Ok(stream) => return Some(stream),
            Err(error) => error!(
                %error,
                instrument = instrument.name(),
                "failed to build metric bucket stream"
            ),
        }
    }
    // Returning `None` falls back to the SDK default stream, which drops the attribute allowlist.
    Stream::builder()
        .with_allowed_attribute_keys(allowed_attribute_keys())
        .build()
        .ok()
}

fn signal_endpoint(base: &Url, signal_path: &str) -> String {
    let mut endpoint = base.clone();
    endpoint.set_path(&format!(
        "{}{signal_path}",
        base.path().trim_end_matches('/')
    ));
    endpoint.into()
}
