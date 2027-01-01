use std::fs;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value as OtelValue;
use opentelemetry_proto::tonic::metrics::v1::Metric;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use prost::Message;
use reqwest::{Client, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Table};
use serde_json::{Value, json};
use tempfile::TempDir;
use wiremock::Request;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::health::{executable_config, start_executable, stop_executable};
use crate::helpers::{Directory, Server, TEST_TIMEOUT};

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

#[tokio::test]
async fn serve_logs_one_error_line_with_cause_when_request_fails() {
    let mut server = Server::executable().await;
    let tokens = server.tokens().await;
    let token = tokens["access_token"].as_str().unwrap();

    let database = server.open_database().await;
    database
        .execute(Table::rename().table(
            Alias::new("space_tenant"),
            Alias::new("space_tenant_broken"),
        ))
        .await
        .unwrap();
    database.close().await.unwrap();

    let response = server
        .client
        .get(format!("{}/v1/namespaces", server.api_base()))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let request_id = response
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "server.internal");

    let finished = server
        .wait_for_worker_event_matching(|event| {
            event
                .get("message")
                .is_some_and(|value| value == "request finished")
                && event
                    .get("http_request_id")
                    .is_some_and(|value| value == &request_id)
        })
        .await;
    let mut matching_errors = vec![finished.clone()];
    matching_errors.extend(server.worker_events_so_far().into_iter().filter(|event| {
        event.get("level").is_some_and(|value| value == "ERROR")
            && event
                .get("http_request_id")
                .is_some_and(|value| value == &request_id)
    }));
    assert_eq!(
        matching_errors.len(),
        1,
        "expected one ERROR event for {request_id}, got: {matching_errors:?}"
    );
    assert_eq!(finished.get("level").map(String::as_str), Some("ERROR"));
    let cause = finished
        .get("error")
        .expect("expected request finished ERROR event to carry error");
    assert!(
        cause.contains("space_tenant"),
        "expected error to name space_tenant, got: {cause}"
    );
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
