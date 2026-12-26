use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{
    AccountInbound, AccountStore, AuthState, ClaimsConfig, Config, NewAccount, SignInMethod,
    SignUpMode,
};
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    AuthHarness, RecordingAccountStore, TestDatabase, auth_json, auth_request_with_headers,
    response_json, with_database,
};
use crate::profile_sessions::{OidcSignIn, register_browser};
use crate::sign_in_attempts::rule_step_up_body;

lorebay_testkit::identity_fixture!();

use identity_fixture::{FakeHostedStore, FakeIssuer, IssuerGuard, TestSigningKey};

/// A genuinely passwordless hosted account with a mapped provider identity and a Rule change.
struct Passwordless {
    harness: AuthHarness,
    issuer: FakeIssuer,
    guard: IssuerGuard,
    key: TestSigningKey,
    subject: String,
    auth: AuthState,
    bearer: Secret<String>,
    body: Value,
    signed_in_at: u64,
}

impl Passwordless {
    async fn issue(&self, now: u64, amr: Value, auth_time: u64) -> Result<Secret<String>> {
        self.issuer
            .issue(
                &self.key,
                &json!({
                    "iss": self.issuer.url,
                    "aud": "identity-conformance",
                    "sub": self.subject,
                    "sid": Uuid::now_v7().to_string(),
                    "iat": now,
                    "exp": now + 3600,
                    "amr": amr,
                    "auth_time": auth_time,
                    "email": "carol@example.com",
                    "email_verified": true,
                    "preferred_username": "carol",
                    "name": "Carol",
                }),
            )
            .await
    }
}

async fn start_hosted(
    db: &TestDatabase,
) -> Result<(
    AuthHarness,
    FakeIssuer,
    IssuerGuard,
    TestSigningKey,
    Arc<FakeHostedStore>,
)> {
    let mut harness = AuthHarness::new(db).await?;
    let (issuer, guard) = FakeIssuer::start().await?;
    let key = TestSigningKey::new("step-up")?;
    issuer.publish(&[&key]);
    let store = Arc::new(FakeHostedStore::new(issuer.url.clone()));
    harness.store = Arc::new(RecordingAccountStore::new(store.clone()));
    let methods: Vec<Arc<dyn SignInMethod>> = vec![Arc::new(OidcSignIn)];
    Arc::get_mut(&mut harness.parts)
        .context("harness parts already shared")?
        .insert(methods);
    let claims = ClaimsConfig::builder()
        .fresh_methods(vec!["social".to_owned()])
        .fresh_auth_time(true)
        .build();
    harness
        .configure(
            Config::builder()
                .hash_key(Secret::from("0".repeat(64)))
                .sign_up(SignUpMode::Open)
                .issuers(vec![issuer.config(claims)])
                .build(),
            harness.store.clone(),
            vec![],
        )
        .await?;
    store.bind(AccountInbound::new(harness.state.clone()))?;
    store.use_clock(harness.clock.clone());
    Ok((harness, issuer, guard, key, store))
}

async fn create_passwordless_identity(store: &FakeHostedStore) -> Result<String> {
    let account_id = store
        .create(
            None,
            NewAccount::builder()
                .username("carol")
                .email(Some("carol@example.com".to_owned()))
                .password(None)
                .build(),
        )
        .await?;
    let subject = store.subject_of(&account_id)?;
    store
        .request(
            "link_identity",
            json!({"subject": subject, "provider": "google", "address": "carol@example.com"}),
        )
        .await?;
    let ways = store.ways_to_sign_in(&account_id).await?;
    assert!(ways.password.is_none());
    assert_eq!(ways.identities.len(), 1);
    assert_eq!(ways.identities[0].provider, "google");
    Ok(subject)
}

async fn passwordless(db: &TestDatabase) -> Result<Passwordless> {
    let (harness, issuer, guard, key, store) = start_hosted(db).await?;
    let subject = create_passwordless_identity(&store).await?;
    let signed_in_at = harness.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
    harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(signed_in_at));
    let mut auth = harness.with_personal_step_up(&harness.state)?;
    // A window this wide would take the sign-in just made; a step-up must not.
    auth.settings.fresh_sign_in_for = Duration::from_secs(600);
    let setup = Passwordless {
        harness,
        issuer,
        guard,
        key,
        subject,
        auth,
        bearer: Secret::from(String::new()),
        body: Value::Null,
        signed_in_at,
    };
    let bearer = setup
        .issue(signed_in_at, json!(["social"]), signed_in_at)
        .await?;
    register_browser(&setup.harness.state, bearer.expose()).await?;
    let body = rule_step_up_body(&setup.auth, bearer.expose(), "carol").await?;
    Ok(Passwordless {
        bearer,
        body,
        ..setup
    })
}

async fn step_up(
    setup: &Passwordless,
    bearer: &Secret<String>,
    key: Uuid,
    status: StatusCode,
) -> Result<Value> {
    let key = key.to_string();
    let response = auth_request_with_headers(
        &setup.auth,
        (Method::POST, "/namespaces/carol/step-ups"),
        setup.body.clone(),
        Some(bearer.expose()),
        &[("idempotency-key", &key)],
    )
    .await?;
    response_json(response, status).await
}

async fn sign_in_again(setup: &Passwordless, refusal: &Value) -> Result<Secret<String>> {
    let challenge = refusal["challenge"]
        .as_str()
        .context("the refusal should carry a challenge")?;
    let later = setup.signed_in_at + 2;
    setup
        .harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(later));
    let bearer = setup.issue(later, json!(["social"]), later).await?;
    auth_json(
        &setup.auth,
        (Method::POST, "/me/sessions"),
        json!({"method": "hosted", "fresh_challenge": challenge}),
        Some(bearer.expose()),
        StatusCode::CREATED,
    )
    .await?;
    Ok(bearer)
}

#[tokio::test]
async fn create_step_up_takes_new_sign_in_when_account_has_no_password() -> Result<()> {
    with_database(async |db| {
        let setup = passwordless(db).await?;
        let key = Uuid::now_v7();
        let refusal = step_up(&setup, &setup.bearer, key, StatusCode::FORBIDDEN).await?;
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");

        let bearer = sign_in_again(&setup, &refusal).await?;

        step_up(&setup, &bearer, key, StatusCode::CREATED).await?;
        setup.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_step_up_asks_for_another_sign_in_when_key_is_new() -> Result<()> {
    with_database(async |db| {
        let setup = passwordless(db).await?;
        let key = Uuid::now_v7();
        let refusal = step_up(&setup, &setup.bearer, key, StatusCode::FORBIDDEN).await?;
        let bearer = sign_in_again(&setup, &refusal).await?;
        step_up(&setup, &bearer, key, StatusCode::CREATED).await?;

        let again = step_up(&setup, &bearer, Uuid::now_v7(), StatusCode::FORBIDDEN).await?;

        assert_eq!(again["code"], "session.fresh_sign_in_required");
        setup.guard.finish().await
    })
    .await
}
