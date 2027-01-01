use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use lorebay_renderer::{REASON_SOURCE_TOO_LARGE, RenditionKind};
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value as OtelValue;
use opentelemetry_proto::tonic::metrics::v1::Metric;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use prost::Message;
use reqwest::{Client, StatusCode};
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::{Instant, sleep, timeout};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::helpers::{assert_unrenderable, mount_engine_ready, pdf_request, post_render};

const LONG_RUNNING_BUCKETS: &[f64] = &[
    0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0,
];
const READY_TIMEOUT: Duration = Duration::from_secs(60);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

#[tokio::test]
async fn serve_exports_render_metrics_to_configured_collector() -> Result<()> {
    let collector = MockServer::start().await;
    for signal_path in ["/v1/traces", "/v1/metrics"] {
        Mock::given(method("POST"))
            .and(path(signal_path))
            .respond_with(ResponseTemplate::new(200))
            .mount(&collector)
            .await;
    }
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let source = MockServer::start().await;

    let address = free_loopback_address()?;
    let workdir = TempDir::new()?;
    let mut child = spawn_sidecar(workdir.path(), address, &engine.uri(), &collector.uri())?;
    let client = Client::builder().no_proxy().timeout(STOP_TIMEOUT).build()?;
    let base = Url::parse(&format!("http://{address}"))?;
    wait_ready(&client, &base, &mut child).await?;

    let request = pdf_request(&source, 1_000_001, RenditionKind::Still, 1024)?;
    let response = post_render(&client, &base, &request).await?;
    assert_unrenderable(response, REASON_SOURCE_TOO_LARGE).await?;
    stop_sidecar(&mut child).await?;

    let requests = collector
        .received_requests()
        .await
        .context("collector requests were not recorded")?;
    assert_render_metrics(&requests)?;
    Ok(())
}

fn free_loopback_address() -> Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?)
}

fn spawn_sidecar(
    workdir: &Path,
    address: SocketAddr,
    docker_host: &str,
    otlp_endpoint: &str,
) -> Result<Child> {
    Ok(Command::new(env!("CARGO_BIN_EXE_lorebay-renderer"))
        .arg("serve")
        .current_dir(workdir)
        .env_clear()
        .env("LOREBAY_RENDERER__LISTEN_ADDRESS", address.to_string())
        .env("LOREBAY_RENDERER__SANDBOX__DOCKER_HOST", docker_host)
        .env("LOREBAY_RENDERER__TELEMETRY__OTLP_ENDPOINT", otlp_endpoint)
        .env("LOREBAY_RENDERER__TELEMETRY__EXPORT_EVERY", "1s")
        .env("LOREBAY_RENDERER__LIMITS__LARGEST_SOURCE", "1MB")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?)
}

async fn wait_ready(client: &Client, base: &Url, child: &mut Child) -> Result<()> {
    let openapi = base.join("/openapi.json")?;
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        if let Some(status) = child.try_wait()? {
            bail!("lorebay-renderer exited with {status} before answering /openapi.json");
        }
        if let Ok(response) = client.get(openapi.clone()).send().await
            && response.status() == StatusCode::OK
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("lorebay-renderer did not answer /openapi.json within {READY_TIMEOUT:?}");
        }
        sleep(Duration::from_millis(50)).await;
    }
}

async fn stop_sidecar(child: &mut Child) -> Result<()> {
    let pid = child.id().context("sidecar child has no PID")?;
    let status = Command::new("/bin/kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()
        .await?;
    assert!(status.success(), "SIGTERM failed");
    let exited = timeout(STOP_TIMEOUT, child.wait())
        .await
        .context("lorebay-renderer did not exit after SIGTERM")??;
    assert!(exited.success(), "lorebay-renderer exited with {exited}");
    Ok(())
}

fn assert_render_metrics(requests: &[Request]) -> Result<()> {
    let mut saw_renders = false;
    let mut saw_duration = false;
    for request in requests
        .iter()
        .filter(|request| request.url.path() == "/v1/metrics")
    {
        let export = ExportMetricsServiceRequest::decode(request.body.as_slice())?;
        for resource_metric in &export.resource_metrics {
            let Some(resource) = resource_metric.resource.as_ref() else {
                continue;
            };
            if !has_string_attr(&resource.attributes, "service.name", "lorebay-renderer") {
                continue;
            }
            for metric in resource_metric
                .scope_metrics
                .iter()
                .flat_map(|scope| &scope.metrics)
            {
                saw_renders |= is_unrenderable_count(metric);
                saw_duration |= is_unrenderable_duration(metric);
            }
        }
    }
    assert!(
        saw_renders,
        "expected lorebay.renderer.renders with outcome=unrenderable and service.name=lorebay-renderer"
    );
    assert!(
        saw_duration,
        "expected lorebay.renderer.duration with long-running buckets, outcome=unrenderable and service.name=lorebay-renderer"
    );
    Ok(())
}

fn is_unrenderable_count(metric: &Metric) -> bool {
    let Some(Data::Sum(sum)) = &metric.data else {
        return false;
    };
    metric.name == "lorebay.renderer.renders"
        && sum
            .data_points
            .iter()
            .any(|point| has_string_attr(&point.attributes, "outcome", "unrenderable"))
}

fn is_unrenderable_duration(metric: &Metric) -> bool {
    let Some(Data::Histogram(histogram)) = &metric.data else {
        return false;
    };
    metric.name == "lorebay.renderer.duration"
        && metric.unit == "s"
        && histogram.data_points.iter().any(|point| {
            has_string_attr(&point.attributes, "outcome", "unrenderable")
                && point.explicit_bounds == LONG_RUNNING_BUCKETS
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
