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
use crate::tokens::token_caller;

lorebay_testkit::identity_fixture!();

use identity_fixture::{FakeHostedStore, FakeIssuer, IssuerGuard, TestSigningKey};

struct HostedStepUp {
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

impl HostedStepUp {
    async fn issue(&self, now: u64, amr: Value, auth_time: Option<u64>) -> Result<Secret<String>> {
        let mut claims = json!({
            "iss": self.issuer.url,
            "aud": "identity-conformance",
            "sub": self.subject,
            "sid": Uuid::now_v7().to_string(),
            "iat": now,
            "exp": now + 3600,
            "amr": amr,
            "email": "carol@example.com",
            "email_verified": true,
            "preferred_username": "carol",
            "name": "Carol",
        });
        if let Some(auth_time) = auth_time {
            claims["auth_time"] = json!(auth_time);
        }
        self.issuer.issue(&self.key, &claims).await
    }
}

fn string_claims() -> ClaimsConfig {
    ClaimsConfig::builder()
        .fresh_methods(vec!["social".to_owned()])
        .fresh_auth_time(true)
        .build()
}

fn timed_amr(at: u64) -> Value {
    json!([{"method": "social", "timestamp": at}])
}

async fn start_hosted(
    db: &TestDatabase,
    claims: ClaimsConfig,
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

async fn create_hosted_identity(store: &FakeHostedStore, password: Option<&str>) -> Result<String> {
    let account_id = store
        .create(
            None,
            NewAccount::builder()
                .username("carol")
                .email(Some("carol@example.com".to_owned()))
                .password(password.map(|value| Secret::from(value.to_owned())))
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
    assert_eq!(ways.password.is_some(), password.is_some());
    assert_eq!(ways.identities.len(), 1);
    assert_eq!(ways.identities[0].provider, "google");
    Ok(subject)
}

async fn hosted_step_up(db: &TestDatabase, password: Option<&str>) -> Result<HostedStepUp> {
    let (harness, issuer, guard, key, store) = start_hosted(db, string_claims()).await?;
    let subject = create_hosted_identity(&store, password).await?;
    let signed_in_at = harness.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
    harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(signed_in_at));
    let auth = harness.with_personal_step_up(&harness.state)?;
    let setup = HostedStepUp {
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
        .issue(signed_in_at, json!(["social"]), Some(signed_in_at))
        .await?;
    register_browser(&setup.harness.state, bearer.expose()).await?;
    let body = rule_step_up_body(&setup.auth, bearer.expose(), "carol").await?;
    Ok(HostedStepUp {
        bearer,
        body,
        ..setup
    })
}

async fn step_up(
    setup: &HostedStepUp,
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

async fn sign_in_again(
    setup: &HostedStepUp,
    refusal: &Value,
    amr: Value,
    auth_time: Option<u64>,
) -> Result<Secret<String>> {
    let challenge = refusal["challenge"]
        .as_str()
        .context("the refusal should carry a challenge")?;
    let later = setup.signed_in_at + 2;
    setup
        .harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(later));
    let bearer = setup.issue(later, amr, auth_time).await?;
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
        let mut setup = hosted_step_up(db, None).await?;
        setup.auth.settings.fresh_sign_in_for = Duration::ZERO;
        let key = Uuid::now_v7();
        let refusal = step_up(&setup, &setup.bearer, key, StatusCode::FORBIDDEN).await?;
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");

        let bearer = sign_in_again(
            &setup,
            &refusal,
            json!(["social"]),
            Some(setup.signed_in_at + 2),
        )
        .await?;

        step_up(&setup, &bearer, key, StatusCode::CREATED).await?;
        setup.guard.finish().await
    })
    .await
}

async fn with_step_up_surface(setup: &mut HostedStepUp) -> Result<()> {
    use std::collections::HashSet;
    let surfaces = HashSet::from([
        lorebay_core::SHORT_LINKS_SURFACE,
        lorebay_core::PERSONAL_SPACES_SURFACE,
        lorebay_core::STEP_UP_SURFACE,
        lorebay_types::Surface("account_deletion"),
        lorebay_types::Surface("appearance"),
        lorebay_types::Surface("profile"),
        lorebay_types::Surface("recovery"),
        lorebay_types::Surface("single_key_shortcuts"),
        lorebay_types::Surface("social_sign_in"),
    ]);
    let released = setup.harness.with_released(
        &setup.auth,
        lorebay_types::Released::builder()
            .surfaces(surfaces)
            .build(),
    )?;
    setup.auth = setup.harness.with_step_up(&released)?;
    Ok(())
}

async fn request_link_token(setup: &HostedStepUp) -> Result<String> {
    let caller = token_caller(&setup.auth, setup.bearer.expose(), "carol").await?;
    let request_id = setup.body["request"]
        .as_str()
        .context("step-up request id")?;
    let (request, _) =
        lorebay_core::read_person_request_by_id(&setup.auth.library, &caller, request_id).await?;
    Ok(request
        .details
        .short_link
        .as_deref()
        .context("short link")?
        .rsplit('/')
        .next()
        .context("link token")?
        .to_owned())
}

#[tokio::test]
async fn create_step_up_takes_hosted_request_link_once_for_account_without_password() -> Result<()>
{
    with_database(async |db| {
        let mut setup = hosted_step_up(db, None).await?;
        with_step_up_surface(&mut setup).await?;
        setup.auth.settings.fresh_sign_in_for = Duration::ZERO;
        let link_token = request_link_token(&setup).await?;
        let later = setup.signed_in_at + 2;
        setup
            .harness
            .clock
            .set(UNIX_EPOCH + Duration::from_secs(later));
        let bearer = setup.issue(later, json!(["social"]), Some(later)).await?;
        auth_json(
            &setup.auth,
            (Method::POST, "/me/sessions"),
            json!({"method": "hosted", "request_link": link_token}),
            Some(bearer.expose()),
            StatusCode::CREATED,
        )
        .await?;

        step_up(&setup, &bearer, Uuid::now_v7(), StatusCode::CREATED).await?;

        let again = step_up(&setup, &bearer, Uuid::now_v7(), StatusCode::FORBIDDEN).await?;
        assert_eq!(again["code"], "session.fresh_sign_in_required");
        assert!(again["challenge"].as_str().is_some());
        setup.guard.finish().await
    })
    .await
}

async fn check_unqualified_hosted_request_link(
    setup: &HostedStepUp,
    link_token: &str,
    (label, amr, auth_time, offset): (&str, Value, Option<u64>, u64),
) -> Result<()> {
    let later = setup.signed_in_at + 2 + offset;
    setup
        .harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(later));
    let bearer = setup.issue(later, amr, auth_time).await?;
    auth_json(
        &setup.auth,
        (Method::POST, "/me/sessions"),
        json!({"method": "hosted", "request_link": link_token}),
        Some(bearer.expose()),
        StatusCode::CREATED,
    )
    .await?;
    let refusal = step_up(setup, &bearer, Uuid::now_v7(), StatusCode::FORBIDDEN).await?;
    assert_eq!(
        refusal["code"], "session.fresh_sign_in_required",
        "{label}: {refusal}"
    );
    assert!(refusal["challenge"].as_str().is_some(), "{label}");
    Ok(())
}

