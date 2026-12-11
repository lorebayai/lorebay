use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::to_bytes;
use axum::extract::FromRequestParts;
use axum::http::Request;
use axum::http::{Extensions, HeaderMap, Method, StatusCode};
use axum::response::IntoResponse;
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use lorebay_auth::{
    AuthProblem, AuthState, ProfileChange, UsersFileAccounts, Verified, VerifiedCaller,
    WEB_API_SURFACE, caller_resolver, change_profile, remove_expired_credentials, token_verifier,
};
use lorebay_core::{
    Caller, CallerError, LibraryState, NewSpace, PageOptions, Person, SpaceRole, TaskFilters,
    TenantKind, TenantSlug, add_space_member, create_space_as_owner, create_task, list_tasks,
    person_by_id, tenant_slug_availability, tenants_by_slug,
};
use lorebay_http::{ApiTime, ListenerKind, TargetNamespace};
use lorebay_types::{Bases, Clock, Parts, sha256_hex};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, InMemoryAccountMap, MAX_RESPONSE_BODY_BYTES, OAUTH_REDIRECT, PKCE_VERIFIER,
    TestDatabase, agent_sign_in, approved_device_code, auth_request, auth_request_on_listener,
    cli_sign_in, create_browser_session, default_bases, hold_row, load_users_into, past_org_id,
    register_and_authorize, resolve_agent, response_json, token, until, verify_token,
    wait_for_database_lock_waiters, with_database,
};

const API_BASE: &str = "http://127.0.0.1:8080/api";
const MCP_BASE: &str = "http://127.0.0.1:8080/mcp";

#[tokio::test]
async fn web_session_refuses_cli_sign_in() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        for (tokens, is_browser) in [(&browser, true), (&cli, false)] {
            let (mut parts, ()) = Request::builder()
                .uri("/me/profile")
                .extension(ListenerKind::Internal)
                .header("authorization", format!("Bearer {}", token(tokens)?))
                .body(())?
                .into_parts();
            let caller = VerifiedCaller::from_request_parts(&mut parts, &auth)
                .await
                .expect("valid sign-in extracts caller");
            let result = caller.web_session(&auth.bases.web);
            if is_browser {
                assert_eq!(result?.account_id, caller.account_id());
            } else {
                let error = result.expect_err("CLI sign-ins cannot act as browser sessions");
                let response = AuthProblem::from(error).into_response();
                let problem = response_json(response, StatusCode::FORBIDDEN).await?;
                assert_eq!(problem["code"], "caller.browser_only");
                assert_eq!(
                    problem["detail"],
                    "This runs only in a browser signed in to http://127.0.0.1:8080."
                );
            }
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn identity_new_reuses_signing_key_stored_in_database() -> Result<()> {
    with_database(async |db| {
        let org_id = past_org_id(1);
        let dir = tempfile::tempdir()?;
        let counter = AtomicUsize::new(0);
        let accounts = load_users_into(
            dir.path(),
            &counter,
            Arc::new(InMemoryAccountMap::default()),
            "org-a",
            &["alice"],
        )
        .await?;

        let a = AuthHarness::open_with(
            db,
            None,
            default_bases()?,
            Some(accounts.clone()),
            Some(org_id),
        )
        .await?;
        a.create_org(org_id, "org-a").await?;
        accounts.apply(&a.state, &org_id.to_string()).await?;
        let b = AuthHarness::open_with(
            db,
            Some(a.key_file.clone()),
            default_bases()?,
            None,
            Some(org_id),
        )
        .await?;

        let sign_in = cli_sign_in(&a.state, "alice").await?;
        let token = sign_in["access_token"]
            .as_str()
            .context("missing access_token")?;
        verify_shared_key(&a, &b.state, token).await?;
        assert_foreign_issuer_refused(db, &a, accounts, org_id).await
    })
    .await
}

#[tokio::test]
async fn get_profile_returns_callers_own_account() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let alice_id = decode_claims_payload(token(&alice)?)?["sub"].clone();
        let bob_id = decode_claims_payload(token(&bob)?)?["sub"].clone();
        assert_ne!(alice_id, bob_id);
        for (tokens, id, username) in [(&alice, alice_id, "alice"), (&bob, bob_id, "bob")] {
            let response = auth_request(
                &auth,
                Method::GET,
                "/me/profile",
                Value::Null,
                Some(token(tokens)?),
            )
            .await?;
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?;
            let profile: Value = serde_json::from_slice(&body)?;
            let _: ApiTime = serde_json::from_value(profile["updated_at"].clone())?;
            assert_eq!(
                profile,
                json!({
                    "id": id, "name": username, "username": username,
                    "username_confirmed": true, "email": null, "email_change": null,
                    "time_zone": "UTC", "photo": null, "updated_at": profile["updated_at"]
                })
            );
        }
        let (_, agent) = agent_sign_in(&auth, token(&alice)?, "profile-agent").await?;
        let response = auth_request(
            &auth,
            Method::GET,
            "/me/profile",
            Value::Null,
            Some(token(&agent)?),
        )
        .await?;
        let problem = response_json(response, StatusCode::FORBIDDEN).await?;
        assert_eq!(problem["code"], "caller.person_only");
        let response =
            auth_request(&auth, Method::GET, "/me/profile", Value::Null, Some("bad")).await?;
        assert_unauthorized_problem(response).await
    })
    .await
}

