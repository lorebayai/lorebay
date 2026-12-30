use std::io::stdout;
use std::time::Duration;

use lorebay_config::Checks;
use opentelemetry::metrics::noop::NoopMeterProvider;
use opentelemetry::metrics::{Meter, MeterProvider};
use opentelemetry::trace::TracerProvider;
use opentelemetry::{KeyValue, global};
use opentelemetry_otlp::{
    ExporterBuildError, MetricExporter, Protocol, SpanExporter, WithExportConfig,
};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::error::OTelSdkError;
use opentelemetry_sdk::metrics::{
    Aggregation, Instrument, PeriodicReader, SdkMeterProvider, Stream,
};
use opentelemetry_sdk::trace::{BatchConfigBuilder, BatchSpanProcessor, SdkTracerProvider};
use thiserror::Error;
use tracing::{Metadata, Subscriber, warn};
use tracing_opentelemetry::OpenTelemetryLayer;
use tracing_subscriber::filter::{ParseError, filter_fn};
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt, registry};
use url::Url;
use uuid::Uuid;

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
    /// `telemetry.export_every` isn't a duration it allows.
    #[error("telemetry.export_every must be a duration from 1s to 3650d")]
    InvalidExportInterval,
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
        let mut checks = Checks::new(Vec::new());
        let interval = config.export_every(&mut checks.root().group("telemetry"));
        checks
            .finish()
            .map_err(|_| TelemetryError::InvalidExportInterval)?;
        let (tracer_provider, meter_provider) = config
            .otlp_endpoint
            .as_ref()
            .map(|endpoint| providers(service, endpoint, interval))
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
        let logs = fmt::layer().with_writer(stdout);
        let logs = match self.log_format {
            LogFormat::Json => logs.json().boxed(),
            LogFormat::Text => logs.boxed(),
        }
        .with_filter(filter_fn(allow_telemetry_metadata));
        let spans = self.tracer_provider.as_ref().map(|provider| {
            OpenTelemetryLayer::new(provider.tracer(TRACER_SCOPE))
                .with_filter(filter_fn(allow_telemetry_metadata))
        });
        registry().with(filter).with(logs).with(spans)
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

/// Installs the subscriber and `log` bridge once per process, plus the meter provider when export is enabled.
pub fn init(service: &ServiceInfo, config: &Config) -> Result<TelemetryGuard, TelemetryError> {
    let telemetry = Telemetry::start(service, config)?;
    if telemetry.subscriber().try_init().is_err() {
        let _ = telemetry.shutdown();
        return Err(TelemetryError::Installed);
    }
    if let Some(provider) = &telemetry.meter_provider {
        global::set_meter_provider(provider.clone());
    }
    Ok(TelemetryGuard {
        telemetry: Some(telemetry),
    })
}

const TRACER_SCOPE: &str = env!("CARGO_PKG_NAME");
const TRACES_PATH: &str = "/v1/traces";
const METRICS_PATH: &str = "/v1/metrics";
// OpenTelemetry HTTP semantic conventions define duration buckets in seconds.
const HTTP_DURATION_BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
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
    endpoint: &Url,
    interval: Duration,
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
            KeyValue::new("deployment.environment.name", service.environment.clone()),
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
        .with_span_processor(processor)
        .with_resource(resource.clone())
        .build();
    let meter_provider = SdkMeterProvider::builder()
        .with_view(http_duration_view)
        .with_reader(reader)
        .with_resource(resource)
        .build();
    Ok((tracer_provider, meter_provider))
}

fn http_duration_view(instrument: &Instrument) -> Option<Stream> {
    if instrument.name() != "http.server.request.duration" {
        return None;
    }
    Stream::builder()
        .with_aggregation(Aggregation::ExplicitBucketHistogram {
            boundaries: HTTP_DURATION_BUCKETS.to_vec(),
            record_min_max: true,
        })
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
