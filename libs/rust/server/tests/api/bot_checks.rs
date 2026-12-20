use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::{BoxFuture, pending, ready};
use lorebay_auth::{BotCheck, BotCheckCapabilities, BotCheckConfig, BotCheckProvider};
use lorebay_server::Server;
use lorebay_testkit::assert_isolation_problem as problem;
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth_boundary::SESSION_DEVICE;
use crate::helpers::{Fixture, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

const BOT_CHECKS: &str = "/v1/me/bot-checks";
const ADDRESS: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 31));

struct TestVerifier;

impl BotCheck for TestVerifier {
    fn capabilities(&self) -> BotCheckCapabilities {
        BotCheckCapabilities::builder()
            .provider(Some("test".into()))
            .site_key(self.site_key().map(str::to_owned))
            .build()
    }

    fn site_key(&self) -> Option<&str> {
        Some("widget-key")
    }

    fn verify<'a>(&'a self, token: &'a str, remote: Option<IpAddr>) -> BoxFuture<'a, Result<bool>> {
        match token {
            "hang" => Box::pin(pending()),
            "accepted" => Box::pin(ready(Ok(true))),
            "forwarded" => Box::pin(ready(Ok(remote == Some(ADDRESS)))),
            _ => Box::pin(ready(Ok(false))),
        }
    }
}

#[tokio::test]
async fn password_sign_in_checks_challenge_before_other_inputs() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "bot-users.json",
        &["alice"],
    ));
    let builder = users_file_builder(fixture.config.clone()).bot_check(Arc::new(TestVerifier));
    let (serving, (_, internal, _)) = serve(builder).await;
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()?;
    let url = format!("http://{internal}/v1/me/sessions");
    let password = json!({"method":"password","login":"alice","password":"test-password","bot_check":"accepted"});
    let mut invalid =
        json!({"method":"password","login":false,"fresh_challenge":null,"extra":true});
    for token in [Value::Null, json!("refused"), json!("hang")] {
        invalid["bot_check"] = token;
        let response = client
            .post(&url)
            .header("Idempotency-Key", "invalid")
            .json(&invalid)
            .send()
            .await?;
        problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bot_check.failed",
        )
        .await?;
    }
    check_password_limit(&client, &url, password).await?;
    let hosted = client
        .post(&url)
        .header("Lorebay-Device", SESSION_DEVICE)
        .json(&json!({"method":"hosted","bot_check":"accepted"}))
        .send()
        .await?;
    problem(
        hosted,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn check_password_limit(client: &Client, url: &str, password: Value) -> Result<()> {
    let sign_in = |body: &Value| {
        client
            .post(url)
            .header("Lorebay-Device", SESSION_DEVICE)
            .json(body)
            .send()
    };
    let answer = sign_in(&password).await?;
    assert_eq!(answer.status(), StatusCode::CREATED);
    assert_eq!(
        answer.json::<Value>().await?["session"]["method"],
        "password"
    );
    let mut wrong = password.clone();
    wrong["password"] = json!("incorrect");
    for _ in 0..5 {
        problem(
            sign_in(&wrong).await?,
            StatusCode::UNAUTHORIZED,
            "sign_in.failed",
        )
        .await?;
    }
    problem(
        sign_in(&password).await?,
        StatusCode::TOO_MANY_REQUESTS,
        "sign_in.locked",
    )
    .await?;
    let mut refused = password;
    refused["bot_check"] = json!("refused");
    problem(
        sign_in(&refused).await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "bot_check.failed",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn hosted_bot_checks_verify_token_on_internal_listener() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let (serving, (public, internal, _)) =
        serve(Server::builder(fixture.config.clone()).bot_check(Arc::new(TestVerifier))).await;
    let public = public.unwrap();
    let client = Client::builder().no_proxy().build()?;
    let post = || client.post(format!("http://{internal}{BOT_CHECKS}"));
    for input in [json!({}), json!({"bot_check":"refused"})] {
        let refusal = problem(
            post().json(&input).send().await?,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bot_check.failed",
        )
        .await?;
        assert!(refusal.get("exit_code").is_none());
    }
    problem(
        post()
            .header("Idempotency-Key", "invalid")
            .json(&json!({"bot_check":"accepted"}))
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    let verified = post()
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .header("Lorebay-Client-Address", ADDRESS.to_string())
        .json(&json!({"bot_check":"forwarded"}))
        .send()
        .await?;
    assert_done(verified).await?;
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
        json!({"provider":"test","site_key":"widget-key"})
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
        configure(&mut fixture.config);
        fixture.config.release = surfaces
            .into_iter()
            .map(|surface| (surface.into(), enabled == Some(surface)))
            .collect();
        if enabled == Some("recovery") {
            fixture.config.bot_check = BotCheckConfig::builder()
                .provider(BotCheckProvider::Hcaptcha)
                .build();
        }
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
        }
        serving.abort();
        let _ = serving.await;
        fixture.close().await;
    }
    Ok(())
}

async fn assert_done(response: Response) -> Result<()> {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(response.json::<Value>().await?, json!({"outcome":"done"}));
    Ok(())
}

async fn get(client: &Client, address: SocketAddr, path: &str) -> Result<Value> {
    Ok(client
        .get(format!("http://{address}{path}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
