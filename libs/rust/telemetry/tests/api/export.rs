use lorebay_telemetry::{Config, LogFormat, ServiceInfo, Telemetry, TelemetryError};
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use prost::Message;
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
        .environment("test")
        .otlp_endpoint(Some(collector.uri().parse::<Url>().unwrap()))
        .export_every(Some("1s".into()))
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

#[tokio::test(flavor = "multi_thread")]
async fn start_exports_request_duration_with_http_buckets_and_instance_id() {
    let collector = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/metrics"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&collector)
        .await;
    let config = Config::builder()
        .environment("test")
        .otlp_endpoint(Some(collector.uri().parse::<Url>().unwrap()))
        .build();
    let telemetry = Telemetry::start(&service(), &config).unwrap();
    telemetry
        .meter("lorebay-http")
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .build()
        .record(0.012, &[]);
    spawn_blocking(move || telemetry.shutdown())
        .await
        .unwrap()
        .unwrap();

    let requests = collector.received_requests().await.unwrap();
    let request = requests
        .iter()
        .find(|request| request.url.path() == "/v1/metrics")
        .unwrap();
    let export = ExportMetricsServiceRequest::decode(request.body.as_slice()).unwrap();
    let resource = &export.resource_metrics[0];
    let metric = resource
        .scope_metrics
        .iter()
        .flat_map(|scope| &scope.metrics)
        .find(|metric| metric.name == "http.server.request.duration")
        .unwrap();
    let Some(Data::Histogram(histogram)) = &metric.data else {
        panic!("request duration must export a histogram");
    };
    assert_eq!(metric.unit, "s");
    assert_eq!(
        histogram.data_points[0].explicit_bounds,
        [
            0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0
        ]
    );
    assert!(resource.resource.as_ref().unwrap().attributes.iter().any(|attribute| {
        attribute.key == "service.instance.id"
            && matches!(attribute.value.as_ref().and_then(|value| value.value.as_ref()), Some(Value::StringValue(value)) if !value.is_empty())
    }));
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
        .build()
}
