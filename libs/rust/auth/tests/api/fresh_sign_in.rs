use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use axum::http::{Method, StatusCode};
use lorebay_auth::{AuthState, FreshCaller, FreshClaim, FreshWrite, PersonAccount};
use lorebay_core::FreshAction;
use lorebay_http::{IdempotencyKey, RecordedOutcome, RouteCall};
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_json, create_browser_session, past_org_id, token, with_database,
};
use super::profile_sessions::org_free_account;

#[tokio::test]
async fn claim_fresh_write_runs_refused_action_once_when_window_is_zero() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, _) = harness.apply_org(org, "team", &["alice"]).await?;
        let auth = &auth;
        let now = harness.clock.now();
        harness.clock.set(now);
        assert!(auth.config.fresh_sign_in_for.is_zero());
        let first = create_browser_session(auth, "alice").await?;
        let first = browser(auth, token(&first)?).await?;
        let write = fresh_write()?;
        let challenge = refused(auth, &first, &write).await?;
        assert!(
            challenge != refused(auth, &first, &write).await?,
            "Refusals made during the same second each supply a challenge."
        );

        for invalid in [Value::Null, json!(7), json!(""), json!("a".repeat(2049))] {
            let refusal = password_session(auth, invalid, StatusCode::UNPROCESSABLE_ENTITY).await?;
            assert_eq!(refusal["code"], "validation.failed");
            assert_eq!(refusal["errors"][0]["field"], "fresh_challenge");
        }

        let mut changed = challenge.clone();
        let last = changed.pop().context("missing challenge MAC")?;
        changed.push(if last == 'a' { 'b' } else { 'a' });
        let unbound = password_browser(auth, &changed).await?;
        refused(auth, &unbound, &write).await?;

        let bound = password_browser(auth, &challenge).await?;
        let duplicate = password_browser(auth, &challenge).await?;
        refused(auth, &duplicate, &write).await?;
        let outcome = run(auth, &bound, &write).await?;
        assert_recorded(auth, &bound, &write, &outcome).await?;
        assert!(
            challenge != refused(auth, &bound, &fresh_write()?).await?,
            "The session's proof covers only the action it was given for."
        );

        let lapse_write = fresh_write()?;
        let lapses = refused(auth, &first, &lapse_write).await?;
        let lapsed = password_browser(auth, &lapses).await?;
        harness.clock.set(now + Duration::from_secs(601));
        assert!(
            lapses != refused(auth, &lapsed, &lapse_write).await?,
            "A first execution after the challenge expires asks for a new sign-in."
        );
        assert_recorded(auth, &first, &write, &outcome).await?;
        Ok(())
    })
    .await?;
    with_database(hosted_binding).await
}

async fn hosted_binding(db: &TestDatabase) -> Result<()> {
    let account = org_free_account(db).await?;
    let harness = &account.harness;
    let auth = &harness.state;
    let before = harness.clock.now().duration_since(UNIX_EPOCH)?.as_secs();
    harness.clock.set(UNIX_EPOCH + Duration::from_secs(before));
    let first = account.issue(before, json!(["password"]), before).await?;
    hosted_session(auth, &first, None, StatusCode::CREATED).await?;
    let first_browser = browser(auth, first.expose()).await?;
    let write = fresh_write()?;
    let challenge = refused(auth, &first_browser, &write).await?;

    let after = before + 2;
    harness.clock.set(UNIX_EPOCH + Duration::from_secs(after));
    for auth_time in [before - 1, after + 30] {
        let amr = json!([{"method":"password", "timestamp":after}]);
        let proof = account.issue(after, amr, auth_time).await?;
        hosted_session(auth, &proof, Some(&challenge), StatusCode::CREATED).await?;
        let unbound = browser(auth, proof.expose()).await?;
        refused(auth, &unbound, &write).await?;
    }
    hosted_session(auth, &first, Some(&challenge), StatusCode::OK).await?;
    refused(auth, &first_browser, &write).await?;
    let proof = account.issue(after, json!(["password"]), after).await?;
    hosted_session(auth, &proof, Some(&challenge), StatusCode::CREATED).await?;
    let bound = browser(auth, proof.expose()).await?;
    run(auth, &bound, &write).await?;
    account.guard.finish().await
}

