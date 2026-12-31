use std::time::Duration;

use lorebay_config::{DURATION_RANGE, DurationText, Group};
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
    /// The time between exports of buffered data, `1s` to `3650d`; `10s` by default.
    #[builder(default = None)]
    pub export_every: Option<DurationText>,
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
            export_every: None,
        }
    }
}

impl Config {
    /// Checks `log_filter` and `export_every` through `group`.
    pub fn check(&self, group: &mut Group<'_>) {
        if EnvFilter::try_new(&self.log_filter).is_err() {
            group.refuse("log_filter", "a valid tracing filter directive");
        }
        self.export_every(group);
    }

    /// Reads `export_every` through `group`.
    pub(crate) fn export_every(&self, group: &mut Group<'_>) -> Duration {
        group
            .duration(
                "export_every",
                self.export_every.as_ref(),
                DEFAULT_EXPORT_EVERY,
                DURATION_RANGE,
            )
            .value
    }
}

const DEFAULT_EXPORT_EVERY: Duration = Duration::from_secs(10);
const DEFAULT_LOG_FILTER: &str = "info";

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use lorebay_config::{Checks, DurationText};

    use super::Config;

    #[test]
    fn configuration_page_export_every_matches_code_default() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/reference/server-owners/configuration.md");
        let text =
            fs::read_to_string(&page).expect("read docs/reference/server-owners/configuration.md");
        let default = table_default(&text, "telemetry.export_every");

        let mut default_checks = Checks::new(Vec::new());
        let from_default = Config::default().export_every(&mut default_checks.root());
        default_checks.finish().expect("default checks");

        let mut page_checks = Checks::new(Vec::new());
        let configured = Config {
            export_every: Some(DurationText::from(default.as_str())),
            ..Config::default()
        };
        let from_page = configured.export_every(&mut page_checks.root());
        page_checks.finish().expect("page checks");

        assert_eq!(from_page, from_default);
    }

    fn table_default(markdown: &str, key: &str) -> String {
        let row = markdown
            .lines()
            .find_map(|line| {
                let mut cells = line.trim().strip_prefix('|')?.split('|').map(str::trim);
                let first = cells.next()?;
                let second = cells.next()?;
                (first.strip_prefix('`')?.strip_suffix('`')? == key).then_some(second)
            })
            .unwrap_or_else(|| {
                panic!("missing row for {key} in docs/reference/server-owners/configuration.md")
            });
        row.strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .filter(|s| !s.contains('`'))
            .unwrap_or_else(|| panic!("expected backticked default for {key}, found {row}"))
            .to_owned()
    }
}