#[tokio::test]
async fn token_outlives_username_rename() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice", "bob"]).await?;
        let (past_org, removed) = removed_history(&harness).await?;
        let alice_account = account_id_of(&harness, "alice").await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        let (agent_client, agent) = agent_sign_in(&auth_a, cli_token, "s1-agent").await?;
        let agent_token = token(&agent)?;
        let person_id = harness
            .people_in(&org_a.to_string())
            .await?
            .into_iter()
            .find(|person| person.username == "alice")
            .context("missing Alice")?
            .id;
        let browser = create_browser_session(&auth_a, "alice").await?;
        let browser_before = verify_token(&parts_a, token(&browser)?)
            .await?
            .context("missing browser")?;
        let personal_before = token_caller(&auth_a, token(&browser)?, "alice").await?;
        let owner = token_caller(&auth_a, cli_token, "org-a").await?;
        let author = resolve_agent(&parts_a, agent_token)
            .await?
            .context("missing task author")?;
        let work = earlier_task(&harness.state.library, &owner, &author).await?;

        let (cli_before, agent_before) =
            initial_bindings(&parts_a, alice_account, org_a, (&cli, &agent)).await?;

        rename_and_wait(db, &harness, alice_account, (org_a, &person_id), "alicia").await?;
        assert!(harness.personal_tenant("alice").await.is_err());
        let holder = claim_renamed_username(db, &harness, &auth_a).await?;
        verify_rename_identity(
            &auth_a,
            &parts_a,
            &browser,
            &browser_before,
            &personal_before,
        )
        .await?;
        assert_earlier_task(&harness.state.library, (&owner, &holder), &work).await?;
        verify_removed_history(&harness, past_org, removed).await?;
        verify_token_continuity(
            (&auth_a, &parts_a),
            (&cli, &agent),
            (&cli_before, &agent_before),
            &person_id,
            &agent_client,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_fails_when_browser_session_ended() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let alice_account = account_id_of(&harness, "alice").await?;
        let session = create_browser_session(&auth_a, "alice").await?;
        let browser_token = token(&session)?;
        let session_id = session["session"]["id"]
            .as_str()
            .context("missing session id")?;
        let refresh_token = session["refresh_token"]
            .as_str()
            .context("missing refresh_token")?;

        let verified = verify_token(&parts_a, browser_token)
            .await?
            .context("expected verified browser session")?;
        assert_eq!(verified.account, alice_account.to_string());
        assert_eq!(verified.session, session_id);
        assert_eq!(verified.method, "password");
        assert_eq!(verified.audiences, vec![API_BASE]);
        assert_eq!(verified.tenant, None);

        let t1 = refresh_for_family(&auth_a, None, refresh_token, StatusCode::OK).await?;
        let grace = refresh_for_family(&auth_a, None, refresh_token, StatusCode::OK).await?;
        assert_eq!(grace["refresh_token"], t1["refresh_token"]);
        assert!(verify_token(&parts_a, browser_token).await?.is_some());

        harness.clock.set(harness.clock.now() + Duration::from_secs(10));
        let replay = refresh_web_response(&auth_a, refresh_token).await?;
        assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
        let error = verify_token(&parts_a, browser_token)
            .await
            .err()
            .context("expected SessionEnded refusal")?;
        assert!(matches!(
            error.downcast_ref::<CallerError>(),
            Some(CallerError::SessionEnded)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_returns_none_when_cli_sign_in_logged_out() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        assert!(verify_token(&parts_a, cli_token).await?.is_some());
        let logout = auth_request(
            &auth_a,
            Method::DELETE,
            "/sign-in",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(logout.status(), StatusCode::OK);
        assert!(verify_token(&parts_a, cli_token).await?.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_access_token_takes_token_until_sixty_seconds_past_expiry() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let harness = AuthHarness::new(db).await?;
        let t_secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let t = UNIX_EPOCH + Duration::from_secs(t_secs);
        harness.clock.set(t);
        harness.create_org(org_a, "org-a").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        let (client_id, initial) = agent_sign_in(&auth_a, cli_token, "s4-agent").await?;
        let refreshed = response_json(
            auth_request(
                &auth_a,
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "refresh_token",
                    "client_id": client_id,
                    "refresh_token": initial["refresh_token"]
                }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let agent_token = token(&refreshed)?;

        harness.clock.set(t + Duration::from_secs(959));
        let ok_res = auth_request(
            &auth_a,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(ok_res.status(), StatusCode::OK);
        assert!(resolve_agent(&parts_a, agent_token).await?.is_some());

        harness.clock.set(t + Duration::from_secs(960));
        let refused = auth_request(
            &auth_a,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_unauthorized_problem(refused).await?;
        assert!(resolve_agent(&parts_a, agent_token).await?.is_none());
        Ok(())
    })
    .await
}

async fn verify_shared_key(a: &AuthHarness, b: &AuthState, token: &str) -> Result<()> {
    let jwks_a = read_jwks(&a.state).await?;
    let jwks_b = read_jwks(b).await?;
    assert_eq!(jwks_a.keys.len(), 1);
    assert_eq!(jwks_a, jwks_b);

    let mut validation = Validation::new(Algorithm::ES256);
    validation.set_issuer(&[API_BASE]);
    validation.set_audience(&[API_BASE]);
    let key = DecodingKey::from_jwk(&jwks_a.keys[0])?;
    decode::<Value>(token, &key, &validation)?;

    let verifier = token_verifier(&a.parts)?;
    assert_eq!(verifier.capabilities().issuers, vec![API_BASE]);
    let verified = verify_token(&a.parts, token)
        .await?
        .context("missing verified token from local verifier")?;
    assert_eq!(verified.audiences, vec![API_BASE]);

    let response = auth_request(
        b,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(token),
    )
    .await?;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(())
}

async fn assert_foreign_issuer_refused(
    db: &TestDatabase,
    a: &AuthHarness,
    accounts: Arc<UsersFileAccounts>,
    org_id: Uuid,
) -> Result<()> {
    let other_bases = Bases::builder()
        .web(Url::parse("https://other.example.com/")?)
        .api(Url::parse("https://other.example.com/api/")?)
        .mcp(Url::parse("https://other.example.com/mcp/")?)
        .previews(None)
        .build();
    let c = AuthHarness::open_with(
        db,
        Some(a.key_file.clone()),
        other_bases,
        Some(accounts),
        Some(org_id),
    )
    .await?;
    let sign_in = cli_sign_in(&c.state, "alice").await?;
    let foreign_token = sign_in["access_token"]
        .as_str()
        .context("missing access_token")?;
    assert!(verify_token(&a.parts, foreign_token).await?.is_none());
    let refused = auth_request(
        &a.state,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(foreign_token),
    )
    .await?;
    assert_unauthorized_problem(refused).await
}

async fn initial_bindings(
    parts: &Parts,
    account: Uuid,
    org: Uuid,
    (cli, agent): (&Value, &Value),
) -> Result<(Verified, Verified)> {
    let cli = verify_token(parts, token(cli)?)
        .await?
        .context("missing initial CLI")?;
    let agent = verify_token(parts, token(agent)?)
        .await?
        .context("missing initial agent")?;
    for verified in [&cli, &agent] {
        assert_eq!(verified.account, account.to_string());
        assert_eq!(verified.tenant, Some(org.to_string()));
    }
    assert_eq!(cli.audiences, vec![API_BASE]);
    assert_eq!(agent.audiences, vec![MCP_BASE, API_BASE]);
    Ok((cli, agent))
}

async fn verify_removed_history(
    harness: &AuthHarness,
    past_org: Uuid,
    removed: Person,
) -> Result<()> {
    let after = person_by_id(
        harness.state.database.connection(),
        &past_org.to_string(),
        &removed.id,
    )
    .await?
    .context("missing removed history")?;
    assert_eq!(
        (after.id, after.username, after.name, after.removed_at),
        (
            removed.id,
            removed.username,
            removed.name,
            removed.removed_at
        )
    );

    Ok(())
}

async fn removed_history(harness: &AuthHarness) -> Result<(Uuid, Person)> {
    let past_org = past_org_id(2);
    harness.create_org(past_org, "past-org").await?;
    harness
        .apply_users(past_org, "past-org", &["alice"])
        .await?;
    harness
        .apply_users(past_org, "past-org", &["carol"])
        .await?;
    let removed = harness
        .people_in(&past_org.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "alice")
        .context("missing removed Alice")?;
    Ok((past_org, removed))
}

async fn claim_renamed_username(
    db: &TestDatabase,
    harness: &AuthHarness,
    auth_a: &AuthState,
) -> Result<Caller> {
    let bob = account_id_of(harness, "bob").await?;
    let original_personal = harness.personal_tenant("bob").await?;
    change_profile(
        &harness.state,
        bob,
        ProfileChange::builder()
            .username(TenantSlug::try_from("alice".to_owned())?)
            .build(),
    )
    .await?;
    let bob_personal = harness.personal_tenant("alice").await?;
    assert_eq!(bob_personal.id, original_personal.id);
    let transaction = harness.state.database.connection().begin().await?;
    assert!(
        !tenant_slug_availability(&transaction, &TenantSlug::try_from("alice".to_owned())?)
            .await?
            .available
    );
    transaction.commit().await?;
    assert_ne!(bob_personal.id, harness.personal_tenant("alicia").await?.id);
    let runner = harness.start_job(db).await?;
    until(Duration::from_secs(10), async || {
        let tx = harness.state.database.connection().begin().await?;
        let free = tenant_slug_availability(&tx, &TenantSlug::try_from("bob".to_owned())?)
            .await?
            .available;
        tx.commit().await?;
        Ok(free.then_some(()))
    })
    .await?;
    runner.stop().await;
    let bob_token = cli_sign_in(auth_a, "bob").await?;
    let holder = token_caller(auth_a, token(&bob_token)?, "org-a").await?;
    Ok(holder)
}

async fn verify_token_continuity(
    (auth_a, parts_a): (&AuthState, &Parts),
    (cli, agent): (&Value, &Value),
    (cli_before, agent_before): (&Verified, &Verified),
    person_id: &str,
    agent_client: &str,
) -> Result<()> {
    let cli_token = token(cli)?;
    let agent_token = token(agent)?;
    let cli_res = auth_request(
        auth_a,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(cli_token),
    )
    .await?;
    assert_eq!(cli_res.status(), StatusCode::OK);
    let caller = resolve_agent(parts_a, agent_token)
        .await?
        .context("missing agent caller after rename")?;
    assert!(caller.agent().is_ok());
    assert_eq!(caller.person_id, person_id);
    let cli_after = verify_token(parts_a, cli_token)
        .await?
        .context("missing cli verified after rename")?;
    assert_eq!(cli_after.account, cli_before.account);
    assert_eq!(cli_after.session, cli_before.session);
    let agent_after = verify_token(parts_a, agent_token)
        .await?
        .context("missing agent verified after rename")?;
    assert_eq!(agent_after.account, agent_before.account);
    assert_eq!(agent_after.session, agent_before.session);
    assert_refreshed_identity(auth_a, parts_a, cli, cli_before, None).await?;
    assert_refreshed_identity(auth_a, parts_a, agent, agent_before, Some(agent_client)).await?;
    Ok(())
}

async fn token_caller(auth: &AuthState, bearer: &str, namespace: &str) -> Result<Caller> {
    let (mut parts, ()) = Request::builder()
        .uri(format!("/namespaces/{namespace}/people"))
        .extension(ListenerKind::Internal)
        .extension(TargetNamespace(namespace.to_owned()))
        .header("authorization", format!("Bearer {bearer}"))
        .body(())?
        .into_parts();
    Ok(VerifiedCaller::from_request_parts(&mut parts, auth)
        .await
        .map_err(|error| anyhow::anyhow!("valid person caller refused: {error:?}"))?
        .library_caller())
}

async fn earlier_task(library: &LibraryState, owner: &Caller, author: &Caller) -> Result<String> {
    create_space_as_owner(
        library,
        owner,
        NewSpace::new("Earlier".into(), "Before rename".into(), None)?,
    )
    .await?;
    add_space_member(library, owner, "earlier", "bob", SpaceRole::Contributor).await?;
    let title = "Earlier work".to_owned().try_into()?;
    let task = library
        .run_write(async |write| create_task(write, author, "earlier", title).await)
        .await?;
    Ok(task.task_id.expose().clone())
}

async fn assert_earlier_task(
    library: &LibraryState,
    (owner, holder): (&Caller, &Caller),
    task: &str,
) -> Result<()> {
    for (caller, owns) in [(owner, true), (holder, false)] {
        let tasks = list_tasks(
            library,
            caller,
            "earlier",
            PageOptions::new(None, None)?,
            TaskFilters::builder()
                .person(None)
                .agent(None)
                .state(None)
                .own_open(true)
                .keyword(None)
                .build(),
        )
        .await?;
        assert_eq!(
            tasks.items.iter().any(|item| item.task_id.expose() == task),
            owns
        );
    }
    Ok(())
}

async fn verify_rename_identity(
    auth: &AuthState,
    parts: &Parts,
    browser: &Value,
    before: &Verified,
    personal_before: &Caller,
) -> Result<()> {
    let current_caller = token_caller(auth, token(browser)?, "alicia").await?;
    assert_eq!(
        (&current_caller.person_id, &current_caller.tenant_id),
        (&personal_before.person_id, &personal_before.tenant_id)
    );
    response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/alicia/people",
            Value::Null,
            Some(token(browser)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/alice/people",
            Value::Null,
            Some(token(browser)?),
        )
        .await?,
        StatusCode::NOT_FOUND,
    )
    .await?;
    let after = verify_token(parts, token(browser)?)
        .await?
        .context("missing browser after rename")?;
    assert_eq!(
        (&after.account, &after.session, &after.tenant),
        (&before.account, &before.session, &before.tenant)
    );
    response_json(
        auth_request(
            auth,
            Method::GET,
            "/me/profile",
            Value::Null,
            Some(token(browser)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_refreshed_identity(auth, parts, browser, before, None).await?;
    Ok(())
}

async fn assert_refreshed_identity(
    auth: &AuthState,
    parts: &Parts,
    tokens: &Value,
    before: &Verified,
    client: Option<&str>,
) -> Result<()> {
    let (path, body) = client.map_or_else(
        || {
            (
                "/sign-in/refresh",
                json!({"refresh_token": tokens["refresh_token"]}),
            )
        },
        |client| {
            (
                "/oauth/token",
                json!({"grant_type":"refresh_token",
            "client_id":client,"refresh_token":tokens["refresh_token"]}),
            )
        },
    );
    let refreshed = response_json(
        auth_request(auth, Method::POST, path, body, None).await?,
        StatusCode::OK,
    )
    .await?;
    let after = verify_token(parts, token(&refreshed)?)
        .await?
        .context("missing refreshed identity")?;
    assert_eq!(
        (after.account, after.session, after.tenant),
        (
            before.account.clone(),
            before.session.clone(),
            before.tenant.clone()
        )
    );
    Ok(())
}

async fn rename_and_wait(
    db: &TestDatabase,
    harness: &AuthHarness,
    account_id: Uuid,
    (org_a, person_id): (Uuid, &str),
    new_username: &str,
) -> Result<()> {
    change_profile(
        &harness.state,
        account_id,
        ProfileChange::builder()
            .username(TenantSlug::try_from(new_username.to_owned())?)
            .build(),
    )
    .await?;
    let runner = harness.start_job(db).await?;
    until(Duration::from_secs(10), || async {
        let tx = harness.state.database.connection().begin().await?;
        let person = person_by_id(&tx, &org_a.to_string(), person_id).await?;
        tx.commit().await?;
        Ok(person.filter(|p| p.username == new_username).map(|_| ()))
    })
    .await?;
    until(Duration::from_secs(10), async || {
        let tx = harness.state.database.connection().begin().await?;
        let free = tenant_slug_availability(&tx, &TenantSlug::try_from("alice".to_owned())?)
            .await?
            .available;
        let old = tenants_by_slug(&tx, &["alice".to_owned()]).await?;
        tx.commit().await?;
        Ok((free && old.is_empty()).then_some(()))
    })
    .await?;
    runner.stop().await;
    Ok(())
}

async fn account_id_of(harness: &AuthHarness, username: &str) -> Result<Uuid> {
    let personal = harness.personal_tenant(username).await?;
    harness.account_id_from_records(&personal.id)
}

async fn assert_unauthorized_problem(response: Response) -> Result<()> {
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let problem: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?)?;
    assert_eq!(problem["code"], "auth.unauthorized");
    Ok(())
}

async fn read_jwks(state: &AuthState) -> Result<JwkSet> {
    let response = auth_request(state, Method::GET, "/oauth/jwks", json!({}), None).await?;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(serde_json::from_slice(
        &to_bytes(response.into_body(), MAX_RESPONSE_BODY_BYTES).await?,
    )?)
}

fn decode_claims_payload(jwt: &str) -> Result<Value> {
    let payload = jwt.split('.').nth(1).context("missing jwt payload")?;
    Ok(serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?)
}

async fn assert_bound_org_token(state: &AuthState, jwt: &str, org_a: Uuid) -> Result<()> {
    let claims = decode_claims_payload(jwt)?;
    assert_eq!(claims["aud"], json!([API_BASE]));
    assert_eq!(claims["tenant_id"], org_a.to_string());
    let ok = response_json(
        auth_request(
            state,
            Method::GET,
            "/namespaces/org-a/people",
            json!({}),
            Some(jwt),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(ok["items"][0]["username"], "alice");
    let problem = response_json(
        auth_request(
            state,
            Method::GET,
            "/namespaces/org-b/people",
            json!({}),
            Some(jwt),
        )
        .await?,
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(problem["code"], "not_found.generic");
    Ok(())
}

#[tokio::test]
async fn cli_and_device_sign_ins_preserve_bound_org() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let org_b = past_org_id(2);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (_auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let (auth_b, parts_b) = harness.apply_org(org_b, "org-b", &["alice"]).await?;
        let cli = cli_sign_in(&_auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        let cli_refresh = cli["refresh_token"]
            .as_str()
            .context("missing cli refresh_token")?;
        let device_code = approved_device_code(&_auth_a, cli_token).await?;

        assert_bound_org_token(&auth_b, cli_token, org_a).await?;
        let verified = verify_token(&parts_b, cli_token)
            .await?
            .context("expected verified cli token on B")?;
        assert_eq!(verified.tenant, Some(org_a.to_string()));

        let mut headers = HeaderMap::new();
        headers.insert("authorization", format!("Bearer {cli_token}").parse()?);
        let caller_a = caller_resolver(&parts_a, WEB_API_SURFACE)?
            .resolve(&headers, &Extensions::default())
            .await?
            .context("expected caller on A")?;
        let caller_b = caller_resolver(&parts_b, WEB_API_SURFACE)?
            .resolve(&headers, &Extensions::default())
            .await?
            .context("expected caller on B")?;
        assert_eq!(caller_b.tenant_id, org_a.to_string());
        assert_eq!(caller_b.tenant_kind, TenantKind::Org);
        assert_eq!(caller_b.person_id, caller_a.person_id);

        let refreshed_end =
            assert_bound_cli_and_device_refreshes(&auth_b, cli_refresh, &device_code, org_a)
                .await?;
        let (auth_b_without_alice, parts_b_without_alice) =
            harness.apply_org(org_b, "org-b", &["bob"]).await?;
        assert_bound_after_removal_from_b(
            &auth_b_without_alice,
            &parts_b_without_alice,
            &refreshed_end,
            org_a,
        )
        .await
    })
    .await
}

async fn assert_bound_cli_and_device_refreshes(
    auth_b: &AuthState,
    cli_refresh: &str,
    device_code: &str,
    org_a: Uuid,
) -> Result<Value> {
    let refreshed_1 = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/sign-in/refresh",
            json!({ "refresh_token": cli_refresh }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_bound_org_token(auth_b, token(&refreshed_1)?, org_a).await?;
    let refreshed_2 = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": "lorebay-cli",
                "refresh_token": refreshed_1["refresh_token"]
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_bound_org_token(auth_b, token(&refreshed_2)?, org_a).await?;
    assert_bound_device_exchange_and_refresh(auth_b, device_code, org_a).await
}

async fn assert_bound_device_exchange_and_refresh(
    auth_b: &AuthState,
    device_code: &str,
    org_a: Uuid,
) -> Result<Value> {
    let device_tokens = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
                "client_id": "lorebay-cli",
                "device_code": device_code
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(device_tokens["namespace"], "org-a");
    assert_bound_org_token(auth_b, token(&device_tokens)?, org_a).await?;
    let device_refreshed = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": "lorebay-cli",
                "refresh_token": device_tokens["refresh_token"]
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(device_refreshed.get("namespace").is_none());
    assert_bound_org_token(auth_b, token(&device_refreshed)?, org_a).await?;
    Ok(device_refreshed)
}

async fn assert_bound_after_removal_from_b(
    auth_b: &AuthState,
    parts_b: &Parts,
    tokens_a: &Value,
    org_a: Uuid,
) -> Result<()> {
    assert_bound_org_token(auth_b, token(tokens_a)?, org_a).await?;
    let verified = verify_token(parts_b, token(tokens_a)?)
        .await?
        .context("expected verified token when absent from B")?;
    assert_eq!(verified.tenant, Some(org_a.to_string()));
    let refreshed_web = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/sign-in/refresh",
            json!({ "refresh_token": tokens_a["refresh_token"] }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_bound_org_token(auth_b, token(&refreshed_web)?, org_a).await?;
    let refreshed_oauth = response_json(
        auth_request(
            auth_b,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": "lorebay-cli",
                "refresh_token": refreshed_web["refresh_token"]
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_bound_org_token(auth_b, token(&refreshed_oauth)?, org_a).await
}

fn aligned_now() -> Result<SystemTime> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(UNIX_EPOCH + Duration::from_secs(secs))
}

fn token_sid(tokens: &Value) -> Result<Uuid> {
    let claims = decode_claims_payload(token(tokens)?)?;
    let sid = claims["sid"].as_str().context("missing sid")?;
    Ok(Uuid::parse_str(sid)?)
}

fn token_sub(tokens: &Value) -> Result<Uuid> {
    let claims = decode_claims_payload(token(tokens)?)?;
    let sub = claims["sub"].as_str().context("missing sub")?;
    Ok(Uuid::parse_str(sub)?)
}

async fn exchange_code_response(state: &AuthState, client: &str, code: &str) -> Result<Response> {
    auth_request(
        state,
        Method::POST,
        "/oauth/token",
        json!({
            "grant_type": "authorization_code",
            "client_id": client,
            "code": code,
            "redirect_uri": OAUTH_REDIRECT,
            "code_verifier": PKCE_VERIFIER
        }),
        None,
    )
    .await
}

async fn refresh_oauth_response(
    state: &AuthState,
    client: &str,
    refresh_token: &str,
) -> Result<Response> {
    auth_request(
        state,
        Method::POST,
        "/oauth/token",
        json!({
            "grant_type": "refresh_token",
            "client_id": client,
            "refresh_token": refresh_token
        }),
        None,
    )
    .await
}

async fn refresh_web_response(state: &AuthState, refresh_token: &str) -> Result<Response> {
    auth_request(
        state,
        Method::POST,
        "/sign-in/refresh",
        json!({ "refresh_token": refresh_token }),
        None,
    )
    .await
}

async fn assert_oauth_invalid_grant(response: Response) -> Result<()> {
    let body = response_json(response, StatusCode::BAD_REQUEST).await?;
    assert_eq!(body["error"], "invalid_grant");
    Ok(())
}

async fn assert_agent_listed(state: &AuthState, bearer: &str, expected: &[&str]) -> Result<()> {
    let page = response_json(
        auth_request(state, Method::GET, "/namespaces/org-a/agents", json!({}), Some(bearer))
            .await?,
        StatusCode::OK,
    )
    .await?;
    let names: Vec<_> = page["items"]
        .as_array()
        .context("missing agent items")?
        .iter()
        .filter_map(|item| item["name"].as_str())
        .collect();
    assert_eq!(names, expected);
    Ok(())
}

async fn race_with_agent_lock<F1, Fut1, F2, Fut2>(
    db: &TestDatabase,
    auth: &AuthState,
    sid: Uuid,
    first: F1,
    second: F2,
) -> Result<(Response, Response)>
where
    F1: FnOnce() -> Fut1,
    Fut1: Future<Output = Result<Response>> + Send + 'static,
    F2: FnOnce() -> Fut2,
    Fut2: Future<Output = Result<Response>> + Send + 'static,
{
    if let Some(observer) = db.observer.as_ref() {
        let held = hold_row(observer, "agent_sign_in", ("id", sid), LockType::Update).await?;
        let t1 = tokio::spawn(first());
        let condition = |waiters: &[String]| waiters[0].contains("agent_sign_in");
        wait_for_database_lock_waiters(auth.database.connection(), 1, condition).await?;
        let t2 = tokio::spawn(second());
        wait_for_database_lock_waiters(auth.database.connection(), 2, |_| true).await?;
        held.commit().await?;
        Ok((t1.await??, t2.await??))
    } else {
        let (r1, r2) = tokio::join!(first(), second());
        Ok((r1?, r2?))
    }
}

#[tokio::test]
async fn revoke_agent_and_creating_code_replay_serialize_without_deadlock() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let cli_token = token(&cli)?.to_owned();
        let (client, code) = register_and_authorize(&auth, &cli_token, "s6-agent").await?;
        let agent = response_json(exchange_code_response(&auth, &client, &code).await?, StatusCode::OK)
            .await?;
        let sid = token_sid(&agent)?;

        let (a1, b1) = (auth.clone(), cli_token.clone());
        let (a2, c2, code2) = (auth.clone(), client.clone(), code.clone());
        let (revoke_res, replay_res) = race_with_agent_lock(
            db,
            &auth,
            sid,
            move || async move {
                auth_request(
                    &a1,
                    Method::POST,
                    "/namespaces/org-a/agents/s6-agent/disconnect",
                    json!({}),
                    Some(&b1),
                )
                .await
            },
            move || async move { exchange_code_response(&a2, &c2, &code2).await },
        )
        .await?;

        let status = revoke_res.status();
        assert!(
            matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_FOUND),
            "unexpected revoke status: {status}",
        );
        assert_oauth_invalid_grant(replay_res).await?;
        assert_agent_listed(&auth, &cli_token, &[]).await?;
        assert!(resolve_agent(&parts, token(&agent)?).await?.is_none());
        let rt = agent["refresh_token"].as_str().context("missing refresh")?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &client, rt).await?).await
    })
    .await
}

#[tokio::test]
async fn late_refresh_reuse_and_creating_code_replay_serialize_without_deadlock() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli_token = token(&cli_sign_in(&auth, "alice").await?)?.to_owned();
        let (other_client, other_agent) = agent_sign_in(&auth, &cli_token, "s7-other").await?;
        let (client, code) = register_and_authorize(&auth, &cli_token, "s7-agent").await?;
        let initial =
            response_json(exchange_code_response(&auth, &client, &code).await?, StatusCode::OK)
                .await?;
        let sid = token_sid(&initial)?;
        let old_refresh = initial["refresh_token"]
            .as_str()
            .context("missing old refresh")?
            .to_owned();
        let current = response_json(
            refresh_oauth_response(&auth, &client, &old_refresh).await?,
            StatusCode::OK,
        )
        .await?;
        harness.clock.set(t0 + Duration::from_secs(10));

        let (a1, c1, r1) = (auth.clone(), client.clone(), old_refresh);
        let (a2, c2, code2) = (auth.clone(), client.clone(), code);
        let (reuse_res, replay_res) = race_with_agent_lock(
            db,
            &auth,
            sid,
            move || async move { refresh_oauth_response(&a1, &c1, &r1).await },
            move || async move { exchange_code_response(&a2, &c2, &code2).await },
        )
        .await?;

        assert_oauth_invalid_grant(reuse_res).await?;
        assert_oauth_invalid_grant(replay_res).await?;
        assert_agent_listed(&auth, &cli_token, &["s7-other"]).await?;
        assert!(resolve_agent(&parts, token(&current)?).await?.is_none());
        let curr_rt = current["refresh_token"].as_str().context("missing curr")?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &client, curr_rt).await?).await?;
        assert!(resolve_agent(&parts, token(&other_agent)?).await?.is_some());
        let other_rt = other_agent["refresh_token"].as_str().context("missing other")?;
        response_json(
            refresh_oauth_response(&auth, &other_client, other_rt).await?,
            StatusCode::OK,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn expired_cleanup_and_creating_code_replay_serialize_without_deadlock() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli_token = token(&cli_sign_in(&auth, "alice").await?)?.to_owned();
        let (client, code) = register_and_authorize(&auth, &cli_token, "s8-agent").await?;
        let agent = response_json(exchange_code_response(&auth, &client, &code).await?, StatusCode::OK)
            .await?;
        let sid = token_sid(&agent)?;
        expire_agent_sign_in(
            &auth,
            agent["refresh_token"].as_str().context("missing refresh")?,
        )
        .await?;

        let (cleanup_res, replay_res) = if let Some(observer) = db.observer.as_ref() {
            let held = hold_row(observer, "agent_sign_in", ("id", sid), LockType::Update).await?;
            let a1 = auth.clone();
            let cleanup = tokio::spawn(async move {
                remove_expired_credentials(
                    &a1.database,
                    &a1.library,
                    a1.clock.as_ref(),
                    Duration::from_secs(7 * 86_400),
                )
                .await
            });
            let condition = |waiters: &[String]| waiters[0].contains("agent_sign_in");
            wait_for_database_lock_waiters(auth.database.connection(), 1, condition).await?;
            let (a2, c2, code2) = (auth.clone(), client.clone(), code.clone());
            let replay = tokio::spawn(async move { exchange_code_response(&a2, &c2, &code2).await });
            wait_for_database_lock_waiters(auth.database.connection(), 2, |_| true).await?;
            held.commit().await?;
            (cleanup.await??, replay.await??)
        } else {
            let (c, r) = tokio::join!(
                remove_expired_credentials(
                    &auth.database,
                    &auth.library,
                    auth.clock.as_ref(),
                    Duration::from_secs(7 * 86_400),
                ),
                exchange_code_response(&auth, &client, &code),
            );
            (c?, r?)
        };

        assert!(cleanup_res.agent_sign_ins <= 1);
        assert_oauth_invalid_grant(replay_res).await?;
        harness.clock.set(t0);
        assert_agent_listed(&auth, &cli_token, &[]).await?;
        assert!(resolve_agent(&parts, token(&agent)?).await?.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn concurrent_creating_code_exchanges_revalidate_after_stale_discovery() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let cli_token = token(&cli)?.to_owned();
        let account_id = token_sub(&cli)?;
        let (client, code) = register_and_authorize(&auth, &cli_token, "s9-agent").await?;

        let (r1, r2) = if let Some(observer) = db.observer.as_ref() {
            let held = hold_row(observer, "account", ("id", account_id), LockType::Update).await?;
            let (a1, c1, code1) = (auth.clone(), client.clone(), code.clone());
            let (a2, c2, code2) = (auth.clone(), client.clone(), code.clone());
            let ex1 = tokio::spawn(async move { exchange_code_response(&a1, &c1, &code1).await });
            let ex2 = tokio::spawn(async move { exchange_code_response(&a2, &c2, &code2).await });
            wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
                w.iter()
                    .all(|q| q.contains("\"account\"") && q.contains("FOR KEY SHARE"))
            })
            .await?;
            held.commit().await?;
            (ex1.await??, ex2.await??)
        } else {
            let (r1, r2) = tokio::join!(
                exchange_code_response(&auth, &client, &code),
                exchange_code_response(&auth, &client, &code),
            );
            (r1?, r2?)
        };

        let mut pair = [r1, r2];
        pair.sort_by_key(|res| res.status().as_u16());
        let [accepted, refused] = pair;
        let tokens = response_json(accepted, StatusCode::OK).await?;
        assert_oauth_invalid_grant(refused).await?;
        assert_agent_listed(&auth, &cli_token, &[]).await?;
        assert!(resolve_agent(&parts, token(&tokens)?).await?.is_none());
        assert_oauth_invalid_grant(
            refresh_oauth_response(&auth, &client, tokens["refresh_token"].as_str().unwrap())
                .await?,
        )
        .await
    })
    .await
}

