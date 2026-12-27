use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use axum::http::{Method, StatusCode};
use lorebay_auth::{AuthState, FreshCaller, FreshClaim, FreshWrite, PersonAccount};
use lorebay_core::{FreshAction, remove_person};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyKey, ListenerKind, RecordedOutcome, RouteCall,
};
use lorebay_problem::Problem;
use lorebay_types::{Clock, Secret};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request_inner, auth_request_on_listener,
    auth_request_with_headers, cli_sign_in, create_browser_session, past_org_id,
    pending_device_code, person_id_in, response_json, token, with_database,
};
use super::profile_sessions::org_free_account;
use super::tokens::run_cleanup;

#[tokio::test]
async fn device_requests_apply_same_code_checks() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (mut auth, _) = harness.apply_org(org, "team", &["alice", "bob"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let caller = fresh_caller(&auth, token(&cli)?, true).await?;
        auth.settings.cli_code_sign_in_within = Duration::from_secs(600);
        let bob = create_browser_session(&auth, "bob").await?;
        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(601));
        let challenge = refused(&auth, &caller, &fresh_write()?).await?;
        let step = start_step(&auth, token(&cli)?, &challenge, StatusCode::OK).await?;
        let (_, device) = step_paths(&step)?;
        let unknown = "/me/device-requests/AAAA-AAAA";
        for path in [device.as_str(), unknown] {
            let refusal = get_step(&auth, path, token(&bob)?, StatusCode::FORBIDDEN).await?;
            assert_eq!(refusal["code"], "session.fresh_sign_in_required");
            let refusal = auth_json(
                &auth,
                (Method::POST, path),
                json!({"decision":"confirm"}),
                Some(token(&bob)?),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refusal["code"], "validation.failed");
        }
        let bob_person = person_id_in(&harness, org, "bob").await?.to_string();
        auth.library
            .run_write(async |write| remove_person(write, &org.to_string(), &bob_person).await)
            .await?;
        let bob = create_browser_session(&auth, "bob").await?;
        check_code_misses(&auth, token(&bob)?, [&device, unknown]).await?;
        Ok(())
    })
    .await
}

async fn check_code_misses(auth: &AuthState, token: &str, paths: [&str; 2]) -> Result<()> {
    for path in paths {
        let refusal = get_step(auth, path, token, StatusCode::NOT_FOUND).await?;
        assert_eq!(refusal["code"], "not_found.generic");
        let refusal = auth_json(
            auth,
            (Method::POST, path),
            json!({"decision":"confirm"}),
            Some(token),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(refusal["code"], "not_found.generic");
    }
    for index in 4..10 {
        get_step(auth, paths[index % 2], token, StatusCode::NOT_FOUND).await?;
    }
    for path in paths {
        for method in [Method::GET, Method::POST] {
            let refusal = auth_json(
                auth,
                (method, path),
                json!({"decision":"confirm"}),
                Some(token),
                StatusCode::TOO_MANY_REQUESTS,
            )
            .await?;
            assert_eq!(refusal["code"], "sign_in.locked");
        }
    }
    Ok(())
}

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
        assert!(auth.settings.fresh_sign_in_for.is_zero());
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

#[tokio::test]
async fn claim_fresh_write_runs_cli_command_once_when_browser_confirms() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (mut auth, _) = harness.apply_org(org, "team", &["alice", "bob"]).await?;
        auth.settings.device.code = Duration::from_secs(900);
        auth.settings.device.poll = Duration::from_secs(600);
        let cli = cli_sign_in(&auth, "alice").await?;
        let other = cli_sign_in(&auth, "alice").await?;
        let alice = create_browser_session(&auth, "alice").await?;
        let alice = token(&alice)?;
        let bearer = token(&cli)?;
        let caller = fresh_caller(&auth, bearer, true).await?;
        let write = fresh_write()?;
        let challenge = refused(&auth, &caller, &write).await?;
        let denied = start_step(&auth, token(&other)?, &challenge, StatusCode::NOT_FOUND).await?;
        assert_eq!(denied["code"], "not_found.generic");
        let denied = start_step(&auth, alice, &challenge, StatusCode::FORBIDDEN).await?;
        assert_eq!(denied["code"], "caller.person_only");
        assert_step_rejects_malformed_key(&auth, bearer, &challenge).await?;
        let step = start_step(&auth, bearer, &challenge, StatusCode::OK).await?;
        let interval = step["interval"].as_u64().context("missing poll interval")?;
        let expires_in = step["expires_in"]
            .as_u64()
            .context("missing step lifetime")?;
        assert!(interval > 0 && interval < expires_in);
        let (poll, device) = step_paths(&step)?;
        let details = get_step(&auth, &device, alice, StatusCode::OK).await?;
        let code = details["user_code"].as_str().context("missing code")?;
        let question = format!(
            "Confirm adding an unattended run to Team access from the Lorebay CLI on an unnamed computer? Code {code}"
        );
        assert_eq!(details["step"], json!({ "question": question }));
        assert!(details.get("namespaces").is_none());
        assert_step_state(&auth, &poll, bearer, "waiting").await?;
        let session = confirm_after_sign_in(&auth, &device, alice, &challenge).await?;
        let approving_browser = browser(&auth, token(&session)?).await?;
        refused(&auth, &approving_browser, &write).await?;

        let denied = get_step(&auth, &poll, token(&other)?, StatusCode::NOT_FOUND).await?;
        assert_eq!(denied["code"], "not_found.generic");
        assert_step_state(&auth, &poll, bearer, "confirmed").await?;
        assert_renamed_write_requires_confirmation(&auth, &caller, &write).await?;
        let outcome = run(&auth, &caller, &write).await?;
        assert_cli_poll_order(&auth, &caller, bearer, token(&session)?).await?;
        assert_recorded(&auth, &caller, &write, &outcome).await?;
        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(601));
        assert_step_cleanup(&auth, &poll, bearer, token(&other)?).await?;
        Ok(())
    })
    .await?;
    with_database(cli_step_uses_web_window).await
}

