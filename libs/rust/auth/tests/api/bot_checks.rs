use std::collections::HashSet;
use std::fs::{File, read_to_string, write};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use anyhow::{Result, anyhow};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use futures_util::future::{BoxFuture, pending, ready};
use lorebay_auth::{
    AccountStore, BotCheck, BotCheckCapabilities, BotCheckConfig, BotCheckProvider, Config,
    DatabaseAccounts, Identity, NewSetupLink, OrgRole, OrgTenant, ProviderSettings,
    bot_check_route, create_account_route, create_setup_link, default_bot_check, token_verifier,
};
use lorebay_config::{SectionSources, load_sections};
use lorebay_http::{ClientIp, ListenerKind, ProblemSettings, apply_problems};
use lorebay_problem::ExitCodes;
use lorebay_types::{Clock, Released, Secret, Surface};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracing::subscriber::with_default;

use super::helpers::{
    AuthHarness, auth_json, auth_router, default_bases, past_org_id, response_json, with_database,
};

#[test]
fn bot_config_disables_checks_when_settings_are_invalid() {
    let directory = tempfile::tempdir().unwrap();
    let config_file = directory.path().join("config.json");
    let log_file = directory.path().join("startup.log");
    for (settings, keys) in [
        (json!({"provider":"invalid"}), &["provider"][..]),
        (json!({"provider":"hcaptcha"}), &["site_key", "secret_key"]),
        (
            json!({"provider":"turnstile","site_key":false,"secret_key":" "}),
            &["site_key", "secret_key"],
        ),
    ] {
        write(&config_file, settings.to_string()).unwrap();
        let config: BotCheckConfig = load_sections(
            &SectionSources::builder()
                .env_prefix("LOREBAY")
                .json_file(Some(config_file.clone()))
                .build(),
        )
        .unwrap()
        .settings;
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(File::create(&log_file).unwrap())
            .finish();
        let fallback = with_default(subscriber, || {
            default_bot_check(&config, &ProviderSettings::default())
        });
        assert!(fallback.capabilities().provider.is_none());
        let log = read_to_string(&log_file).unwrap();
        for key in keys {
            assert_eq!(
                log.matches(&format!("key=bot_check.{key}")).count(),
                1,
                "operators get one diagnostic per bad setting"
            );
        }
        assert!(
            !log.contains("verify-key"),
            "startup diagnostics keep credentials private"
        );
    }
    for (provider, name) in [
        (BotCheckProvider::Turnstile, "turnstile"),
        (BotCheckProvider::Hcaptcha, "hcaptcha"),
    ] {
        let config = BotCheckConfig::builder()
            .provider(provider)
            .site_key(Some("widget-key".into()))
            .secret_key(Some(Secret::from("verify-key".to_owned())))
            .build();
        let check = default_bot_check(&config, &ProviderSettings::default());
        assert_eq!(check.capabilities().provider.as_deref(), Some(name));
        assert_eq!(check.site_key(), Some("widget-key"));
    }
    assert!(
        default_bot_check(&BotCheckConfig::default(), &ProviderSettings::default())
            .capabilities()
            .provider
            .is_none()
    );
}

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

#[tokio::test]
async fn bot_check_and_sign_up_reject_invalid_challenges() -> Result<()> {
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
                .route("/me/bot-checks", bot_check_route())
                .route("/me/account", create_account_route())
                .with_state(auth.clone()),
            ProblemSettings::builder()
                .host("Lorebay")
                .exit_codes(ExitCodes::Include)
                .build(),
        );
        check_bot_check_route(&router).await?;
        check_code_free_sign_up(&router).await?;
        check_invited_sign_up(&auth, &router, org).await
    })
    .await
}

async fn check_bot_check_route(router: &Router) -> Result<()> {
    for input in [json!({}), json!({"bot_check":"refused"})] {
        let refusal = post_bot(
            router,
            "/me/bot-checks",
            input,
            (None, Some(DEVICE)),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "bot_check.failed");
    }
    let verified = post_bot(
        router,
        "/me/bot-checks",
        json!({"bot_check":"forwarded"}),
        (None, Some(DEVICE)),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(verified, json!({"outcome":"done"}));
    Ok(())
}

async fn check_code_free_sign_up(router: &Router) -> Result<()> {
    let mut code_free = json!({
        "email": "invited@example.com", "name": "Ren Park",
        "password": "café station password", "time_zone": "Asia/Seoul",
        "username": "invited", "unexpected": true
    });
    for token in [None, Some("refused")] {
        if let Some(token) = token {
            code_free["bot_check"] = json!(token);
        }
        let refusal = post_bot(
            router,
            "/me/account",
            code_free.clone(),
            (Some("invalid"), Some(DEVICE)),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "bot_check.failed");
    }
    code_free["bot_check"] = json!("accepted");
    let malformed = post_bot(
        router,
        "/me/account",
        code_free.clone(),
        (None, Some(DEVICE)),
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(malformed["code"], "validation.malformed");
    code_free
        .as_object_mut()
        .ok_or_else(|| anyhow!("expected object"))?
        .remove("unexpected");
    let denied = post_bot(
        router,
        "/me/account",
        code_free,
        (None, Some(DEVICE)),
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(denied["code"], "sign_up.not_allowed");
    Ok(())
}

async fn check_invited_sign_up(
    auth: &lorebay_auth::AuthState,
    router: &Router,
    org: uuid::Uuid,
) -> Result<()> {
    let link = create_setup_link(
        auth,
        NewSetupLink::builder()
            .tenant_id(org)
            .role(OrgRole::Member)
            .build(),
    )
    .await?;
    for token in [None, Some("refused"), Some("unavailable")] {
        let mut body = json!({
            "code": link.code, "email": "invited@example.com", "name": "Ren Park",
            "password": "café station password", "time_zone": "Asia/Seoul", "username": "invited"
        });
        if let Some(token) = token {
            body["bot_check"] = json!(token);
        }
        let refusal = post_bot(
            router,
            "/me/account",
            body,
            (Some("invalid"), Some(DEVICE)),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "bot_check.failed");
    }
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