#[tokio::test]
async fn refresh_reuse_window_returns_successor_within_ten_seconds_and_ends_owner_at_ten_seconds()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let browser = create_browser_session(&auth, "alice").await?;
        assert_family_reuse_window(
            (&harness, &auth, &parts),
            &browser,
            t0,
            None,
        )
        .await?;

        harness.clock.set(t0);
        let cli = cli_sign_in(&auth, "alice").await?;
        assert_family_reuse_window(
            (&harness, &auth, &parts),
            &cli,
            t0,
            Some("lorebay-cli"),
        )
        .await?;

        harness.clock.set(t0);
        let cli_live = cli_sign_in(&auth, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&auth, token(&cli_live)?, "r1-agent").await?;
        assert_family_reuse_window(
            (&harness, &auth, &parts),
            &agent,
            t0,
            Some(agent_client.as_str()),
        )
        .await
    })
    .await
}

async fn assert_family_reuse_window(
    (harness, auth, parts): (&AuthHarness, &AuthState, &Parts),
    initial: &Value,
    t0: SystemTime,
    client_id: Option<&str>,
) -> Result<()> {
    let r0 = initial["refresh_token"]
        .as_str()
        .context("missing r0")?
        .to_owned();
    let t1 = refresh_for_family(auth, client_id, &r0, StatusCode::OK).await?;
    let r1 = t1["refresh_token"].as_str().context("missing r1")?.to_owned();
    assert_ne!(r1, r0);

    harness.clock.set(t0 + Duration::from_secs(4));
    let t2 = refresh_for_family(auth, client_id, &r1, StatusCode::OK).await?;
    let r2 = t2["refresh_token"].as_str().context("missing r2")?.to_owned();
    assert_ne!(r2, r1);

    // Retry of R0 at 9.999s stays in R0's window and returns R1 (not R2) with fresh access.
    harness.clock.set(t0 + Duration::from_millis(9_999));
    let grace = refresh_for_family(auth, client_id, &r0, StatusCode::OK).await?;
    assert_eq!(grace["refresh_token"], r1);
    assert!(
        decode_claims_payload(token(&grace)?)?["iat"]
            .as_u64()
            .context("missing iat")?
            > decode_claims_payload(token(&t1)?)?["iat"]
                .as_u64()
                .context("missing t1 iat")?
    );
    assert_access_valid(parts, token(&grace)?, client_id).await?;

    // Retry did not slide R0's window: at 10.000s (and 10.001s on fresh rotation) R0 is late.
    harness.clock.set(t0 + Duration::from_millis(10_000));
    let expected_err = if client_id.is_some() {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::UNAUTHORIZED
    };
    refresh_for_family(auth, client_id, &r0, expected_err).await?;
    assert_access_invalid(parts, token(&t2)?, client_id).await?;
    refresh_for_family(auth, client_id, &r2, expected_err).await?;
    Ok(())
}

