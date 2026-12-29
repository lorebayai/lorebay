use anyhow::Result;
use lorebay_config::SizeText;
use lorebay_renderer::{
    LimitsConfig, REASON_SOURCE_TOO_LARGE, RenditionKind, SandboxConfig, SidecarConfig,
};
use reqwest::Client;
use wiremock::MockServer;

use crate::helpers::{
    TestSidecar, assert_unrenderable, mount_engine_ready, pdf_request, post_render,
};

#[tokio::test]
async fn render_refuses_source_over_its_limit_before_any_sandbox() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let source = MockServer::start().await;
    let config = SidecarConfig::builder()
        .sandbox(SandboxConfig::builder().docker_host(engine.uri()).build())
        .limits(
            LimitsConfig::builder()
                .largest_source(SizeText::from("1MB"))
                .build(),
        )
        .build();
    let app = TestSidecar::configured(config).await?;
    let request = pdf_request(&source, 1_000_001, RenditionKind::Still, 1024)?;
    let response = post_render(&Client::new(), &app.base, &request).await?;
    // The engine would refuse a create and the source a read, so only the size check can answer this.
    assert_unrenderable(response, REASON_SOURCE_TOO_LARGE).await?;
    app.stop().await
}
