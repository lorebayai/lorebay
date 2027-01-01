use lorebay_telemetry::{Config, LogFormat, ServiceInfo, Telemetry, TelemetryError};
use opentelemetry::KeyValue;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue as ProtoKeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::Metric;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value as NumberValue;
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
async fn start_exports_metrics_with_buckets_allowed_keys_and_instance_id() {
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
    record_metric_samples(&telemetry);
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
    assert_exported_metrics(&export);
}

fn record_metric_samples(telemetry: &Telemetry) {
    let duration = telemetry
        .meter("lorebay-http")
        .f64_histogram("http.server.request.duration")
        .with_unit("s")
        .build();
    for (value, tenant, account, request_id, client_addr, url) in [
        (
            0.012,
            "tenant-1",
            "account-1",
            "req-1",
            "203.0.113.1",
            "https://example.com/1",
        ),
        (
            0.020,
            "tenant-2",
            "account-2",
            "req-2",
            "203.0.113.2",
            "https://example.com/2",
        ),
    ] {
        duration.record(
            value,
            &[
                KeyValue::new("http.route", "/v1/tasks"),
                KeyValue::new("tenant_id", tenant),
                KeyValue::new("account_id", account),
                KeyValue::new("http_request_id", request_id),
                KeyValue::new("client.address", client_addr),
                KeyValue::new("url.full", url),
            ],
        );
    }

    let auth_events = telemetry
        .meter("lorebay-auth")
        .u64_counter("lorebay.auth.events")
        .build();
    for (tenant, client_addr) in [("tenant-1", "203.0.113.1"), ("tenant-2", "203.0.113.2")] {
        auth_events.add(
            1,
            &[
                KeyValue::new("flow", "sign_in"),
                KeyValue::new("tenant_id", tenant),
                KeyValue::new("client.address", client_addr),
            ],
        );
    }
}

fn assert_exported_metrics(export: &ExportMetricsServiceRequest) {
    let resource = &export.resource_metrics[0];
    let metrics: Vec<_> = resource
        .scope_metrics
        .iter()
        .flat_map(|scope| &scope.metrics)
        .collect();
    assert_http_duration(&metrics);
    assert_auth_events(&metrics);
    assert!(resource.resource.as_ref().is_some_and(|resource| {
        resource.attributes.iter().any(|attribute| {
            attribute.key == "service.instance.id"
                && matches!(
                    attribute.value.as_ref().and_then(|value| value.value.as_ref()),
                    Some(Value::StringValue(value)) if !value.is_empty()
                )
        })
    }));
}

fn assert_http_duration(metrics: &[&Metric]) {
    let found = metrics
        .iter()
        .find(|metric| metric.name == "http.server.request.duration");
    assert!(found.is_some(), "expected http.server.request.duration");
    let Some(metric) = found else {
        return;
    };
    assert_eq!(metric.unit, "s");
    let Some(Data::Histogram(histogram)) = &metric.data else {
        assert!(matches!(metric.data, Some(Data::Histogram(_))));
        return;
    };
    assert_eq!(histogram.data_points.len(), 1);
    assert_eq!(histogram.data_points[0].count, 2);
    assert_eq!(
        histogram.data_points[0].explicit_bounds,
        [
            0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0
        ]
    );
    assert_only_string_attr(
        &histogram.data_points[0].attributes,
        "http.route",
        "/v1/tasks",
    );
}

fn assert_auth_events(metrics: &[&Metric]) {
    let found = metrics
        .iter()
        .find(|metric| metric.name == "lorebay.auth.events");
    assert!(found.is_some(), "expected lorebay.auth.events");
    let Some(metric) = found else {
        return;
    };
    let Some(Data::Sum(sum)) = &metric.data else {
        assert!(matches!(metric.data, Some(Data::Sum(_))));
        return;
    };
    assert_eq!(sum.data_points.len(), 1);
    assert_eq!(sum.data_points[0].value, Some(NumberValue::AsInt(2)));
    assert_only_string_attr(&sum.data_points[0].attributes, "flow", "sign_in");
}

fn assert_only_string_attr(attributes: &[ProtoKeyValue], key: &str, expected: &str) {
    assert_eq!(attributes.len(), 1, "unexpected attributes: {attributes:?}");
    assert_eq!(attributes[0].key, key);
    assert!(matches!(
        attributes[0].value.as_ref().and_then(|value| value.value.as_ref()),
        Some(Value::StringValue(value)) if value == expected
    ));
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