#[tokio::test]
async fn concurrent_refresh_retries_return_same_successor_without_revoking_owner() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let browser = create_browser_session(&auth, "alice").await?;
        let br0 = browser["refresh_token"].as_str().unwrap().to_owned();
        let (b1, b2) = tokio::join!(
            refresh_web_response(&auth, &br0),
            refresh_web_response(&auth, &br0),
        );
        let b1 = response_json(b1?, StatusCode::OK).await?;
        let b2 = response_json(b2?, StatusCode::OK).await?;
        assert_eq!(b1["refresh_token"], b2["refresh_token"]);
        assert_access_valid(&parts, token(&b1)?, None).await?;

        let cli = cli_sign_in(&auth, "alice").await?;
        let cr0 = cli["refresh_token"].as_str().unwrap().to_owned();
        let (c1, c2) = tokio::join!(
            refresh_web_response(&auth, &cr0),
            refresh_oauth_response(&auth, "lorebay-cli", &cr0),
        );
        let c1 = response_json(c1?, StatusCode::OK).await?;
        let c2 = response_json(c2?, StatusCode::OK).await?;
        assert_eq!(c1["refresh_token"], c2["refresh_token"]);
        assert_access_valid(&parts, token(&c1)?, Some("lorebay-cli")).await?;

        let (agent_client, agent) = agent_sign_in(&auth, token(&c1)?, "r2-agent").await?;
        let ar0 = agent["refresh_token"].as_str().unwrap().to_owned();
        let (a1, a2) = tokio::join!(
            refresh_oauth_response(&auth, &agent_client, &ar0),
            refresh_oauth_response(&auth, &agent_client, &ar0),
        );
        let a1 = response_json(a1?, StatusCode::OK).await?;
        let a2 = response_json(a2?, StatusCode::OK).await?;
        assert_eq!(a1["refresh_token"], a2["refresh_token"]);
        assert_access_valid(&parts, token(&a1)?, Some(agent_client.as_str())).await
    })
    .await
}