#[tokio::test]
async fn create_step_up_refuses_unqualified_or_recovery_hosted_request_link() -> Result<()> {
    with_database(async |db| {
        let mut setup = hosted_step_up(db, None).await?;
        with_step_up_surface(&mut setup).await?;
        setup.auth.settings.fresh_sign_in_for = Duration::ZERO;
        let link_token = request_link_token(&setup).await?;
        let cases = [
            ("missing_auth_time", timed_amr(setup.signed_in_at + 2), None),
            (
                "unlisted_method",
                json!(["otp"]),
                Some(setup.signed_in_at + 2),
            ),
        ];
        for (offset, (label, amr, auth_time)) in cases.into_iter().enumerate() {
            check_unqualified_hosted_request_link(
                &setup,
                &link_token,
                (label, amr, auth_time, offset as u64),
            )
            .await?;
        }
        let later = setup.signed_in_at + 4;
        setup
            .harness
            .clock
            .set(UNIX_EPOCH + Duration::from_secs(later));
        let bearer = setup.issue(later, json!(["social"]), Some(later)).await?;
        let expiry =
            chrono::DateTime::<chrono::Utc>::from(UNIX_EPOCH + Duration::from_secs(later + 300))
                .to_rfc3339();
        let refusal = auth_json(
            &setup.auth,
            (Method::POST, "/me/sessions"),
            json!({
                "method": "hosted",
                "recovery_expires_at": expiry,
                "request_link": link_token,
            }),
            Some(bearer.expose()),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "validation.failed");
        assert_eq!(refusal["errors"][0]["field"], "request_link");
        setup.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_step_up_asks_again_when_token_has_no_auth_time() -> Result<()> {
    with_database(async |db| {
        let mut setup = hosted_step_up(db, None).await?;
        setup.auth.settings.fresh_sign_in_for = Duration::ZERO;
        let key = Uuid::now_v7();
        let refusal = step_up(&setup, &setup.bearer, key, StatusCode::FORBIDDEN).await?;

        let bearer =
            sign_in_again(&setup, &refusal, timed_amr(setup.signed_in_at + 2), None).await?;

        let again = step_up(&setup, &bearer, key, StatusCode::FORBIDDEN).await?;
        assert_eq!(again["code"], "session.fresh_sign_in_required");
        setup.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_step_up_accepts_vouched_hosted_sign_in() -> Result<()> {
    for password in [None, Some("test-password")] {
        with_database(async |db| {
            let setup = hosted_step_up(db, password).await?;
            step_up(&setup, &setup.bearer, Uuid::now_v7(), StatusCode::CREATED).await?;
            setup.guard.finish().await
        })
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn create_step_up_refuses_hosted_session_without_vouched_time() -> Result<()> {
    with_database(async |db| {
        let setup = hosted_step_up(db, None).await?;
        let amr = json!([{"method":"otp", "timestamp": setup.signed_in_at}]);
        let bearer = setup.issue(setup.signed_in_at, amr, None).await?;
        register_browser(&setup.auth, bearer.expose()).await?;
        let refusal = step_up(&setup, &bearer, Uuid::now_v7(), StatusCode::FORBIDDEN).await?;
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");
        assert!(refusal.get("challenge").is_none());
        setup.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn create_step_up_does_not_extend_hosted_proof() -> Result<()> {
    with_database(async |db| {
        let mut setup = hosted_step_up(db, None).await?;
        setup.auth.settings.fresh_sign_in_for = Duration::from_secs(60);
        let at = |seconds| UNIX_EPOCH + Duration::from_secs(setup.signed_in_at + seconds);
        setup.harness.clock.set(at(30));
        step_up(&setup, &setup.bearer, Uuid::now_v7(), StatusCode::CREATED).await?;
        setup.harness.clock.set(at(61));
        let refusal = step_up(&setup, &setup.bearer, Uuid::now_v7(), StatusCode::FORBIDDEN).await?;
        assert_eq!(refusal["code"], "session.fresh_sign_in_required");
        setup.guard.finish().await
    })
    .await
}

#[tokio::test]
async fn restore_release_refuses_hosted_session_for_missing_account() -> Result<()> {
    use chrono::Utc;
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    with_database(async |db| {
        let (harness, issuer, guard, key, _store) = start_hosted(db, string_claims()).await?;
        let subject = Uuid::now_v7().to_string();
        let now = harness.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
        harness.clock.set(UNIX_EPOCH + Duration::from_secs(now));
        let released = chrono::DateTime::<Utc>::from(harness.clock.now()).fixed_offset();
        db.database
            .write(async |tx| {
                tx.execute(
                    Query::update()
                        .table(Alias::new("restore_state"))
                        .value(Alias::new("released_at"), released),
                )
                .await
            })
            .await?;
        let claims = json!({
            "iss": issuer.url,
            "aud": "identity-conformance",
            "sub": subject,
            "sid": Uuid::now_v7().to_string(),
            "iat": now,
            "exp": now + 3600,
            "amr": ["social"],
            "auth_time": now,
            "email": "carol@example.com",
            "email_verified": true,
            "preferred_username": "carol",
            "name": "Carol",
        });
        let bearer = key.sign(&claims)?;
        let body = auth_json(
            &harness.state,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted"}),
            Some(bearer.expose()),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(body["code"], "session.ended");
        let accounts = db
            .database
            .connection()
            .query_all(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("account")),
            )
            .await?;
        assert!(accounts.is_empty());
        guard.finish().await
    })
    .await
}

#[tokio::test]
async fn restore_release_deletes_many_account_links() -> Result<()> {
    use chrono::Utc;
    use lorebay_auth::release_credentials;
    use lorebay_storage::check_restore;
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    with_database(async |db| {
        let now = Utc::now().fixed_offset();
        let hold_id = check_restore(&db.database, None, Some(Uuid::now_v7()))
            .await?
            .context("missing hold")?;
        seed_account_links(db, now, 1_050).await?;
        release_credentials(&db.database, hold_id, now.into(), 1_000).await?;
        let left = db
            .database
            .connection()
            .query_all(
                Query::select()
                    .column(Alias::new("account_id"))
                    .from(Alias::new("account_link")),
            )
            .await?;
        assert!(left.is_empty());
        Ok(())
    })
    .await
}

async fn seed_account_links(
    db: &TestDatabase,
    now: chrono::DateTime<chrono::FixedOffset>,
    count: usize,
) -> Result<()> {
    use chrono::TimeDelta;
    let expires = now + TimeDelta::hours(1);
    let indices: Vec<usize> = (0..count).collect();
    for chunk in indices.chunks(100) {
        db.database
            .write(async |tx| -> Result<(), sea_orm::DbErr> {
                for &index in chunk {
                    insert_one_account_link(tx, now, expires, index).await?;
                }
                Ok(())
            })
            .await?;
    }
    Ok(())
}

async fn insert_one_account_link(
    tx: &sea_orm::DatabaseTransaction,
    now: chrono::DateTime<chrono::FixedOffset>,
    expires: chrono::DateTime<chrono::FixedOffset>,
    index: usize,
) -> Result<(), sea_orm::DbErr> {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    let (account, tenant) = (Uuid::now_v7(), Uuid::now_v7());
    insert_tenant_and_account(tx, (tenant, account), now, index).await?;
    tx.execute(
        Query::insert()
            .into_table(Alias::new("account_link"))
            .columns(
                [
                    "account_id",
                    "purpose",
                    "code_hash",
                    "expires_at",
                    "created_at",
                    "updated_at",
                ]
                .map(Alias::new),
            )
            .values_panic([
                account.into(),
                "recovery".into(),
                format!("code-{index}").into(),
                expires.into(),
                now.into(),
                now.into(),
            ]),
    )
    .await?;
    Ok(())
}

async fn insert_tenant_and_account(
    tx: &sea_orm::DatabaseTransaction,
    (tenant, account): (Uuid, Uuid),
    now: chrono::DateTime<chrono::FixedOffset>,
    index: usize,
) -> Result<(), sea_orm::DbErr> {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Query};
    tx.execute(
        Query::insert()
            .into_table(Alias::new("space_tenant"))
            .columns(["id", "name", "slug", "created_at"].map(Alias::new))
            .values_panic([
                tenant.into(),
                format!("T{index}").into(),
                format!("t-{index}").into(),
                now.into(),
            ]),
    )
    .await?;
    tx.execute(
        Query::insert()
            .into_table(Alias::new("account"))
            .columns(
                [
                    "id",
                    "namespace_tenant_id",
                    "name",
                    "time_zone",
                    "signed_in_before",
                    "display_revision",
                    "created_at",
                    "updated_at",
                ]
                .map(Alias::new),
            )
            .values_panic([
                account.into(),
                tenant.into(),
                "U".into(),
                "UTC".into(),
                true.into(),
                0_i64.into(),
                now.into(),
                now.into(),
            ]),
    )
    .await?;
    Ok(())
}
