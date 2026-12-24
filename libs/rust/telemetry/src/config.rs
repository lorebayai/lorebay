use lorebay_config::Group;
use serde::Deserialize;
use tracing_subscriber::EnvFilter;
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
    #[builder(default = None)]
    pub export_interval_ms: Option<u64>,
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
            export_interval_ms: None,
        }
    }
}

impl Config {
    /// Checks `log_filter` and `export_interval_ms` through `group`.
    pub fn check(&self, group: &mut Group<'_>) {
        if EnvFilter::try_new(&self.log_filter).is_err() {
            group.refuse("log_filter", "a valid tracing filter directive");
        }
        group.count(
            "export_interval_ms",
            self.export_interval_ms,
            DEFAULT_EXPORT_INTERVAL_MS,
            1..,
        );
    }
}

pub(crate) const DEFAULT_EXPORT_INTERVAL_MS: u64 = 10_000;
const DEFAULT_LOG_FILTER: &str = "info";
