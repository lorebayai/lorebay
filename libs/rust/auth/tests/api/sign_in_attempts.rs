use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use lorebay_auth::AuthState;
use lorebay_core::{
    DisplayNameChange, KnowledgeChanges, KnowledgeTarget, NewSpace, PersonRequestContent,
    PersonRequestSource, VersionedKnowledgeTarget, create_space_as_owner, submit_person_request,
};
use lorebay_http::{ClientIp, ListenerKind};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

use super::helpers::{
    aligned_now, auth_json, auth_request, auth_router, response_json, token, with_database,
};
use super::named_agents::seed_entry;
use super::profile_sessions::profile_account;
use super::tokens::token_caller;

const PATH: &str = "/me/sign-in-attempts";
const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

#[tokio::test]
async fn sign_in_attempt_returns_locked_after_reported_failures() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        harness.clock.set(aligned_now()?);
        let first = Uuid::now_v7();

        tokio::try_join!(
            report(&auth, LOCAL, "nobody", first),
            report(&auth, LOCAL, "nobody", first)
        )?;
        report(&auth, LOCAL, "nobody", first).await?;
        for _ in 0..3 {
            report(&auth, LOCAL, "nobody", Uuid::now_v7()).await?;
        }
        assert_allowed(&auth, LOCAL, "nobody").await?;
        report(&auth, LOCAL, "nobody", Uuid::now_v7()).await?;

        let refused = check(&auth, LOCAL, "nobody").await?;
        assert_eq!(refused.headers()["retry-after"], "1");
        let body = response_json(refused, StatusCode::TOO_MANY_REQUESTS).await?;
        assert_eq!(body["code"], "sign_in.locked");
        assert!(body["retry_at"].is_string(), "{body}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_session_ends_wait_and_resets_address_count_when_password_matches() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let start = aligned_now()?;
        harness.clock.set(start);
        let wrong = json!({"method": "password", "login": "alice", "password": "wrong"});
        let right = json!({"method": "password", "login": "alice", "password": "test-password"});
        for _ in 0..5 {
            let refused = auth_json(
                &auth,
                (Method::POST, "/me/sessions"),
                wrong.clone(),
                None,
                StatusCode::UNAUTHORIZED,
            )
            .await?;
            assert_eq!(refused["code"], "sign_in.failed");
        }
        let locked = auth_request(&auth, Method::POST, "/me/sessions", right.clone(), None).await?;
        assert_eq!(locked.headers()["retry-after"], "1");
        let body = response_json(locked, StatusCode::TOO_MANY_REQUESTS).await?;
        assert_eq!(body["code"], "sign_in.locked");
        assert_eq!(body["exit_code"], 1);
        let retry_at = body["retry_at"].as_str().context("retry_at")?;
        assert!(
            retry_at.ends_with('Z') && retry_at.contains('.'),
            "{retry_at}"
        );
        assert_eq!(
            body["detail"],
            format!("Too many tries. Try again at {retry_at}.")
        );

        harness.clock.set(start + Duration::from_secs(1));
        auth_json(
            &auth,
            (Method::POST, "/me/sessions"),
            right,
            None,
            StatusCode::CREATED,
        )
        .await?;
        for _ in 0..4 {
            let refused = auth_json(
                &auth,
                (Method::POST, "/me/sessions"),
                wrong.clone(),
                None,
                StatusCode::UNAUTHORIZED,
            )
            .await?;
            assert_eq!(refused["code"], "sign_in.failed");
        }
        assert_allowed(&auth, LOCAL, "other").await
    })
    .await
}

pub(super) async fn rule_step_up_body(
    auth: &AuthState,
    bearer: &str,
    namespace: &str,
) -> Result<Value> {
    let owner = token_caller(auth, bearer, namespace).await?;
    let space = NewSpace::new("Team".into(), None)?;
    let space = create_space_as_owner(&auth.library, &owner, space).await?;
    let entry = seed_entry(&auth.library, &owner, &space.id, ("guide", "Guide", "Body")).await?;
    let target = VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(entry.key))?, 1)?;
    let changes = KnowledgeChanges::new(None, DisplayNameChange::Keep, None, None, Some(true))?;
    let content = PersonRequestContent::Change {
        target,
        changes,
        rationale: None,
    };
    let source = PersonRequestSource::Space(&space.id);
    let submitted = auth
        .library
        .run_write(async |write| submit_person_request(write, &owner, source, content).await)
        .await?;
    let details = submitted.person_request.details;
    let proposal = &details.proposals[0];
    Ok(json!({
        "request": details.id,
        "decision": "approve",
        "proposal": proposal.id,
        "hash": proposal.hash,
    }))
}