async fn refresh_for_family(
    auth: &AuthState,
    client_id: Option<&str>,
    refresh_token: &str,
    expected: StatusCode,
) -> Result<Value> {
    let response = match client_id {
        Some(client) => refresh_oauth_response(auth, client, refresh_token).await?,
        None => refresh_web_response(auth, refresh_token).await?,
    };
    response_json(response, expected).await
}

async fn assert_access_valid(parts: &Parts, bearer: &str, client_id: Option<&str>) -> Result<()> {
    match client_id {
        Some("lorebay-cli") | None => {
            assert!(verify_token(parts, bearer).await?.is_some());
        }
        Some(_) => {
            assert!(resolve_agent(parts, bearer).await?.is_some());
        }
    }
    Ok(())
}

async fn expire_agent_sign_in(state: &AuthState, refresh_token: &str) -> Result<()> {
    let tx = state.database.begin_write().await?;
    let when: chrono::DateTime<chrono::FixedOffset> = "1970-01-01T00:00:00+00:00".parse()?;
    let res = tx
        .execute(
            Query::update()
                .table(Alias::new("agent_sign_in"))
                .value(Alias::new("refresh_expires_at"), when)
                .and_where(Expr::col(Alias::new("refresh_token_hash")).eq(sha256_hex(refresh_token))),
        )
        .await?;
    state.database.commit_write(tx).await?;
    assert_eq!(res.rows_affected(), 1);
    Ok(())
}

