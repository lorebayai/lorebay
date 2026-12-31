use std::fs;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value as OtelValue;
use opentelemetry_proto::tonic::metrics::v1::Metric;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use prost::Message;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use wiremock::Request;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::health::{executable_config, start_executable, stop_executable};
use crate::helpers::{Directory, TEST_TIMEOUT};

#[tokio::test]
async fn serve_exports_request_span_metrics_and_environment_to_collector() {
    let collector = MockServer::start().await;
    for signal_path in ["/v1/traces", "/v1/metrics"] {
        Mock::given(method("POST"))
            .and(path(signal_path))
            .respond_with(ResponseTemplate::new(200))
            .mount(&collector)
            .await;
    }

    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["telemetry"] = json!({
        "otlp_endpoint": collector.uri(),
        "environment": "staging",
        "export_every": "1s",
    });
    fs::write(&config, settings.to_string()).unwrap();

    let (mut child, address, _logs) = start_executable(&config).await;
    let response = Client::builder()
        .no_proxy()
        .timeout(TEST_TIMEOUT)
        .build()
        .unwrap()
        .get(format!("http://{address}/unmatched-telemetry-probe"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    stop_executable(&mut child).await;

    let requests = collector.received_requests().await.unwrap();
    assert_trace_export(&requests);
    assert_metric_export(&requests);
}

fn assert_trace_export(requests: &[Request]) {
    let exported = requests
        .iter()
        .filter(|request| request.url.path() == "/v1/traces")
        .map(|request| ExportTraceServiceRequest::decode(request.body.as_slice()).unwrap())
        .flat_map(|export| export.resource_spans)
        .any(|resource_span| {
            let attrs = &resource_span.resource.as_ref().unwrap().attributes;
            has_string_attr(attrs, "deployment.environment.name", "staging")
                && resource_span
                    .scope_spans
                    .iter()
                    .flat_map(|scope| &scope.spans)
                    .any(|span| span.name == "http.request")
        });
    assert!(
        exported,
        "expected http.request span with deployment.environment.name=staging"
    );
}

fn assert_metric_export(requests: &[Request]) {
    let exported = requests
        .iter()
        .filter(|request| request.url.path() == "/v1/metrics")
        .map(|request| ExportMetricsServiceRequest::decode(request.body.as_slice()).unwrap())
        .flat_map(|export| export.resource_metrics)
        .any(|resource_metric| {
            let attrs = &resource_metric.resource.as_ref().unwrap().attributes;
            has_string_attr(attrs, "deployment.environment.name", "staging")
                && has_nonempty_attr(attrs, "service.instance.id")
                && resource_metric
                    .scope_metrics
                    .iter()
                    .flat_map(|scope| &scope.metrics)
                    .any(is_http_duration_metric)
        });
    assert!(
        exported,
        "expected http.server.request.duration with HTTP buckets, service.instance.id and deployment.environment.name=staging"
    );
}

fn is_http_duration_metric(metric: &Metric) -> bool {
    let Some(Data::Histogram(histogram)) = &metric.data else {
        return false;
    };
    metric.name == "http.server.request.duration"
        && metric.unit == "s"
        && histogram.data_points.iter().any(|point| {
            point.explicit_bounds
                == [
                    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
                ]
        })
}

fn has_nonempty_attr(attributes: &[KeyValue], key: &str) -> bool {
    attributes.iter().any(|attr| {
        attr.key == key
            && matches!(
                attr.value.as_ref().and_then(|value| value.value.as_ref()),
                Some(OtelValue::StringValue(value)) if !value.is_empty()
            )
    })
}

fn has_string_attr(attributes: &[KeyValue], key: &str, expected: &str) -> bool {
    attributes.iter().any(|attr| {
        attr.key == key
            && matches!(
                attr.value.as_ref().and_then(|value| value.value.as_ref()),
                Some(OtelValue::StringValue(value)) if value == expected
            )
    })
}
