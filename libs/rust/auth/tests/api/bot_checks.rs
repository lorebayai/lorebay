use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use anyhow::{Result, anyhow};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use futures_util::future::{BoxFuture, pending, ready};
use lorebay_auth::{
    AccountStore, BotCheck, BotCheckCapabilities, Config, DatabaseAccounts, Identity, NewSetupLink,
    OrgRole, OrgTenant, create_account_route, create_setup_link, token_verifier,
};
use lorebay_http::{ClientIp, ListenerKind, ProblemSettings, apply_problems};
use lorebay_problem::ExitCodes;
use lorebay_types::{Clock, Released, Surface};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    AuthHarness, auth_json, auth_router, default_bases, past_org_id, response_json, with_database,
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

#[tokio::test]
async fn invited_sign_up_rejects_refused_bot_check_before_account_creation() -> Result<()> {
    with_database(async |db| {
        let org = past_org_id(2);
        let bases = default_bases()?;
        let harness = AuthHarness::open_with(db, None, bases.clone(), None, Some(org)).await?;
        harness.create_org(org, "db-team").await?;
        let released_state = harness.with_released(
            &harness.state,
            Released::builder()
                .surfaces(HashSet::from([Surface("sign_in"), Surface("sign_up")]))
                .build(),
        )?;
        let mut parts = Arc::into_inner(harness.parts).expect("unique harness parts");
        parts.insert(released_state.library.settings().released.clone());
        parts.insert(released_state.library);
        let accounts = Arc::new(DatabaseAccounts::default());
        parts.insert::<Arc<DatabaseAccounts>>(accounts.clone());
        parts.insert::<Arc<dyn AccountStore>>(accounts);
        let config = parts.get::<Config>().expect("auth config");
        let org_tenant = parts.get::<OrgTenant>().expect("org tenant");
        let identity =
            Arc::new(Identity::new(&config, bases.api.as_str(), &parts, org_tenant).await?);
        parts.insert(identity);
        parts.insert(token_verifier(&parts)?);
        parts.insert::<Arc<dyn BotCheck>>(Arc::new(TestVerifier));
        let auth = lorebay_auth::state(&parts)?;
        let router = apply_problems(
            Router::new()
                .route("/me/account", create_account_route())
                .with_state(auth.clone()),
            ProblemSettings::builder()
                .host("Lorebay")
                .exit_codes(ExitCodes::Include)
                .build(),
        );
        let link = create_setup_link(
            &auth,
            NewSetupLink::builder()
                .tenant_id(org)
                .role(OrgRole::Member)
                .build(),
        )
        .await?;
        let body = json!({
            "code": link.code, "email": "invited@example.com", "name": "Ren Park",
            "password": "café station password", "time_zone": "Asia/Seoul",
            "username": "invited", "bot_check": "refused",
        });
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let refusal = post_bot(
            &router,
            "/me/account",
            body,
            (Some("invalid"), Some(DEVICE)),
            status,
        )
        .await?;
        assert_eq!(refusal["code"], "bot_check.failed");
        Ok(())
    })
    .await
}