async fn corrupt_encrypted_successor(state: &AuthState, old_refresh: &str) -> Result<()> {
    let tx = state.database.begin_write().await?;
    let res = tx
        .execute(
            Query::update()
                .table(Alias::new("refresh_token_history"))
                .value(Alias::new("encrypted_successor"), vec![0_u8; 32])
                .and_where(Expr::col(Alias::new("token_hash")).eq(sha256_hex(old_refresh))),
        )
        .await?;
    state.database.commit_write(tx).await?;
    assert_eq!(res.rows_affected(), 1);
    Ok(())
}

async fn run_cleanup(state: &AuthState) -> Result<lorebay_auth::RemovedCredentials> {
    Ok(remove_expired_credentials(
        &state.database,
        &state.library,
        state.clock.as_ref(),
        Duration::from_secs(7 * 86_400),
    )
    .await?)
}

async fn rotate_str(auth: &AuthState, client_id: Option<&str>, rt: &str) -> Result<(String, Value)> {
    let next = refresh_for_family(auth, client_id, rt, StatusCode::OK).await?;
    let next_rt = next["refresh_token"].as_str().context("missing next")?.to_owned();
    Ok((next_rt, next))
}

#[tokio::test]
async fn refresh_reuse_cross_client_and_endpoint_rules_preserve_in_grace_and_revoke_late()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let (org_a, org_b) = (past_org_id(1), past_org_id(2));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (auth, parts) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli_live = cli_sign_in(&auth, "alice").await?;
        let (other_client, _) = agent_sign_in(&auth, token(&cli_live)?, "r4-other").await?;

        let browser = create_browser_session(&auth, "alice").await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&auth, token(&cli_live)?, "r4-agent").await?;
        let target_agent = agent_sign_in(&auth, token(&cli_live)?, "r4-target").await?;

        let b0 = browser["refresh_token"].as_str().context("b0")?.to_owned();
        let (b1, _) = rotate_str(&auth, None, &b0).await?;
        let c0 = cli["refresh_token"].as_str().context("c0")?.to_owned();
        let (c1, _) = rotate_str(&auth, Some("lorebay-cli"), &c0).await?;
        let a0 = agent["refresh_token"].as_str().context("a0")?.to_owned();
        let (a1, _) = rotate_str(&auth, Some(&agent_client), &a0).await?;
        let ta0 = target_agent.1["refresh_token"].as_str().context("ta0")?.to_owned();
        let (ta1, _) = rotate_str(&auth, Some(&target_agent.0), &ta0).await?;

        harness.clock.set(t0 + Duration::from_secs(5));
        assert_cross_client_and_endpoint_grace_preserves_owner(
            (&auth, &parts),
            (&b0, &b1, &c0, &c1),
            (&agent_client, &other_client, &a0, &a1),
        )
        .await?;

        harness.clock.set(t0 + Duration::from_secs(10));
        // Wrong target_tenant preserves even on late reuse.
        let bad_target = auth_request(
            &auth,
            Method::POST,
            &format!("/oauth/token?target_tenant={org_b}"),
            json!({
                "grant_type": "refresh_token",
                "client_id": target_agent.0,
                "refresh_token": ta0,
                "resource": "http://127.0.0.1:8080/api/namespaces/org-b/mcp",
            }),
            None,
        )
        .await?;
        assert_eq!(bad_target.status(), StatusCode::BAD_REQUEST);
        refresh_for_family(&auth, Some(&target_agent.0), &ta1, StatusCode::OK).await?;

        assert_cross_client_and_endpoint_late_revokes_owner(
            (&auth, &parts),
            (&b0, &b1, &c0, &c1),
            (&agent_client, &other_client, &a0, &a1),
        )
        .await
    })
    .await
}

