use std::collections::BTreeMap;

use anyhow::Result;
use lorebay_config::{Checks, SectionSources, SectionsError, load_sections};
use lorebay_messages::Catalogs;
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
    let catalogs = Catalogs::new(&[
        &lorebay_problem::MESSAGES,
        &lorebay_http::MESSAGES,
        &lorebay_renderer::MESSAGES,
    ]);
    assert_eq!(
        catalogs.check(),
        Vec::<String>::new(),
        "the sidecar's catalogs are whole"
    );
    app.stop().await
}

#[test]
fn load_sections_rejects_misspelled_renderer_keys() -> Result<()> {
    let mut sources = SectionSources::builder()
        .env_prefix("LOREBAY_RENDERER")
        .environment(
            [
                ("LOREBAY_RENDERER__LISTEN_ADDRESS", "127.0.0.1:8110"),
                ("LOREBAY_RENDERER__SANDBOX__MAX_CONCURRENT", "2"),
            ]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
        )
        .build();
    let loaded = load_sections::<SidecarConfig>(&sources)?;
    assert!(loaded.unknown.is_empty());
    let valid = loaded.settings;
    assert_eq!(
        valid.listen_address,
        "127.0.0.1:8110".parse()?,
        "a documented top-level variable overrides its default"
    );
    assert_eq!(
        valid.sandbox.max_concurrent, 2,
        "a documented nested variable overrides its default"
    );
    for (variable, expected) in [
        ("LOREBAY_RENDERER__LISTEN_ADRESS", "listen_adress"),
        (
            "LOREBAY_RENDERER__SANDBOX__MAX_CONCURENT",
            "sandbox.max_concurent",
        ),
    ] {
        sources
            .environment
            .insert(variable.to_owned(), "2".to_owned());
        let loaded = load_sections::<SidecarConfig>(&sources)?;
        assert!(
            matches!(
                Checks::new(loaded.unknown).finish(),
                Err(SectionsError::Problems(problems))
                    if problems.iter().any(|problem| problem.key() == expected)
            ),
            "misspelled variables cannot silently leave the default in force"
        );
        sources.environment.remove(variable);
    }
    Ok(())
}
