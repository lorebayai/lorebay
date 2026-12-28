use std::collections::BTreeMap;

use anyhow::{Result, bail};
use lorebay_config::{Checks, Problem, SectionSources, SectionsError, load_sections};
use lorebay_messages::Catalogs;
use lorebay_renderer::{SandboxConfig, SandboxRuntime, SidecarConfig};
use reqwest::{Client, StatusCode};
use wiremock::MockServer;

use crate::helpers::{TestSidecar, image_output, mount_engine_ready};

#[tokio::test]
async fn renderer_image_contains_third_party_notices() -> Result<()> {
    image_output(
        "test -s /usr/share/doc/pdfium/LICENSE && test -s /usr/share/doc/pdfium/licenses/abseil.txt && grep -q 'axum' /usr/share/doc/lorebay-renderer/THIRD-PARTY-NOTICES.txt",
        b"",
    )
    .await?;
    Ok(())
}

#[test]
fn sidecar_config_refuses_every_wrong_key_at_once() -> Result<()> {
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY_RENDERER")
        .environment(
            [
                ("LOREBAY_RENDERER__SANDBOX__RUNTIME", "runc"),
                ("LOREBAY_RENDERER__LIMITS__PAGE_TIME", "40s"),
                ("LOREBAY_RENDERER__LIMITS__PAGE_TIMES", "15s"),
            ]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
        )
        .build();
    let loaded = load_sections::<SidecarConfig>(&sources)?;
    let mut checks = Checks::new(loaded.unknown);
    loaded.settings.check(&mut checks.root());
    let Err(SectionsError::Problems(problems)) = checks.finish() else {
        bail!("wrong keys refuse the start");
    };
    assert_eq!(
        problems.iter().map(Problem::key).collect::<Vec<_>>(),
        ["sandbox.runtime", "limits.page_time", "limits.page_times"],
        "one refusal names every wrong key"
    );
    Ok(())
}

#[tokio::test]
async fn sidecar_serves_with_runc_in_compose_stack() -> Result<()> {
    let engine = MockServer::start().await;
    mount_engine_ready(&engine).await;
    let inside = SandboxConfig::builder()
        .runtime(SandboxRuntime::Runc)
        .compose_stack(true)
        .docker_host(engine.uri())
        .build();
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
        valid.sandbox.max_concurrent,
        Some(2),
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
