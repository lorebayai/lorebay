use std::net::SocketAddr;

use anyhow::Result;
use lorebay_auth::{BotCheckConfig, BotCheckProvider};
use lorebay_config::SectionsError;
use lorebay_server::{Server, ServerConfig};
use lorebay_testkit::assert_isolation_problem as problem;
use lorebay_types::Secret;
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::Fixture;
use crate::listeners::{configuration_sources, configure, serve};

const BOT_CHECKS: &str = "/v1/me/bot-checks";

#[tokio::test]
async fn hosted_bot_checks_verify_token_on_internal_listener() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bot_check = BotCheckConfig::builder()
        .provider(BotCheckProvider::Turnstile)
        .site_key(Some("widget-key".into()))
        .secret_key(Some(Secret::from("verify-key".to_owned())))
        .build();
    let (serving, (public, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let client = Client::builder().no_proxy().build()?;
    let post = || client.post(format!("http://{internal}{BOT_CHECKS}"));
    for input in [json!({}), json!({"bot_check": ""})] {
        let refusal = problem(
            post().json(&input).send().await?,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bot_check.failed",
        )
        .await?;
        assert!(refusal.get("exit_code").is_none());
    }
    let session_refusal = problem(
        client
            .post(format!("http://{internal}/v1/me/sessions"))
            .header("Idempotency-Key", "invalid")
            .json(&json!({"method":"password","login":false,"fresh_challenge":null,"extra":true}))
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "bot_check.failed",
    )
    .await?;
    assert!(session_refusal.get("exit_code").is_none());
    problem(
        post()
            .header("Idempotency-Key", "invalid")
            .json(&json!({}))
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    let refusal = problem(
        client
            .post(format!("http://{public}/api{BOT_CHECKS}"))
            .json(&json!({}))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    assert_eq!(refusal["exit_code"], 4);
    assert_discovery_and_openapi(&client, public, internal).await?;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn assert_discovery_and_openapi(
    client: &Client,
    public: SocketAddr,
    internal: SocketAddr,
) -> Result<()> {
    let discovery = get(client, public, "/api/v1/discovery").await?;
    assert_eq!(
        discovery["capabilities"]["bot_check"],
        json!({"provider":"turnstile","site_key":"widget-key"})
    );
    let internal_document = get(client, internal, "/openapi.json").await?;
    assert_eq!(
        internal_document["paths"][BOT_CHECKS]["post"]["operationId"],
        "verify_bot_check"
    );
    assert!(
        get(client, public, "/api/v1/openapi.json").await?["paths"]
            .get(BOT_CHECKS)
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn hosted_bot_checks_follow_each_release_surface() -> Result<()> {
    let client = Client::builder().no_proxy().build()?;
    let surfaces = ["sign_in", "sign_up", "recovery"];
    for enabled in surfaces.into_iter().map(Some).chain([None]) {
        let mut fixture = Fixture::new().await;
        if enabled == Some("recovery") {
            fixture.config = load_bot_check_fallback(&fixture)?;
        }
        configure(&mut fixture.config);
        fixture.config.release = surfaces
            .into_iter()
            .map(|surface| (surface.into(), enabled == Some(surface)))
            .collect();
        let (serving, (_, internal, _)) = serve(Server::builder(fixture.config.clone())).await;
        let url = format!("http://{internal}{BOT_CHECKS}");
        if enabled.is_some() {
            assert_done(client.post(&url).json(&json!({})).send().await?).await?;
            assert!(
                get(&client, internal, "/v1/discovery").await?["capabilities"]["bot_check"]
                    .is_null()
            );
        } else {
            let refusal = client
                .get(&url)
                .header("Idempotency-Key", "invalid")
                .body("{")
                .send()
                .await?;
            problem(
                refusal,
                StatusCode::NOT_IMPLEMENTED,
                "server.feature_unsupported",
            )
            .await?;
            let sign_up = client
                .post(format!("http://{internal}/v1/me/account"))
                .header("Idempotency-Key", "invalid")
                .json(&json!({}))
                .send()
                .await?;
            let refusal = problem(
                sign_up,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation.failed",
            )
            .await?;
            assert_eq!(refusal["errors"][0]["field"], "Idempotency-Key");
        }
        serving.abort();
        let _ = serving.await;
        fixture.close().await;
    }
    Ok(())
}

fn load_bot_check_fallback(fixture: &Fixture) -> Result<ServerConfig> {
    for (input, expected_key) in [
        (
            json!({"bot_check":{"unexpected":true}}),
            "bot_check.unexpected",
        ),
        (
            json!({"bot_check":{"provider":"turnstile","site_key":"widget-key","secret_key":"verify-key","verify_url":"https://127.0.0.1/siteverify"}}),
            "bot_check.verify_url",
        ),
    ] {
        let unknown = configuration_sources(fixture, input);
        assert!(matches!(
            ServerConfig::load(&unknown),
            Err(SectionsError::Problems(problems)) if problems.iter().any(|p| p.key() == expected_key)
        ));
    }
    let invalid = configuration_sources(fixture, json!({"bot_check":false}));
    Ok(ServerConfig::load(&invalid)?)
}

async fn assert_done(response: Response) -> Result<()> {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.json::<Value>().await?, json!({"outcome":"done"}));
    Ok(())
}

pub(super) async fn get(client: &Client, address: SocketAddr, path: &str) -> Result<Value> {
    Ok(client
        .get(format!("http://{address}{path}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