async fn assert_cross_client_and_endpoint_grace_preserves_owner(
    (auth, parts): (&AuthState, &Parts),
    (b0, b1, c0, c1): (&str, &str, &str, &str),
    (agent_client, other_client, a0, a1): (&str, &str, &str, &str),
) -> Result<()> {
    let ext_b = auth_request_on_listener(
        auth,
        ListenerKind::Public,
        (Method::POST, "/sign-in/refresh"),
        json!({ "refresh_token": b0 }),
        None,
    )
    .await?;
    assert_eq!(ext_b.status(), StatusCode::UNAUTHORIZED);
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", b0).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, c0).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", a0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, other_client, a0).await?).await?;
    assert_eq!(refresh_web_response(auth, a0).await?.status(), StatusCode::UNAUTHORIZED);

    let (_, b_tok) = rotate_str(auth, None, b1).await?;
    assert_access_valid(parts, token(&b_tok)?, None).await?;
    let (_, c_tok) = rotate_str(auth, Some("lorebay-cli"), c1).await?;
    assert_access_valid(parts, token(&c_tok)?, Some("lorebay-cli")).await?;
    let (_, a_tok) = rotate_str(auth, Some(agent_client), a1).await?;
    assert_access_valid(parts, token(&a_tok)?, Some(agent_client)).await
}