#[tokio::test]
async fn cli_step_question_follows_request() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, _) = harness.apply_org(org, "team", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let browser_session = create_browser_session(&auth, "alice").await?;
        let caller = fresh_caller(&auth, token(&cli)?, true).await?;
        let challenge = refused(&auth, &caller, &fresh_write()?).await?;
        let step = start_step(&auth, token(&cli)?, &challenge, StatusCode::OK).await?;
        let (_, device) = step_paths(&step)?;

        let response = auth_request_with_headers(
            &auth,
            (Method::GET, &device),
            Value::Null,
            Some(token(&browser_session)?),
            &[("accept-language", "qaa")],
        )
        .await?;

        assert_eq!(response.headers()["content-language"], "qaa");
        assert_eq!(response.headers()["vary"], "Accept-Language");
        let details = response_json(response, StatusCode::OK).await?;
        let code = details["user_code"].as_str().context("missing code")?;
        let question = format!(
            "[qaa] Confirm adding an unattended run to Team access from the Lorebay CLI on [qaa] an unnamed computer? Code {code}"
        );
        assert_eq!(details["step"]["question"], question);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn cli_sign_in_read_omits_language_headers() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, _) = harness.apply_org(org, "team", &["alice"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (device, _) = pending_device_code(&auth).await?;

        let response = auth_request_with_headers(
            &auth,
            (Method::GET, &device),
            Value::Null,
            Some(token(&browser)?),
            &[("accept-language", "qaa")],
        )
        .await?;

        assert!(!response.headers().contains_key("content-language"));
        assert!(!response.headers().contains_key("vary"));
        let details = response_json(response, StatusCode::OK).await?;
        assert!(details["namespaces"].is_array());
        assert!(details.get("step").is_none());
        Ok(())
    })
    .await
}

async fn assert_renamed_write_requires_confirmation(
    auth: &AuthState,
    caller: &FreshCaller,
    write: &FreshWrite<'_>,
) -> Result<()> {
    let renamed = FreshWrite {
        action: FreshAction {
            target: "Renamed Team access",
            ..write.action
        },
        ..write.clone()
    };
    let refusal = fresh_refusal(auth, caller, &renamed).await?;
    assert!(refusal.challenge.is_some());
    assert!(refusal.suggestion.is_none());
    Ok(())
}

