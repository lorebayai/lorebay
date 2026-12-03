use std::num::NonZeroU64;

use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::Url;

/// The server config's `telemetry` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Tracing filter directives for logs and exported spans.
    #[builder(default = DEFAULT_LOG_FILTER.into())]
    pub log_filter: String,
    /// The format of logs written to stdout.
    #[builder(default = LogFormat::default())]
    pub log_format: LogFormat,
    /// The collector's OTLP/HTTP base URL. Export is disabled when absent.
    #[builder(default = None)]
    pub otlp_endpoint: Option<Url>,
    /// The interval in milliseconds between exports of buffered data.
    #[builder(default = default_export_interval())]
    pub export_interval_ms: NonZeroU64,
}

/// The log format serialized as `json` or `text` in configuration.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LogFormat {
    /// Logs as JSON objects.
    #[default]
    Json,
    /// Logs as plain text.
    Text,
}

/// Identifies the service on exported spans and metrics.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ServiceInfo {
    /// The service's name across deployments.
    pub name: String,
    /// The running service's version.
    pub version: String,
    /// The deployment environment, reported as `deployment.environment.name`.
    pub environment: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            log_filter: DEFAULT_LOG_FILTER.into(),
            log_format: LogFormat::default(),
            otlp_endpoint: None,
            export_interval_ms: default_export_interval(),
        }
    }
}

const DEFAULT_LOG_FILTER: &str = "info";
const DEFAULT_EXPORT_INTERVAL_MS: u64 = 10_000;

fn default_export_interval() -> NonZeroU64 {
    NonZeroU64::new(DEFAULT_EXPORT_INTERVAL_MS).unwrap_or(NonZeroU64::MIN)
}