fn fresh_write() -> Result<FreshWrite<'static>> {
    Ok(FreshWrite {
        key: IdempotencyKey::parse(&Uuid::now_v7().to_string()).context("valid UUIDv7 key")?,
        call: RouteCall::builder()
            .method("POST")
            .route("/v1/example")
            .build(),
        request: Some(json!({"label":"Team access"})),
        action: FreshAction {
            operation: "add_example",
            label: "adding {target}",
            target: "Team access",
        },
    })
}

async fn password_session(auth: &AuthState, challenge: Value, status: StatusCode) -> Result<Value> {
    auth_json(
        auth,
        (Method::POST, "/me/sessions"),
        json!({"method":"password", "login":"alice", "password":"test-password", "fresh_challenge":challenge}),
        None,
        status,
    )
    .await
}

async fn password_browser(auth: &AuthState, challenge: &str) -> Result<FreshCaller> {
    let session = password_session(auth, json!(challenge), StatusCode::CREATED).await?;
    browser(auth, token(&session)?).await
}

async fn hosted_session(
    auth: &AuthState,
    proof: &Secret<String>,
    challenge: Option<&str>,
    status: StatusCode,
) -> Result<()> {
    let mut body = json!({"method":"hosted"});
    if let Some(challenge) = challenge {
        body["fresh_challenge"] = json!(challenge);
    }
    auth_json(
        auth,
        (Method::POST, "/me/sessions"),
        body,
        Some(proof.expose()),
        status,
    )
    .await?;
    Ok(())
}

async fn browser(auth: &AuthState, token: &str) -> Result<FreshCaller> {
    let verified = auth
        .token_verifier
        .verify(&Secret::from(token.to_owned()))
        .await?
        .context("browser sign-in should verify")?;
    Ok(FreshCaller::from(&PersonAccount {
        account_id: verified.account.parse()?,
        session_id: verified.session.parse()?,
        cli_tenant_id: None,
    }))
}

async fn refused(
    auth: &AuthState,
    browser: &FreshCaller,
    write: &FreshWrite<'_>,
) -> Result<String> {
    let result = auth.claim_fresh_write(browser, write).await;
    let refusal = result
        .err()
        .context("the browser has no current proof for this action")?
        .into_problem();
    assert_eq!(refusal.code.status, 403);
    assert_eq!(refusal.code.code, "session.fresh_sign_in_required");
    let challenge = serde_json::to_value(refusal.challenge)?;
    Ok(challenge
        .as_str()
        .context("the refusal should carry a challenge")?
        .to_owned())
}

async fn run(
    auth: &AuthState,
    browser: &FreshCaller,
    write: &FreshWrite<'_>,
) -> Result<RecordedOutcome> {
    let FreshClaim::Run(transaction, run) = auth
        .claim_fresh_write(browser, write)
        .await
        .map_err(|error| anyhow!("the current proof should be accepted: {error:?}"))?
    else {
        bail!("the first authorized execution should claim the key");
    };
    let outcome = RecordedOutcome::builder()
        .status(201_u16)
        .result_ids([Uuid::now_v7()])
        .build();
    run.record(&transaction, &outcome).await?;
    auth.database.commit_write(transaction).await?;
    Ok(outcome)
}

async fn assert_recorded(
    auth: &AuthState,
    browser: &FreshCaller,
    write: &FreshWrite<'_>,
    expected: &RecordedOutcome,
) -> Result<()> {
    let FreshClaim::Recorded(outcome) = auth
        .claim_fresh_write(browser, write)
        .await
        .map_err(|error| anyhow!("an admitted first execution should replay: {error:?}"))?
    else {
        bail!("the first committed outcome should replay");
    };
    assert_eq!(&outcome, expected);
    Ok(())
}
