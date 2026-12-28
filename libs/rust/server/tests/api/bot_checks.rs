use std::net::SocketAddr;

use anyhow::Result;
use lorebay_auth::{BotCheckConfig, BotCheckProvider};
use lorebay_server::Server;
use lorebay_testkit::assert_isolation_problem as problem;
use lorebay_types::Secret;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

use crate::helpers::Fixture;
use crate::listeners::{configure, serve};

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

pub(super) async fn get(client: &Client, address: SocketAddr, path: &str) -> Result<Value> {
    Ok(client
        .get(format!("http://{address}{path}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