async fn assert_cross_client_and_endpoint_late_revokes_owner(
    (auth, parts): (&AuthState, &Parts),
    (b0, b1, c0, c1): (&str, &str, &str, &str),
    (agent_client, other_client, a0, a1): (&str, &str, &str, &str),
) -> Result<()> {
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", b0).await?).await?;
    assert_eq!(refresh_web_response(auth, b1).await?.status(), StatusCode::UNAUTHORIZED);

    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, c0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", c1).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, other_client, a0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, a1).await?).await?;
    let _ = parts;
    Ok(())
}

#[tokio::test]
async fn refresh_grace_refuses_dead_or_expired_owners_and_ignores_expired_history() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let browser = create_browser_session(&auth, "alice").await?;
        let b0 = browser["refresh_token"].as_str().context("b0")?.to_owned();
        let (b1, bt1) = rotate_str(&auth, None, &b0).await?;
        assert_eq!(
            auth_request(&auth, Method::DELETE, "/sign-in", json!({}), Some(token(&bt1)?))
                .await?
                .status(),
            StatusCode::OK
        );
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_eq!(refresh_web_response(&auth, &b0).await?.status(), StatusCode::UNAUTHORIZED);
        assert_access_invalid(&parts, token(&bt1)?, None).await?;
        assert_eq!(refresh_web_response(&auth, &b1).await?.status(), StatusCode::UNAUTHORIZED);

        harness.clock.set(t0);
        let cli = cli_sign_in(&auth, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&auth, token(&cli)?, "r5-agent").await?;
        let a0 = agent["refresh_token"].as_str().context("a0")?.to_owned();
        let (a1, _) = rotate_str(&auth, Some(&agent_client), &a0).await?;
        expire_agent_sign_in(&auth, &a1).await?;
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &agent_client, &a0).await?).await?;

        // Expired old history token does not end a refreshed owner whose expiry extended past it.
        harness.clock.set(t0);
        let cli2 = cli_sign_in(&auth, "alice").await?;
        let r0 = cli2["refresh_token"].as_str().context("r0")?.to_owned();
        let (r1, _) = rotate_str(&auth, Some("lorebay-cli"), &r0).await?;
        harness.clock.set(t0 + Duration::from_secs(20 * 86_400));
        let (r2, _) = rotate_str(&auth, Some("lorebay-cli"), &r1).await?;
        harness.clock.set(t0 + Duration::from_secs(31 * 86_400));
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &r0).await?).await?;
        rotate_str(&auth, Some("lorebay-cli"), &r2).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn cleanup_preserves_grace_successor_until_ten_seconds_and_keeps_late_reuse_detection()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let browser = create_browser_session(&auth, "alice").await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&auth, token(&cli)?, "r6-agent").await?;
        let b0 = browser["refresh_token"].as_str().context("b0")?.to_owned();
        let (b1, _) = rotate_str(&auth, None, &b0).await?;
        let c0 = cli["refresh_token"].as_str().context("c0")?.to_owned();
        let (c1, _) = rotate_str(&auth, Some("lorebay-cli"), &c0).await?;
        let a0 = agent["refresh_token"].as_str().context("a0")?.to_owned();
        let (a1, _) = rotate_str(&auth, Some(&agent_client), &a0).await?;

        harness.clock.set(t0 + Duration::from_millis(9_999));
        run_cleanup(&auth).await?;
        assert_eq!(rotate_str(&auth, None, &b0).await?.0, b1);
        assert_eq!(rotate_str(&auth, Some("lorebay-cli"), &c0).await?.0, c1);
        assert_eq!(rotate_str(&auth, Some(&agent_client), &a0).await?.0, a1);

        harness.clock.set(t0 + Duration::from_millis(10_000));
        run_cleanup(&auth).await?;
        assert_eq!(refresh_web_response(&auth, &b0).await?.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(refresh_web_response(&auth, &b1).await?.status(), StatusCode::UNAUTHORIZED);
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &c0).await?).await?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &c1).await?).await?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &agent_client, &a0).await?).await?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &agent_client, &a1).await?).await?;

        // An un-replayed rotated row has its successor nulled at 10s, then deletes past 30d.
        harness.clock.set(t0);
        let cli2 = cli_sign_in(&auth, "alice").await?;
        let x0 = cli2["refresh_token"].as_str().context("x0")?.to_owned();
        let (x1, _) = rotate_str(&auth, Some("lorebay-cli"), &x0).await?;
        harness.clock.set(t0 + Duration::from_secs(10));
        run_cleanup(&auth).await?;
        harness.clock.set(t0 + Duration::from_secs(31 * 86_400));
        let cleaned = run_cleanup(&auth).await?;
        assert!(cleaned.refresh_token_history >= 1);
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &x1).await?).await
    })
    .await
}

#[tokio::test]
async fn refresh_successor_persists_across_state_restart_and_corrupt_ciphertext_fails_500_without_ending_owner()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let cli = cli_sign_in(&auth, "alice").await?;
        let r0 = cli["refresh_token"].as_str().context("r0")?.to_owned();
        let (r1, _) = rotate_str(&auth, Some("lorebay-cli"), &r0).await?;

        let restarted =
            AuthHarness::open_with(db, Some(harness.key_file.clone()), default_bases()?, None, None)
                .await?;
        restarted.clock.set(t0 + Duration::from_secs(2));
        let (grace_rt, _) = rotate_str(&restarted.state, Some("lorebay-cli"), &r0).await?;
        assert_eq!(grace_rt, r1);

        corrupt_encrypted_successor(&auth, &r0).await?;
        let err = refresh_oauth_response(&auth, "lorebay-cli", &r0).await?;
        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        rotate_str(&auth, Some("lorebay-cli"), &r1).await?;
        Ok(())
    })
    .await
}

async fn assert_access_invalid(parts: &Parts, bearer: &str, client_id: Option<&str>) -> Result<()> {
    match client_id {
        Some("lorebay-cli") => assert!(verify_token(parts, bearer).await?.is_none()),
        None => assert!(verify_token(parts, bearer).await.is_err()),
        Some(_) => assert!(resolve_agent(parts, bearer).await?.is_none()),
    }
    Ok(())
}