#[tokio::test]
async fn sign_in_attempt_locks_by_address_and_by_login_independently() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        harness.clock.set(aligned_now()?);
        let address = |last| IpAddr::V4(Ipv4Addr::new(192, 0, 2, last));
        for login in ["one", "two", "three", "four", "five"] {
            report(&auth, address(1), login, Uuid::now_v7()).await?;
        }
        assert_locked(&auth, address(1), "six").await?;
        assert_allowed(&auth, address(2), "one").await?;

        for last in 10..19 {
            report(&auth, address(last), "person@example.com", Uuid::now_v7()).await?;
        }
        report(&auth, address(19), " Person@Example.COM ", Uuid::now_v7()).await?;

        assert_locked(&auth, address(30), "person@example.com").await?;
        assert_allowed(&auth, address(10), "six").await
    })
    .await
}

#[tokio::test]
async fn step_up_and_sign_in_share_password_attempt_limit() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let auth = harness.with_personal_step_up(&auth)?;
        let start = aligned_now()?;
        harness.clock.set(start);
        let sessions = (Method::POST, "/me/sessions");
        let login =
            |password: &str| json!({"method": "password", "login": "alice", "password": password});
        let step_ups = "/namespaces/org-a/step-ups";
        let right = login("test-password");
        let session = auth_json(
            &auth,
            sessions.clone(),
            right.clone(),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let bearer = token(&session)?;
        let mut body = rule_step_up_body(&auth, bearer, "org-a").await?;
        body["password"] = json!("wrong");
        for _ in 0..3 {
            let refused = auth_json(
                &auth,
                (Method::POST, step_ups),
                body.clone(),
                Some(bearer),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refused["code"], "step_up.password_mismatch");
        }
        for _ in 0..2 {
            let refused = auth_json(
                &auth,
                sessions.clone(),
                login("wrong"),
                None,
                StatusCode::UNAUTHORIZED,
            )
            .await?;
            assert_eq!(refused["code"], "sign_in.failed");
        }
        body["password"] = json!("test-password");
        for (path, payload, auth_header) in
            [(step_ups, body, Some(bearer)), (sessions.1, right, None)]
        {
            let locked = auth_json(
                &auth,
                (Method::POST, path),
                payload,
                auth_header,
                StatusCode::TOO_MANY_REQUESTS,
            )
            .await?;
            assert_eq!(locked["code"], "sign_in.locked");
        }
        Ok(())
    })
    .await
}

async fn send(
    auth: &AuthState,
    address: IpAddr,
    headers: &[(&str, &str)],
    body: Value,
) -> Result<Response> {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(PATH)
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::new(address, 12345))
        .extension(ClientIp(address))
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    Ok(auth_router(auth)
        .oneshot(request.body(Body::from(body.to_string()))?)
        .await?)
}

async fn report(auth: &AuthState, address: IpAddr, login: &str, key: Uuid) -> Result<()> {
    let key = key.to_string();
    let body = json!({"login":login, "outcome":"failed"});
    let answer = send(auth, address, &[("idempotency-key", &key)], body).await?;
    let done = response_json(answer, StatusCode::OK)
        .await
        .context("report")?;
    assert_eq!(done, json!({"outcome":"done"}));
    Ok(())
}

async fn check(auth: &AuthState, address: IpAddr, login: &str) -> Result<Response> {
    let key = Uuid::now_v7().to_string();
    let body = json!({"login":login});
    send(auth, address, &[("idempotency-key", &key)], body).await
}

async fn assert_allowed(auth: &AuthState, address: IpAddr, login: &str) -> Result<()> {
    let answer = check(auth, address, login).await?;
    assert_eq!(answer.status(), StatusCode::OK, "{login} at {address}");
    Ok(())
}

async fn assert_locked(auth: &AuthState, address: IpAddr, login: &str) -> Result<()> {
    let answer = check(auth, address, login).await?;
    assert_eq!(
        answer.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "{login} at {address}"
    );
    Ok(())
}
