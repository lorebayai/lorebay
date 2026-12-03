use std::num::NonZeroU64;

use lorebay_telemetry::{Config, LogFormat, ServiceInfo, Telemetry, TelemetryError};
use tokio::task::spawn_blocking;
use tracing::subscriber::with_default;
use tracing::{info, info_span};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test(flavor = "multi_thread")]
async fn start_exports_span_and_metric_to_collector() {
    let collector = MockServer::start().await;
    for signal_path in ["/v1/traces", "/v1/metrics"] {
        Mock::given(method("POST"))
            .and(path(signal_path))
            .respond_with(ResponseTemplate::new(200))
            .mount(&collector)
            .await;
    }
    let config = Config::builder()
        .otlp_endpoint(Some(collector.uri().parse::<Url>().unwrap()))
        .export_interval_ms(NonZeroU64::new(100).unwrap())
        .log_filter("info")
        .log_format(LogFormat::Text)
        .build();

    let telemetry = Telemetry::start(&service(), &config).unwrap();
    with_default(telemetry.subscriber(), || {
        info_span!("scenario").in_scope(|| info!("inside"));
    });
    telemetry
        .meter("scenario")
        .u64_counter("scenario.calls")
        .build()
        .add(1, &[]);
    spawn_blocking(move || telemetry.shutdown())
        .await
        .unwrap()
        .unwrap();

    let requests = collector.received_requests().await.unwrap();
    for signal_path in ["/v1/traces", "/v1/metrics"] {
        assert!(
            requests.iter().any(|request| {
                request.url.path() == signal_path
                    && request
                        .headers
                        .get("content-type")
                        .is_some_and(|value| value == "application/x-protobuf")
            }),
            "the collector receives each signal"
        );
    }
}

#[test]
fn start_refuses_invalid_log_filter() {
    let config = Config::builder().log_filter("info,[").build();

    assert!(
        matches!(
            Telemetry::start(&service(), &config),
            Err(TelemetryError::Filter(_))
        ),
        "an invalid directive is a configuration error"
    );
}

#[tokio::test]
async fn start_without_endpoint_records_and_shuts_down() {
    let telemetry = Telemetry::start(&service(), &Config::default()).unwrap();
    with_default(telemetry.subscriber(), || {
        info_span!("scenario").in_scope(|| info!("inside"));
    });
    telemetry
        .meter("scenario")
        .u64_counter("scenario.calls")
        .build()
        .add(1, &[]);

    telemetry.shutdown().unwrap();
}

fn service() -> ServiceInfo {
    ServiceInfo::builder()
        .name("scenario")
        .version("1.0.0")
        .environment("test")
        .build()
}