async fn assert_cli_poll_order(
    auth: &AuthState,
    caller: &FreshCaller,
    bearer: &str,
    browser: &str,
) -> Result<()> {
    let first = fresh_write()?;
    let second = fresh_write()?;
    let challenge = refused(auth, caller, &first).await?;
    let (first_poll, first_device) =
        step_paths(&start_step(auth, bearer, &challenge, StatusCode::OK).await?)?;
    let session = confirm_after_sign_in(auth, &first_device, browser, &challenge).await?;
    let challenge = refused(auth, caller, &second).await?;
    let (second_poll, second_device) =
        step_paths(&start_step(auth, bearer, &challenge, StatusCode::OK).await?)?;
    confirm_after_sign_in(auth, &second_device, token(&session)?, &challenge).await?;

    assert_step_state(auth, &second_poll, bearer, "confirmed").await?;
    assert_step_state(auth, &first_poll, bearer, "confirmed").await?;
    assert_step_state(auth, &second_poll, bearer, "confirmed").await?;
    let refused = fresh_refusal(auth, caller, &second).await?;
    assert!(refused.challenge.is_some());
    assert_eq!(
        refused.suggestion.map(|words| words.english()).as_deref(),
        Some("Another command replaced this confirmation. Run the command again.")
    );
    run(auth, caller, &first).await?;
    Ok(())
}

async fn assert_step_cleanup(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    foreign_bearer: &str,
) -> Result<()> {
    assert_step_state(auth, path, bearer, "lapsed").await?;
    let denied = poll_step(auth, path, foreign_bearer, StatusCode::NOT_FOUND).await?;
    assert_eq!(denied["code"], "not_found.generic");
    run_cleanup(auth).await?;
    let removed = poll_step(auth, path, bearer, StatusCode::NOT_FOUND).await?;
    assert_eq!(removed["code"], "not_found.generic");
    Ok(())
}

async fn confirm_after_sign_in(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    challenge: &str,
) -> Result<Value> {
    let decision = confirm_step(auth, path, bearer, StatusCode::FORBIDDEN).await?;
    assert_eq!(decision["code"], "session.fresh_sign_in_required");
    assert!(
        decision["challenge"].as_str() == Some(challenge),
        "The browser must bind the proof for this CLI step."
    );
    let session = password_session(auth, json!(challenge), StatusCode::CREATED).await?;
    confirm_step(auth, path, token(&session)?, StatusCode::OK).await?;
    Ok(session)
}

async fn assert_step_rejects_malformed_key(
    auth: &AuthState,
    bearer: &str,
    challenge: &str,
) -> Result<()> {
    let response = auth_request_inner(
        auth,
        ListenerKind::Public,
        (Method::POST, "/me/cli-steps"),
        json!({"challenge":challenge}),
        (Some(bearer), &[("Idempotency-Key", "invalid")]),
    )
    .await?;
    let malformed = response_json(response, StatusCode::UNPROCESSABLE_ENTITY).await?;
    assert_eq!(malformed["code"], "validation.failed");
    assert_eq!(malformed["errors"][0]["field"], "Idempotency-Key");
    Ok(())
}

async fn cli_step_uses_web_window(db: &TestDatabase) -> Result<()> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(1);
    harness.create_org(org, "team").await?;
    let (mut auth, _) = harness.apply_org(org, "team", &["alice"]).await?;
    auth.settings.fresh_sign_in_for = Duration::from_secs(600);
    let cli = cli_sign_in(&auth, "alice").await?;
    let bearer = token(&cli)?;
    let caller = fresh_caller(&auth, bearer, true).await?;
    let old = create_browser_session(&auth, "alice").await?;
    harness
        .clock
        .set(harness.clock.now() + Duration::from_secs(660));
    let write = fresh_write()?;
    let challenge = refused(&auth, &caller, &write).await?;
    let (poll, device) = step_paths(&start_step(&auth, bearer, &challenge, StatusCode::OK).await?)?;
    let decision = confirm_step(&auth, &device, token(&old)?, StatusCode::FORBIDDEN).await?;
    assert_eq!(decision["code"], "session.fresh_sign_in_required");
    assert!(decision.get("challenge").is_none());

    let fresh = create_browser_session(&auth, "alice").await?;
    let fresh = token(&fresh)?;
    confirm_step(&auth, &device, fresh, StatusCode::OK).await?;
    assert_step_state(&auth, &poll, bearer, "confirmed").await?;
    run(&auth, &caller, &write).await?;

    let write = fresh_write()?;
    let challenge = refused(&auth, &caller, &write).await?;
    let (poll, device) = step_paths(&start_step(&auth, bearer, &challenge, StatusCode::OK).await?)?;
    for namespace in [json!("team"), Value::Null] {
        let invalid = auth_json(
            &auth,
            (Method::POST, &device),
            json!({"decision":"confirm","namespace":namespace}),
            Some(fresh),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(invalid["code"], "validation.failed");
        assert_eq!(invalid["errors"][0]["field"], "namespace");
    }
    auth_json(
        &auth,
        (Method::POST, &device),
        json!({"decision":"decline"}),
        Some(fresh),
        StatusCode::OK,
    )
    .await?;
    assert_step_state(&auth, &poll, bearer, "declined").await?;
    refused(&auth, &caller, &write).await?;
    assert_step_issuance_limit(&auth, bearer, &challenge, 2).await
}

