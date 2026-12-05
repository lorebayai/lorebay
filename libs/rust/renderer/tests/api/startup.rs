use std::collections::HashMap;

use anyhow::Result;
use lorebay_config::{ConfigError, ConfigSources, load_config};
use lorebay_renderer::{SandboxConfig, SandboxRuntime, SidecarConfig, SidecarError};
use reqwest::{Client, StatusCode};
use wiremock::MockServer;

use crate::helpers::{TestSidecar, mount_engine_ready};

#[tokio::test]
async fn sidecar_refuses_invalid_sandbox_configuration() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let inside = SandboxConfig::builder()
        .runtime(SandboxRuntime::Runc)
        .compose_stack(true)
        .docker_host(engine.uri())
        .build();
    let mut outside = inside.clone();
    outside.compose_stack = false;
    let mut empty = inside.clone();
    empty.max_concurrent = 0;
    for (sandbox, expected) in [
        (outside, SidecarError::RuncOutsideComposeStack),
        (empty, SidecarError::NoSandboxes),
    ] {
        let invalid = SidecarConfig::builder().sandbox(sandbox).build();
        let error = invalid
            .check()
            .expect_err("invalid settings fail validation");
        let error_at_start = TestSidecar::with_sandbox(invalid.sandbox.clone())
            .await?
            .stop()
            .await
            .expect_err("invalid settings prevent startup");
        assert_eq!(
            error.to_string(),
            expected.to_string(),
            "validation names the startup requirement"
        );
        assert_eq!(
            error_at_start
                .downcast_ref::<SidecarError>()
                .map(ToString::to_string),
            Some(expected.to_string()),
            "serving rejects the same invalid sandbox settings"
        );
    }
    let app = TestSidecar::with_sandbox(inside).await?;
    let answer = Client::new()
        .get(app.base.join("/openapi.json")?)
        .send()
        .await?;
    assert_eq!(
        answer.status(),
        StatusCode::OK,
        "the compose stack can serve with runc"
    );
    app.stop().await
}

#[test]
fn load_config_rejects_misspelled_renderer_keys() -> Result<()> {
    let mut sources = ConfigSources::builder()
        .env_prefix("LOREBAY_RENDERER")
        .environment(
            [
                ("LOREBAY_RENDERER__LISTEN_ADDRESS", "127.0.0.1:8110"),
                ("LOREBAY_RENDERER__SANDBOX__MAX_CONCURRENT", "2"),
            ]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .into_iter()
            .collect::<HashMap<_, _>>(),
        )
        .build();
    let valid: SidecarConfig = load_config(&sources)?;
    assert_eq!(
        valid.listen_address,
        "127.0.0.1:8110".parse()?,
        "a documented top-level variable overrides its default"
    );
    assert_eq!(
        valid.sandbox.max_concurrent, 2,
        "a documented nested variable overrides its default"
    );
    for key in [
        "LOREBAY_RENDERER__LISTEN_ADRESS",
        "LOREBAY_RENDERER__SANDBOX__MAX_CONCURENT",
    ] {
        sources.environment.insert(key.to_owned(), "2".to_owned());
        assert!(
            matches!(
                load_config::<SidecarConfig>(&sources),
                Err(ConfigError::Unknown { .. })
            ),
            "misspelled variables cannot silently leave the default in force"
        );
        sources.environment.remove(key);
    }
    Ok(())
}
