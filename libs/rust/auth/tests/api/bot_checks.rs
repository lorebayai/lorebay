use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use anyhow::{Result, anyhow};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use futures_util::future::{BoxFuture, pending, ready};
use lorebay_auth::{BotCheck, BotCheckCapabilities};
use lorebay_http::{ClientIp, ListenerKind};
use lorebay_types::Clock;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    AuthHarness, auth_json, auth_router, past_org_id, response_json, with_database,
};

const DEVICE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
const FORWARDED: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 31));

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
            "forwarded" => Box::pin(ready(Ok(remote == Some(FORWARDED)))),
            "unavailable" => Box::pin(ready(Err(anyhow!("test verifier unavailable")))),
            _ => Box::pin(ready(Ok(false))),
        }
    }
}

#[tokio::test]
async fn password_sign_in_checks_challenge_before_lockout() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, mut parts) = harness.apply_org(org, "team", &["alice"]).await?;
        let path = (Method::POST, "/me/sessions");
        let password = json!({"method":"password","login":"alice","password":"test-password"});
        for token in [json!("accepted"), json!(null)] {
            let mut input = password.clone();
            input["bot_check"] = token;
            input["z_extra"] = json!(true);
            let refusal = auth_json(
                &auth,
                path.clone(),
                input,
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refusal["code"], "validation.failed");
            assert_eq!(refusal["errors"][0]["field"], "bot_check");
        }

        parts.insert::<Arc<dyn BotCheck>>(Arc::new(TestVerifier));
        let auth = lorebay_auth::state(&parts)?;
        harness.clock.set(harness.clock.now());
        check_session_challenges(&auth, &password).await
    })
    .await
}

async fn check_session_challenges(auth: &lorebay_auth::AuthState, password: &Value) -> Result<()> {
    let router = auth_router(auth);
    let path = (Method::POST, "/me/sessions");
    let invalid = json!({"method":"password","login":false,"fresh_challenge":null,"extra":true});
    for token in [
        None,
        Some(Value::Null),
        Some(json!("refused")),
        Some(json!("hang")),
    ] {
        let mut input = invalid.clone();
        if let Some(token) = token {
            input["bot_check"] = token;
        }
        let refusal = post_bot(
            &router,
            "/me/sessions",
            input,
            (Some("invalid"), None),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "bot_check.failed");
    }
    let hosted = post_bot(
        &router,
        "/me/sessions",
        json!({"method":"hosted","bot_check":"accepted"}),
        (None, Some(DEVICE)),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(hosted["code"], "validation.failed");
    assert_eq!(hosted["errors"][0]["field"], "bot_check");

    let sign_in = |body, status| auth_json(auth, path.clone(), body, None, status);
    let mut valid = password.clone();
    valid["bot_check"] = json!("accepted");
    sign_in(valid.clone(), StatusCode::CREATED).await?;
    let mut wrong = valid.clone();
    wrong["password"] = json!("incorrect");
    for _ in 0..5 {
        let refusal = sign_in(wrong.clone(), StatusCode::UNAUTHORIZED).await?;
        assert_eq!(refusal["code"], "sign_in.failed");
    }
    let locked = sign_in(valid.clone(), StatusCode::TOO_MANY_REQUESTS).await?;
    assert_eq!(locked["code"], "sign_in.locked");
    valid["bot_check"] = json!("refused");
    let refusal = sign_in(valid, StatusCode::UNPROCESSABLE_ENTITY).await?;
    assert_eq!(refusal["code"], "bot_check.failed");
    Ok(())
}

async fn post_bot(
    router: &Router,
    path: &str,
    body: Value,
    (key, device): (Option<&str>, Option<&str>),
    expected: StatusCode,
) -> Result<Value> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(path)
        .extension(ListenerKind::Internal)
        .extension(ClientIp(FORWARDED))
        .header("content-type", "application/json");
    if let Some(device) = device {
        builder = builder.header("lorebay-device", device);
    }
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    let request = builder.body(Body::from(body.to_string()))?;
    response_json(router.clone().oneshot(request).await?, expected).await
}
