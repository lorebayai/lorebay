use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::AuthState;
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    TestDatabase, auth_json, auth_request_with_headers, response_json, with_database,
};
use crate::profile_sessions::{HostedAccount, org_free_account, register_browser};
use crate::sign_in_attempts::rule_step_up_body;

/// A person with no password, signed in this second, and a Rule change they may approve.
struct Passwordless {
    account: HostedAccount,
    auth: AuthState,
    bearer: Secret<String>,
    body: Value,
    signed_in_at: u64,
}

async fn passwordless(db: &TestDatabase) -> Result<Passwordless> {
    let account = org_free_account(db).await?;
    let harness = &account.harness;
    let signed_in_at = harness.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
    harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(signed_in_at));
    let bearer = account
        .issue(signed_in_at, json!(["password"]), signed_in_at)
        .await?;
    register_browser(&harness.state, bearer.expose()).await?;
    let mut auth = harness.with_personal_step_up(&harness.state)?;
    // A window this wide would take the sign-in just made; a step-up must not.
    auth.settings.fresh_sign_in_for = Duration::from_secs(600);
    let body = rule_step_up_body(&auth, bearer.expose(), "carol").await?;
    Ok(Passwordless {
        account,
        auth,
        bearer,
        body,
        signed_in_at,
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

/// Signs in again for the challenge `refusal` carries, and answers that session's token.
async fn sign_in_again(setup: &Passwordless, refusal: &Value) -> Result<Secret<String>> {
    let challenge = refusal["challenge"]
        .as_str()
        .context("the refusal should carry a challenge")?;
    let later = setup.signed_in_at + 2;
    setup
        .account
        .harness
        .clock
        .set(UNIX_EPOCH + Duration::from_secs(later));
    let bearer = setup
        .account
        .issue(later, json!(["password"]), later)
        .await?;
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
        setup.account.guard.finish().await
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
        setup.account.guard.finish().await
    })
    .await
}
