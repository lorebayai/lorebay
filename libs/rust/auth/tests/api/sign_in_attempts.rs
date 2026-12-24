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
    TestDatabase, aligned_now, auth_json, auth_request, auth_router, response_json, token,
    with_database,
};
use super::named_agents::seed_entry;
use super::profile_sessions::{hosted_token, org_free_account, profile_account, register_browser};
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
async fn sign_in_attempt_counts_key_again_after_one_hour() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let start = aligned_now()?;
        harness.clock.set(start);
        let repeated = Uuid::now_v7();
        report(&auth, LOCAL, "nobody", repeated).await?;

        harness.clock.set(start + Duration::from_secs(3599));
        report(&auth, LOCAL, "nobody", repeated).await?;
        for _ in 0..4 {
            report(&auth, LOCAL, "nobody", Uuid::now_v7()).await?;
        }
        assert_allowed(&auth, LOCAL, "nobody").await?;
        harness.clock.set(start + Duration::from_secs(3600));
        report(&auth, LOCAL, "nobody", repeated).await?;

        assert_locked(&auth, LOCAL, "nobody").await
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

#[tokio::test]
async fn step_up_wrong_password_locks_with_sign_in() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let auth = harness.with_step_up(&auth)?;
        let start = aligned_now()?;
        harness.clock.set(start);
        let login = |pw| json!({"method": "password", "login": "alice", "password": pw});
        let (p, u) = ((Method::POST, "/me/sessions"), "/namespaces/org-a/step-ups");
        let (ok, err) = (StatusCode::CREATED, StatusCode::UNPROCESSABLE_ENTITY);
        let (unauth, st) = (StatusCode::UNAUTHORIZED, StatusCode::TOO_MANY_REQUESTS);
        let right = login("test-password");
        let sess = auth_json(&auth, p.clone(), right.clone(), None, ok).await?;
        let b = token(&sess)?;
        let mut body = rule_step_up_body(&auth, b).await?;
        body["password"] = json!("wrong");
        for _ in 0..3 {
            let r = auth_json(&auth, (Method::POST, u), body.clone(), Some(b), err).await?;
            assert_eq!(r["code"], "step_up.password_mismatch");
        }
        for _ in 0..2 {
            let r = auth_json(&auth, p.clone(), login("wrong"), None, unauth).await?;
            assert_eq!(r["code"], "sign_in.failed");
        }
        body["password"] = json!("test-password");
        for (url, v, who) in [(u, body.clone(), Some(b)), (p.1, right, None)] {
            let locked = auth_request(&auth, Method::POST, url, v, who).await?;
            assert_eq!(locked.headers()["retry-after"], "1");
            let r = response_json(locked, st).await?;
            assert_eq!(r["code"], "sign_in.locked");
        }
        harness.clock.set(start + Duration::from_secs(1));
        let r = auth_json(&auth, (Method::POST, u), body, Some(b), ok).await?;
        assert_eq!(r["outcome"], "done");
        Ok(())
    })
    .await
}

async fn rule_step_up_body(auth: &AuthState, b: &str) -> Result<Value> {
    let owner = token_caller(auth, b, "org-a").await?;
    let space = NewSpace::new("Team".into(), None)?;
    let space = create_space_as_owner(&auth.library, &owner, space).await?;
    let entry = seed_entry(&auth.library, &owner, &space.id, ("guide", "Guide", "Body")).await?;
    let target = VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(entry.key))?, 1)?;
    let ch = KnowledgeChanges::new(None, DisplayNameChange::Keep, None, None, Some(true))?;
    let c = PersonRequestContent::Change {
        target,
        changes: ch,
        rationale: None,
    };
    let src = PersonRequestSource::Space(&space.id);
    let req = auth
        .library
        .run_write(async |w| submit_person_request(w, &owner, src, c).await)
        .await?;
    let d = req.person_request.details;
    let p = &d.proposals[0];
    Ok(json!({"request": d.id, "decision": "approve", "proposal": p.id, "hash": p.hash}))
}

#[tokio::test]
async fn create_session_resets_address_count_when_hosted() -> Result<()> {
    with_database(async |db| {
        let account = org_free_account(db).await?;
        account.harness.clock.set(aligned_now()?);
        let auth = &account.harness.state;
        let report_times = async |times: usize| {
            for _ in 0..times {
                report(auth, LOCAL, "carol", Uuid::now_v7()).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        report_times(4).await?;
        let bearer = hosted_token(&account, 0).await?;
        register_browser(auth, bearer.expose()).await?;
        report_times(1).await?;
        assert_allowed(auth, LOCAL, "carol").await?;

        report_times(3).await?;
        auth_json(
            auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"hosted"}),
            Some(bearer.expose()),
            StatusCode::OK,
        )
        .await?;
        report_times(1).await?;

        assert_locked(auth, LOCAL, "carol").await?;
        account.guard.finish().await
    })
    .await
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
async fn sign_in_attempt_returns_validation_failed_when_input_is_invalid() -> Result<()> {
    with_database(async |db: &TestDatabase| {
        let (_harness, auth) = profile_account(db).await?;
        let key = Uuid::now_v7().to_string();
        let keyed = ("idempotency-key", key.as_str());
        let cases: [(&[_], Value, &str); 5] = [
            (&[], json!({"login":"nobody"}), "Idempotency-Key"),
            (
                &[keyed, ("idempotency-item", "0")],
                json!({"login":"nobody"}),
                "Idempotency-Item",
            ),
            (&[keyed], json!({"login":"  "}), "login"),
            (
                &[keyed],
                json!({"login":"nobody", "outcome":null}),
                "outcome",
            ),
            (
                &[keyed],
                json!({"login":"nobody", "password":"mistake"}),
                "password",
            ),
        ];
        for (headers, body, field) in cases {
            let refused = send(&auth, LOCAL, headers, body).await?;
            let problem = response_json(refused, StatusCode::UNPROCESSABLE_ENTITY).await?;
            assert_eq!(problem["code"], "validation.failed", "{problem}");
            assert_eq!(problem["errors"][0]["field"], field, "{problem}");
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