async fn assert_step_issuance_limit(
    auth: &AuthState,
    bearer: &str,
    challenge: &str,
    issued: u32,
) -> Result<()> {
    // `sign_in.advanced.device.starts_per_minute`'s default.
    for _ in issued..10 {
        start_step(auth, bearer, challenge, StatusCode::OK).await?;
    }
    let response = auth_request_on_listener(
        auth,
        ListenerKind::Public,
        (Method::POST, "/me/cli-steps"),
        json!({"challenge":challenge}),
        Some(bearer),
    )
    .await?;
    assert!(response.headers().contains_key("retry-after"));
    let limited = response_json(response, StatusCode::TOO_MANY_REQUESTS).await?;
    assert_eq!(limited["code"], "sign_in.locked");
    Ok(())
}

pub(super) async fn start_step(
    auth: &AuthState,
    bearer: &str,
    challenge: &str,
    status: StatusCode,
) -> Result<Value> {
    let response = auth_request_on_listener(
        auth,
        ListenerKind::Public,
        (Method::POST, "/me/cli-steps"),
        json!({"challenge":challenge}),
        Some(bearer),
    )
    .await?;
    response_json(response, status).await
}

pub(super) fn step_paths(answer: &Value) -> Result<(String, String)> {
    let id = answer["id"].as_str().context("missing step ID")?;
    let code = answer["user_code"].as_str().context("missing user code")?;
    Ok((
        format!("/me/cli-steps/{id}"),
        format!("/me/device-requests/{code}"),
    ))
}

pub(super) async fn get_step(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    status: StatusCode,
) -> Result<Value> {
    auth_json(auth, (Method::GET, path), Value::Null, Some(bearer), status).await
}

pub(super) async fn assert_step_state(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    state: &str,
) -> Result<()> {
    assert_eq!(
        poll_step(auth, path, bearer, StatusCode::OK).await?,
        json!({"state":state})
    );
    Ok(())
}

async fn poll_step(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    status: StatusCode,
) -> Result<Value> {
    let response = auth_request_on_listener(
        auth,
        ListenerKind::Public,
        (Method::GET, path),
        Value::Null,
        Some(bearer),
    )
    .await?;
    response_json(response, status).await
}

pub(super) async fn confirm_step(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    status: StatusCode,
) -> Result<Value> {
    auth_json(
        auth,
        (Method::POST, path),
        json!({"decision":"confirm"}),
        Some(bearer),
        status,
    )
    .await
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
        key: IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
            .context("valid UUIDv7 key")?,
        call: RouteCall::builder()
            .method("POST")
            .route("/v1/example")
            .build(),
        request: Some(json!({"label":"Team access"})),
        action: FreshAction {
            operation: "add_example",
            step: "step.add_run",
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
    fresh_caller(auth, token, false).await
}

async fn fresh_caller(auth: &AuthState, token: &str, cli: bool) -> Result<FreshCaller> {
    let verified = auth
        .token_verifier
        .verify(&Secret::from(token.to_owned()))
        .await?
        .context("person's sign-in should verify")?;
    Ok(FreshCaller::from(&PersonAccount {
        account_id: verified.account.parse()?,
        session_id: verified.session.parse()?,
        cli_tenant_id: verified.tenant.filter(|_| cli),
    }))
}

async fn refused(
    auth: &AuthState,
    browser: &FreshCaller,
    write: &FreshWrite<'_>,
) -> Result<String> {
    let refusal = fresh_refusal(auth, browser, write).await?;
    let challenge = serde_json::to_value(refusal.challenge)?;
    Ok(challenge
        .as_str()
        .context("the refusal should carry a challenge")?
        .to_owned())
}

async fn fresh_refusal(
    auth: &AuthState,
    caller: &FreshCaller,
    write: &FreshWrite<'_>,
) -> Result<Problem> {
    let refusal = auth
        .claim_fresh_write(caller, write)
        .await
        .err()
        .context("the sign-in has no current proof for this action")?
        .into_problem();
    assert_eq!(refusal.code.status, 403);
    assert_eq!(refusal.code.code, "session.fresh_sign_in_required");
    Ok(refusal)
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
