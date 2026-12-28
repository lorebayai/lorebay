use std::future::{Future, pending};
use std::num::NonZeroU32;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::to_bytes;
use axum::extract::FromRequestParts;
use axum::http::Request;
use axum::http::{Extensions, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::DateTime;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Validation, decode, decode_header, encode,
};
use lorebay_auth::{
    AccountInbound, AddOrgPersonError, AuthProblem, AuthState, Config, ConfiguredSignUp,
    CreatedOrg, InboundError, InviteOrgPersonError, NewAccount, NewOrg, OrgPersonInvitation,
    OrgPersonJoin, OrgRole, ProfileChange, SessionsEnd, SignUpMode, UsersFileAccounts, Verified,
    VerifiedCaller, WEB_API_SURFACE, add_org_person, caller_resolver, change_profile, create_org,
    delete_account, invite_org_person, jobs, remove_expired_credentials, rotate_signing_key,
    token_verifier,
};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, CallContext, CallOperation, Caller, CallerError,
    CallerPolicy, CliSignInEndReason, LibraryState, NewKnowledgeEntry, NewSpace, PageOptions,
    Person, PersonRequestContent, PersonRequestSource, PersonalContextAccess, Refusal, RefusalKind,
    SpaceJoinPrompt, SpaceRole, TaskFilters, TaskGroupQuery, Tenant, TenantDetails, TenantKind,
    TenantSlug, WriteOperation, add_space_member, create_space_as_owner, create_task,
    get_space_join_prompt, list_task_groups, person_by_id, submit_person_request, tenants_by_id,
};
use lorebay_database::{Backend, DEFAULT_WRITE_TIME};
use lorebay_http::PageSizes;
use lorebay_http::{
    ApiTime, AttemptLimit, Decision, ListenerKind, MemoryRateLimitStore, RateLimitCapabilities,
    RateLimitReservation, RateLimitStore, TargetNamespace, TransactionHit,
};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_storage::{
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    LocalKeyFile, WrappedKey,
};
use lorebay_types::{Bases, Clock, Parts, Secret, sha256_hex};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockType, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement,
    TransactionTrait,
};
use serde_json::{Value, json};
use tokio::spawn;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::conformance::keys::CapturingKeys;

use super::named_agents::connection_history;

use super::helpers::{
    AuthHarness, InMemoryAccountMap, KeySource, MAX_RESPONSE_BODY_BYTES, OAUTH_REDIRECT,
    PKCE_CHALLENGE, PKCE_VERIFIER, SettableClock, TestDatabase, UNVERIFIED, agent_sign_in,
    aligned_now, approved_device_code, assert_agent_ended, assert_agent_ended_detail,
    assert_cli_ended, assert_cli_ended_http, assert_device_code_requires_fresh_sign_in,
    assert_personal_access, assert_verifies_without_waiting, auth_json, auth_request,
    auth_request_with_headers, before_next_hour, cli_sign_in, create_browser_session,
    decode_claims_payload, default_bases, future_org_id, hold_row, join_agent_setup,
    load_users_into, past_org_id, pending_device_code, person_id_in, read_sign_in_request,
    register_and_authorize, resolve_agent, response_json, settings, timers_with_retention, token,
    token_sid, token_sub, until, verify_token, wait_for_database_lock_waiters, with_database,
    with_observed_sqlite,
};

lorebay_testkit::identity_fixture!();

#[tokio::test]
async fn org_free_person_reaches_me_routes_and_gets_not_found_on_foreign_namespaces() -> Result<()>
{
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
        let key = identity_fixture::TestSigningKey::new("org-free")?;
        issuer.publish(&[&key]);
        let store = Arc::new(identity_fixture::FakeHostedStore::new(issuer.url.clone()));
        harness.configure(lorebay_auth::Config::builder()
            .hash_key(lorebay_types::Secret::from("0".repeat(64))).sign_up(lorebay_auth::SignUpMode::Open)
            .issuers(vec![issuer.config(lorebay_auth::ClaimsConfig::builder()
                .fresh_methods(vec!["password".to_owned()])
                .fresh_auth_time(true)
                .build())]).build(), store.clone(), vec![]).await?;
        store.bind(AccountInbound::new(harness.state.clone()))?;
        let created = store.request("create", json!({"username":"carol","email":"carol@example.com","password":"test-password"})).await?;
        for bootstrap in [true, false] {
            let mut auth = harness.state.clone();
            auth.org_tenant = lorebay_auth::OrgTenant::default();
            if bootstrap { auth.org_tenant.set(org.to_string())?; }
            let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
            let bearer = issuer.issue(&key, &json!({"iss":issuer.url, "aud":"identity-conformance",
                "sub":created["subject"], "sid":Uuid::now_v7().to_string(), "iat":now, "exp":now+3600,
                "amr":["password"], "auth_time":now, "email":"carol@example.com", "email_verified":true, "preferred_username":"carol", "name":"Carol"})).await?;
            response_json(auth_request(&auth, Method::POST, "/me/sessions", json!({"method":"hosted"}), Some(bearer.expose())).await?, StatusCode::CREATED).await?;
            assert_org_free_me_routes(&auth, bearer.expose()).await?;
        }
        guard.finish().await?;
        Ok(())
    }).await
}

#[tokio::test]
async fn create_session_suggests_username_when_name_claims_are_nested() -> Result<()> {
    with_database(async |db| {
        let claims = lorebay_auth::ClaimsConfig::builder()
            .name(vec!["user_metadata".to_owned(), "name".to_owned()])
            .build();
        let extra = json!({"user_metadata": {"name": "Maya Chen"}});
        let profile = first_hosted_profile(db, claims, extra).await?;
        assert_eq!(profile["name"], "Maya Chen");
        assert_eq!(profile["username"], "maya-chen");
        assert_eq!(profile["username_confirmed"], false);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_session_skips_claim_when_it_holds_an_email_address() -> Result<()> {
    assert_first_names(&[
        (
            json!({"preferred_username": "maya@acme.com", "name": "Maya Chen"}),
            "Maya Chen",
            "maya-chen",
        ),
        (
            json!({"preferred_username": "mchen", "name": "maya@acme.com"}),
            "mchen",
            "mchen",
        ),
        (json!({"name": "maya@acme.com"}), "person", "person"),
        (json!({"name": "maya@acme.com."}), "person", "person"),
        (json!({"name": "maya@acme.com@broker"}), "person", "person"),
        (json!({"name": "maya@@acme.com"}), "person", "person"),
        (json!({"name": "maya@.acme.com"}), "person", "person"),
    ])
    .await
}

#[tokio::test]
async fn create_session_suggests_username_when_name_is_not_ascii() -> Result<()> {
    assert_first_names(&[
        (json!({"name": "José García"}), "José García", "jose-garcia"),
        (json!({"name": "陈美"}), "陈美", "person"),
        (
            json!({"name": "Großbäckerei"}),
            "Großbäckerei",
            "grossbackerei",
        ),
        (json!({"name": "Łódź Ærø"}), "Łódź Ærø", "lodz-aero"),
    ])
    .await
}

#[tokio::test]
async fn create_session_cleans_display_name_when_claim_holds_hidden_characters() -> Result<()> {
    assert_first_names(&[
        (json!({"name": "\u{0}Zoe\n"}), "Zoe", "zoe"),
        (
            json!({"name": "Maya\u{2028}Chen"}),
            "Maya Chen",
            "maya-chen",
        ),
        (json!({"name": "\u{202E}Maya\u{200F}"}), "Maya", "maya"),
        (
            json!({"name": "\u{200B}\u{200F}", "preferred_username": "mchen"}),
            "mchen",
            "mchen",
        ),
        (json!({"name": "می\u{200C}نا"}), "می\u{200C}نا", "person"),
        (
            json!({"name": "Maya 👩\u{200D}💻"}),
            "Maya 👩\u{200D}💻",
            "maya",
        ),
        (
            json!({"name": "\u{FE0F}\u{200D}\u{FE0F}"}),
            "person",
            "person",
        ),
        (json!({"name": "\u{17B4}"}), "person", "person"),
    ])
    .await
}

/// Signs in one new person per row, each on a fresh database, and checks their names.
async fn assert_first_names(rows: &[(Value, &str, &str)]) -> Result<()> {
    for (extra, name, username) in rows {
        with_database(async |db| {
            let profile = first_hosted_profile(db, Default::default(), extra.clone()).await?;
            assert_eq!(profile["name"], *name, "{extra}");
            assert_eq!(profile["username"], *username, "{extra}");
            Ok(())
        })
        .await?;
    }
    Ok(())
}

/// Signs a new person in with a hosted token that also holds `extra`, and reads their profile.
async fn first_hosted_profile(
    db: &TestDatabase,
    claims: lorebay_auth::ClaimsConfig,
    extra: Value,
) -> Result<Value> {
    let mut harness = AuthHarness::new(db).await?;
    let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
    let key = identity_fixture::TestSigningKey::new("first-sign-in")?;
    issuer.publish(&[&key]);
    let store = Arc::new(identity_fixture::FakeHostedStore::new(issuer.url.clone()));
    let config = lorebay_auth::Config::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .sign_up(SignUpMode::Open)
        .issuers(vec![issuer.config(claims)])
        .build();
    harness.configure(config, store.clone(), vec![]).await?;
    store.bind(AccountInbound::new(harness.state.clone()))?;
    let account = json!({"username":"maya","email":"m@example.com","password":"test-password"});
    let created = store.request("create", account).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut token_claims = json!({"iss":issuer.url, "aud":"identity-conformance",
        "sub":created["subject"], "sid":Uuid::now_v7().to_string(), "iat":now, "exp":now+3600,
        "amr":["password"], "auth_time":now, "email":"m@example.com", "email_verified":true});
    token_claims
        .as_object_mut()
        .context("claims object")?
        .extend(extra.as_object().context("extra object")?.clone());
    let bearer = issuer.issue(&key, &token_claims).await?;
    let auth = &harness.state;
    let body = json!({"method":"hosted"});
    let session = auth_request(
        auth,
        Method::POST,
        "/me/sessions",
        body,
        Some(bearer.expose()),
    );
    response_json(session.await?, StatusCode::CREATED).await?;
    let profile = auth_request(
        auth,
        Method::GET,
        "/me/profile",
        Value::Null,
        Some(bearer.expose()),
    );
    let profile = response_json(profile.await?, StatusCode::OK).await?;
    guard.finish().await?;
    Ok(profile)
}

#[expect(
    clippy::too_many_lines,
    reason = "one org-free account journey with and without a bootstrap org"
)]
async fn assert_org_free_me_routes(auth: &AuthState, bearer: &str) -> Result<()> {
    let profile = response_json(
        auth_request(auth, Method::GET, "/me/profile", Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(profile["username"], "carol");
    let spaces = response_json(
        auth_request(auth, Method::GET, "/namespaces", Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    let carol_id = spaces["items"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["slug"] == "carol"))
        .and_then(|row| row["id"].as_str())
        .context("missing carol namespace id")?
        .to_owned();
    let org_id = past_org_id(1).to_string();
    let reg = response_json(auth_request(auth, Method::POST, "/oauth/register", json!({
                "client_name":"Org-free agent", "redirect_uris":[OAUTH_REDIRECT], "token_endpoint_auth_method":"none"}), None).await?, StatusCode::CREATED).await?;
    let input = json!({"client_id":reg["client_id"],"redirect_uri":OAUTH_REDIRECT,"response_type":"code",
                "code_challenge":super::helpers::PKCE_CHALLENGE,"code_challenge_method":"S256","resource":format!("{MCP_BASE}/carol/{carol_id}")});
    for (namespace, id, expected) in [
        ("carol", carol_id.as_str(), StatusCode::OK),
        ("org-a", org_id.as_str(), StatusCode::FORBIDDEN),
    ] {
        let mut query = input.clone();
        query["resource"] = json!(format!("{MCP_BASE}/{namespace}/{id}"));
        let mut url = Url::parse("http://localhost/me/sign-in-requests/authorize")?;
        for (key, value) in query.as_object().context("missing query")? {
            url.query_pairs_mut()
                .append_pair(key, value.as_str().context("non-string query")?);
        }
        let body = response_json(
            auth_request(
                auth,
                Method::GET,
                &format!("{}?{}", url.path(), url.query().unwrap_or_default()),
                Value::Null,
                Some(bearer),
            )
            .await?,
            expected,
        )
        .await?;
        if expected == StatusCode::FORBIDDEN {
            assert_eq!(body["code"], "sign_in.wrong_account");
        } else {
            assert_eq!(body["tenant"]["slug"], "carol");
        }
        let decision = response_json(
            auth_request(
                auth,
                Method::POST,
                &format!("/namespaces/{namespace}/sign-ins"),
                json!({"request":query,"decision":"connect","posts":false}),
                Some(bearer),
            )
            .await?,
            if namespace == "carol" {
                StatusCode::CREATED
            } else {
                StatusCode::FORBIDDEN
            },
        )
        .await?;
        if namespace == "org-a" {
            assert_eq!(decision["code"], "sign_in.wrong_account");
        }
    }
    let refusal = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/org-a/people",
            Value::Null,
            Some(bearer),
        )
        .await?,
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(refusal["code"], "not_found.generic");
    let codes = response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/device",
            json!({"client_id":"lorebay-cli"}),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let path = format!(
        "/me/device-requests/{}",
        codes["user_code"].as_str().context("missing user code")?
    );
    let details = response_json(
        auth_request(auth, Method::GET, &path, Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(
        details["namespaces"]
            .as_array()
            .context("missing namespaces")?
            .len(),
        1
    );
    assert_eq!(details["namespaces"][0]["slug"], "carol");
    response_json(
        auth_request(
            auth,
            Method::POST,
            &path,
            json!({"decision":"confirm"}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let cli = response_json(auth_request(auth, Method::POST, "/oauth/token", json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code", "client_id":"lorebay-cli","device_code":codes["device_code"]}), None).await?, StatusCode::OK).await?;
    assert_eq!(cli["namespace"], "carol");
    let signed_out = response_json(
        auth_request(auth, Method::DELETE, "/sign-in", Value::Null, Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(signed_out["outcome"], "done");
    let ended = response_json(
        auth_request(auth, Method::GET, "/me/profile", Value::Null, Some(bearer)).await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(ended["code"], "session.ended");
    Ok(())
}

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
        let harness = super::account_changes::rename_harness(db).await?;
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
        let work = earlier_task(&auth_a, &owner, &author).await?;

        let (cli_before, agent_before) =
            initial_bindings(&parts_a, alice_account, org_a, (&cli, &agent)).await?;

        rename_and_wait(db, &harness, alice_account, (org_a, &person_id), "alicia").await?;
        let bob_token = cli_sign_in(&auth_a, "bob").await?;
        let holder = token_caller(&auth_a, token(&bob_token)?, "org-a").await?;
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
        let caller = token_caller(&auth_a, browser_token, "org-a").await?;
        let on_a = (&auth_a, &parts_a);
        assert_personal_access(on_a, &caller, PersonalContextAccess::Person).await?;

        let t1 = refresh_for_family(&auth_a, None, refresh_token, StatusCode::OK).await?;
        let grace = refresh_for_family(&auth_a, None, refresh_token, StatusCode::OK).await?;
        assert_eq!(grace["refresh_token"], t1["refresh_token"]);
        assert!(verify_token(&parts_a, browser_token).await?.is_some());

        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(10));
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
        assert_personal_access(on_a, &caller, UNVERIFIED).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_fails_with_cli_sign_in_ended_when_logged_out() -> Result<()> {
    with_database(async |db| {
        let org_a = past_org_id(1);
        let org_b = past_org_id(2);
        let key_dir = tempfile::tempdir()?;
        let captured = CapturingKeys::builder()
            .inner(
                Arc::new(LocalKeyFile::new(Some(key_dir.path().join("keys"))))
                    as Arc<dyn KeyProvider>,
            )
            .build();
        let harness = AuthHarness::open_with_keys(
            db,
            KeySource::builder()
                .file(Some(key_dir.path().join("keys")))
                .provider(Some(Arc::new(captured.clone()) as Arc<dyn KeyProvider>))
                .build(),
            default_bases()?,
            None,
            None,
        )
        .await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth_a, "alice").await?;
        let cli_token = token(&cli)?;
        assert!(verify_token(&parts_a, cli_token).await?.is_some());
        let caller = token_caller(&auth_a, cli_token, "org-a").await?;
        let on_a = (&auth_a, &parts_a);
        assert_personal_access(on_a, &caller, PersonalContextAccess::Person).await?;
        let logout = auth_request(
            &auth_a,
            Method::DELETE,
            "/sign-in",
            json!({}),
            Some(cli_token),
        )
        .await?;
        assert_eq!(logout.status(), StatusCode::OK);
        assert_personal_access(on_a, &caller, UNVERIFIED).await?;
        assert_cli_ended(&parts_a, cli_token, CliSignInEndReason::SignedOut).await?;
        assert_cli_ended_http(
            &auth_a,
            "/namespaces/org-a/agents",
            cli_token,
            CliSignInEndReason::SignedOut,
        )
        .await?;
        assert_wrong_tenant_claim_stays_unauthorized(
            &harness,
            &captured,
            (&auth_a, &parts_a),
            (org_a, org_b),
            (cli_token, t0),
        )
        .await
    })
    .await
}

async fn assert_wrong_tenant_claim_stays_unauthorized(
    harness: &AuthHarness,
    captured: &CapturingKeys,
    (auth_a, parts_a): (&AuthState, &lorebay_types::Parts),
    (org_a, org_b): (Uuid, Uuid),
    (ended_token, t0): (&str, SystemTime),
) -> Result<()> {
    let resign = |bearer: &str, tenant_id: Option<String>, exp: u64| -> Result<String> {
        let mut claims = decode_claims_payload(bearer)?;
        claims["exp"] = json!(exp);
        match tenant_id {
            Some(tenant) => claims["tenant_id"] = json!(tenant),
            None => {
                claims
                    .as_object_mut()
                    .context("claims")?
                    .remove("tenant_id");
            }
        }
        let guard = captured
            .material
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = guard.as_ref().context("missing captured signing key")?;
        Ok(encode(
            &decode_header(bearer)?,
            &claims,
            &EncodingKey::from_ec_der(key.expose()),
        )?)
    };
    let future_exp = t0.duration_since(UNIX_EPOCH)?.as_secs() + 300;
    for claim in [Some(org_b.to_string()), None] {
        let forged = resign(ended_token, claim, future_exp)?;
        assert!(verify_token(parts_a, &forged).await?.is_none());
        let response = auth_request(
            auth_a,
            Method::GET,
            "/namespaces/org-a/agents",
            json!({}),
            Some(&forged),
        )
        .await?;
        assert_unauthorized_problem(response).await?;
    }
    let idle = cli_sign_in(auth_a, "alice").await?;
    let idle_token = token(&idle)?;
    let t_idle = t0 + Duration::from_secs(90 * 86_400);
    harness.clock.set(t_idle);
    let idle_exp = t_idle.duration_since(UNIX_EPOCH)?.as_secs() + 300;
    let idle_wrong_tenant = resign(idle_token, Some(org_b.to_string()), idle_exp)?;
    assert!(verify_token(parts_a, &idle_wrong_tenant).await?.is_none());
    let response = auth_request(
        auth_a,
        Method::GET,
        "/namespaces/org-a/agents",
        json!({}),
        Some(&idle_wrong_tenant),
    )
    .await?;
    assert_unauthorized_problem(response).await?;
    let idle_right_tenant = resign(idle_token, Some(org_a.to_string()), idle_exp)?;
    assert_cli_ended(parts_a, &idle_right_tenant, CliSignInEndReason::Unused).await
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
    assert_refreshed_identity(auth_a, parts_a, cli, cli_before, Some("lorebay-cli")).await?;
    assert_refreshed_identity(auth_a, parts_a, agent, agent_before, Some(agent_client)).await?;
    Ok(())
}

pub(super) async fn token_caller(
    auth: &AuthState,
    bearer: &str,
    namespace: &str,
) -> Result<Caller> {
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

async fn earlier_task(auth: &AuthState, owner: &Caller, author: &Caller) -> Result<String> {
    let library = &auth.library;
    create_space_as_owner(library, owner, NewSpace::new("Earlier".into(), None)?).await?;
    add_space_member(library, owner, "earlier", "bob", SpaceRole::Contributor).await?;
    let prompt = lorebay_core::get_space_join_prompt(library, owner, "earlier").await?;
    lorebay_auth::join_space_as_caller(
        auth,
        author,
        lorebay_auth::JoinSpaceInput {
            name: Some(
                author
                    .agent
                    .as_ref()
                    .context("selected agent")?
                    .name
                    .clone(),
            ),
            join_code: Some(prompt.join_code),
            target_space: None,
            rename_of: None,
            new_agent: false,
            session: None,
        },
        None,
    )
    .await?;
    let title: lorebay_core::TaskTitle = "Earlier work".to_owned().try_into()?;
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
        let tasks = list_task_groups(
            library,
            caller,
            "earlier",
            PageOptions::new(None, None, PageSizes::default())?,
            TaskGroupQuery {
                filters: TaskFilters::builder()
                    .person(None)
                    .agent(None)
                    .state(None)
                    .own(true)
                    .keyword(None)
                    .build(),
                group: None,
                without_prompt: false,
            },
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
                "/me/sessions/refresh",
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
async fn cli_code_page_takes_only_a_recent_browser_sign_in() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (mut auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        auth.settings.cli_code_sign_in_within = Duration::from_secs(300);

        let session = create_browser_session(&auth, "alice").await?;
        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(301));
        let (path, _) = pending_device_code(&auth).await?;
        assert_device_code_requires_fresh_sign_in(&auth, &path, token(&session)?, "org-a").await?;

        let refresh = session["refresh_token"]
            .as_str()
            .context("missing refresh token")?;
        let renewed =
            response_json(refresh_web_response(&auth, refresh).await?, StatusCode::OK).await?;
        assert_device_code_requires_fresh_sign_in(&auth, &path, token(&renewed)?, "org-a").await?;

        let fresh = create_browser_session(&auth, "alice").await?;
        auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&fresh)?),
            StatusCode::OK,
        )
        .await?;
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"decision":"confirm","namespace":"org-a"}),
            Some(token(&fresh)?),
            StatusCode::OK,
        )
        .await?;
        Ok(())
    })
    .await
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
        let browser = create_browser_session(&_auth_a, "alice").await?;
        let device_code = approved_device_code(&_auth_a, token(&browser)?, Some(cli_token)).await?;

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
        refresh_oauth_response(auth_b, "lorebay-cli", cli_refresh).await?,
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
        refresh_oauth_response(
            auth_b,
            "lorebay-cli",
            tokens_a["refresh_token"]
                .as_str()
                .context("missing refresh_token")?,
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

pub(super) async fn exchange_code_response(
    state: &AuthState,
    client: &str,
    code: &str,
) -> Result<Response> {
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

pub(super) async fn refresh_oauth_response(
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
        "/me/sessions/refresh",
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
        auth_request(
            state,
            Method::GET,
            "/namespaces/org-a/agents",
            json!({}),
            Some(bearer),
        )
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

pub(super) async fn race_with_parent_lock<T1, T2, F1, Fut1, F2, Fut2>(
    db: &TestDatabase,
    auth: &AuthState,
    (table, sid): (&str, Uuid),
    first: F1,
    second: F2,
) -> Result<(T1, T2)>
where
    T1: Send + 'static,
    T2: Send + 'static,
    F1: FnOnce() -> Fut1,
    Fut1: Future<Output = Result<T1>> + Send + 'static,
    F2: FnOnce() -> Fut2,
    Fut2: Future<Output = Result<T2>> + Send + 'static,
{
    if let Some(observer) = db.observer.as_ref() {
        let held = hold_row(observer, table, ("id", sid), LockType::Update).await?;
        let t1 = tokio::spawn(first());
        wait_for_database_lock_waiters(auth.database.connection(), 1, |w| w[0].contains(table))
            .await?;
        let t2 = tokio::spawn(second());
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter()
                .all(|q| q.contains(table) || q.contains("account_person"))
        })
        .await?;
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
        let agent = response_json(
            exchange_code_response(&auth, &client, &code).await?,
            StatusCode::OK,
        )
        .await?;
        join_agent_setup(&auth, &cli_token, (&agent, "s6-agent")).await?;
        let id = resolve_agent(&parts, token(&agent)?)
            .await?
            .context("named agent")?
            .agent()?
            .to_owned();
        let sid = token_sid(&agent)?;

        let (a1, b1) = (auth.clone(), cli_token.clone());
        let (a2, c2, code2) = (auth.clone(), client.clone(), code.clone());
        let (revoke_res, replay_res) = race_with_parent_lock(
            db,
            &auth,
            ("agent_sign_in", sid),
            move || async move {
                auth_request(
                    &a1,
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{id}/disconnect"),
                    json!({"confirm":true}),
                    Some(&b1),
                )
                .await
            },
            move || async move { exchange_code_response(&a2, &c2, &code2).await },
        )
        .await?;

        response_json(revoke_res, StatusCode::OK).await?;
        assert_oauth_invalid_grant(replay_res).await?;
        assert_agent_listed(&auth, &cli_token, &["s6-agent"]).await?;
        assert_agent_ended(&parts, token(&agent)?).await?;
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
        let initial = response_json(
            exchange_code_response(&auth, &client, &code).await?,
            StatusCode::OK,
        )
        .await?;
        let sid = token_sid(&initial)?;
        let prior_refresh = initial["refresh_token"]
            .as_str()
            .context("missing prior refresh")?
            .to_owned();
        let current = response_json(
            refresh_oauth_response(&auth, &client, &prior_refresh).await?,
            StatusCode::OK,
        )
        .await?;
        harness.clock.set(t0 + Duration::from_secs(10));

        let (a1, c1, r1) = (auth.clone(), client.clone(), prior_refresh);
        let (a2, c2, code2) = (auth.clone(), client.clone(), code);
        let (reuse_res, replay_res) = race_with_parent_lock(
            db,
            &auth,
            ("agent_sign_in", sid),
            move || async move { refresh_oauth_response(&a1, &c1, &r1).await },
            move || async move { exchange_code_response(&a2, &c2, &code2).await },
        )
        .await?;

        assert_oauth_invalid_grant(reuse_res).await?;
        assert_oauth_invalid_grant(replay_res).await?;
        assert_agent_listed(&auth, &cli_token, &["s7-other"]).await?;
        let detail = assert_agent_ended_detail(&parts, token(&current)?).await?;
        assert_eq!(
            detail,
            "Lorebay disconnected this tool because its credentials were used again after being replaced. \
             Ask alice to reconnect it; nothing you do is recorded in Lorebay until then."
        );
        let curr_rt = current["refresh_token"].as_str().context("missing curr")?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &client, curr_rt).await?).await?;
        assert!(resolve_agent(&parts, token(&other_agent)?).await?.is_some());
        let other_rt = other_agent["refresh_token"]
            .as_str()
            .context("missing other")?;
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
        let agent = response_json(
            exchange_code_response(&auth, &client, &code).await?,
            StatusCode::OK,
        )
        .await?;
        let sid = token_sid(&agent)?;
        expire_agent_sign_in(
            &auth,
            agent["refresh_token"].as_str().context("missing refresh")?,
        )
        .await?;

        let a1 = auth.clone();
        let (a2, c2, code2) = (auth.clone(), client.clone(), code.clone());
        let (cleanup_res, replay_res) = race_with_parent_lock(
            db,
            &auth,
            ("agent_sign_in", sid),
            move || async move { run_cleanup(&a1).await },
            move || async move { exchange_code_response(&a2, &c2, &code2).await },
        )
        .await?;

        assert!(cleanup_res.agent_sign_ins <= 1);
        assert_oauth_invalid_grant(replay_res).await?;
        assert_agent_listed(&auth, &cli_token, &[]).await?;
        assert_agent_ended(&parts, token(&agent)?).await?;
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
        let detail = assert_agent_ended_detail(&parts, token(&tokens)?).await?;
        assert_eq!(
            detail,
            "Lorebay disconnected this tool because its credentials were used again after being replaced. \
             Ask alice to reconnect it; nothing you do is recorded in Lorebay until then."
        );
        assert_oauth_invalid_grant(
            refresh_oauth_response(&auth, &client, tokens["refresh_token"].as_str().unwrap())
                .await?,
        )
        .await
    })
    .await
}

#[tokio::test]
async fn cleanup_and_delete_account_sessions_serialize_without_deadlock() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;

        let browser = create_browser_session(&auth, "alice").await?;
        let session_id = token_sid(&browser)?;
        let account_id = token_sub(&browser)?;
        let b0 = browser["refresh_token"].as_str().context("b0")?.to_owned();
        let (b1, _) = rotate_str(&auth, None, &b0).await?;

        let cli = cli_sign_in(&auth, "alice").await?;
        let cli_id = token_sid(&cli)?;
        let c0 = cli["refresh_token"].as_str().context("c0")?.to_owned();
        let (c1, _) = rotate_str(&auth, Some("lorebay-cli"), &c0).await?;

        harness.clock.set(t0 + Duration::from_secs(10));
        run_cleanup_and_end_sessions(db, &auth, cli_id, session_id, account_id).await?;

        assert_eq!(
            refresh_web_response(&auth, &b0).await?.status(),
            StatusCode::UNAUTHORIZED
        );
        let ended = response_json(
            refresh_web_response(&auth, &b1).await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(ended["code"], "session.ended");
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &c0).await?)
            .await?;
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, "lorebay-cli", &c1).await?).await
    })
    .await
}

#[tokio::test]
async fn delete_account_sessions_and_multi_row_person_sign_in_writer_serialize_without_deadlock()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice_person = person_id_in(&harness, org, "alice").await?;

        let cli1 = cli_sign_in(&auth, "alice").await?;
        let cli2 = cli_sign_in(&auth, "alice").await?;
        let account_id = token_sub(&cli1)?;
        let (sid1, sid2) = (token_sid(&cli1)?, token_sid(&cli2)?);
        let (cli_low, cli_high) = if sid1 < sid2 {
            (cli1, cli2)
        } else {
            (cli2, cli1)
        };
        let (id_low, id_high) = (token_sid(&cli_low)?, token_sid(&cli_high)?);
        // Rotate `id_low` via the refresh API so its row moves to a newer heap tuple.
        let rt_low = cli_low["refresh_token"]
            .as_str()
            .context("missing refresh_token")?;
        let (_, cli_low_rotated) = rotate_str(&auth, Some("lorebay-cli"), rt_low).await?;

        let bearer = token(&cli_high)?.to_owned();
        let path = format!("/namespaces/org-a/people/{alice_person}");
        harness.clock.set(t0 + Duration::from_secs(1));
        run_remove_person_and_end_sessions(
            (db, &auth),
            (id_low, id_high),
            (account_id, &path, &bearer),
        )
        .await?;

        for cli in [&cli_low_rotated, &cli_high] {
            let error = verify_token(&parts, token(cli)?)
                .await
                .err()
                .context("ended CLI sign-in must return CliSignInEnded")?;
            assert!(
                matches!(
                    error.downcast_ref::<lorebay_core::CallerError>(),
                    Some(lorebay_core::CallerError::CliSignInEnded { reason, .. })
                        if matches!(
                            reason,
                            CliSignInEndReason::Removed | CliSignInEndReason::SignedOutElsewhere
                        )
                ),
                "{error}"
            );
        }
        Ok(())
    })
    .await
}

async fn run_remove_person_and_end_sessions(
    (db, auth): (&TestDatabase, &AuthState),
    (id_low, id_high): (Uuid, Uuid),
    (account_id, path, bearer): (Uuid, &str, &str),
) -> Result<()> {
    let inbound = AccountInbound::new(auth.clone());
    let cutoff = auth.clock.now().into();
    let end_sessions = async move {
        inbound
            .delete_account_sessions(account_id, None, SessionsEnd::SignedOutElsewhere, cutoff)
            .await
    };
    if let Some(observer) = db.observer.as_ref()
        && observer.get_database_backend() == DbBackend::Postgres
    {
        let held_low =
            hold_row(observer, "person_sign_in", ("id", id_low), LockType::Update).await?;
        let held_high = hold_row(
            observer,
            "person_sign_in",
            ("id", id_high),
            LockType::Update,
        )
        .await?;
        let (a1, p1, b1) = (auth.clone(), path.to_owned(), bearer.to_owned());
        let remove = tokio::spawn(async move {
            auth_request(&a1, Method::DELETE, &p1, json!({"confirm":true}), Some(&b1)).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |w| {
            w[0].contains("person_sign_in")
        })
        .await?;
        let end_sessions = tokio::spawn(end_sessions);
        wait_for_account_and_sign_in_waiters(auth.database.connection()).await?;
        held_high.commit().await?;
        wait_for_account_and_sign_in_waiters(auth.database.connection()).await?;
        held_low.commit().await?;
        let remove_res = remove.await??;
        assert!(
            matches!(remove_res.status(), StatusCode::OK | StatusCode::NOT_FOUND),
            "unexpected remove status: {}",
            remove_res.status(),
        );
        end_sessions.await??;
    } else {
        let confirm = json!({"confirm":true});
        let (remove_res, end_res) = tokio::join!(
            auth_request(auth, Method::DELETE, path, confirm, Some(bearer)),
            end_sessions,
        );
        assert!(matches!(
            remove_res?.status(),
            StatusCode::OK | StatusCode::NOT_FOUND
        ));
        end_res?;
    }
    Ok(())
}

async fn wait_for_account_and_sign_in_waiters(
    connection: &sea_orm::DatabaseConnection,
) -> Result<()> {
    wait_for_database_lock_waiters(connection, 2, |w| {
        w.iter().any(|q| q.contains("person_sign_in"))
            && w.iter()
                .any(|q| q.contains("\"account\"") && q.contains("FOR NO KEY UPDATE"))
    })
    .await
}

async fn run_cleanup_and_end_sessions(
    db: &TestDatabase,
    auth: &AuthState,
    cli_id: Uuid,
    session_id: Uuid,
    account_id: Uuid,
) -> Result<()> {
    let inbound = AccountInbound::new(auth.clone());
    let cutoff = auth.clock.now().into();
    let end_sessions = async move {
        inbound
            .delete_account_sessions(account_id, None, SessionsEnd::SignedOutElsewhere, cutoff)
            .await
    };
    if let Some(observer) = db.observer.as_ref()
        && observer.get_database_backend() == DbBackend::Postgres
    {
        let held_cli =
            hold_row(observer, "person_sign_in", ("id", cli_id), LockType::Update).await?;
        let held_session =
            hold_row(observer, "session", ("id", session_id), LockType::Update).await?;
        let a1 = auth.clone();
        let cleanup = tokio::spawn(async move { run_cleanup(&a1).await });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |w| {
            w[0].contains("person_sign_in")
        })
        .await?;
        let end_sessions = tokio::spawn(end_sessions);
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter().any(|q| q.contains("person_sign_in"))
                && w.iter().any(|q| q.contains("session"))
        })
        .await?;
        held_session.commit().await?;
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter().all(|q| q.contains("person_sign_in"))
        })
        .await?;
        held_cli.commit().await?;
        cleanup.await??;
        end_sessions.await??;
    } else {
        let (cleaned, ended) = tokio::join!(run_cleanup(auth), end_sessions);
        cleaned?;
        ended?;
    }
    Ok(())
}

#[tokio::test]
async fn verify_token_accepts_agent_when_its_sign_in_is_locked() -> Result<()> {
    with_database(verify_agent_while_sign_in_is_held).await
}

#[tokio::test]
async fn verify_token_accepts_agent_when_sqlite_is_locked() -> Result<()> {
    with_observed_sqlite(verify_agent_while_sign_in_is_held).await
}

#[tokio::test]
async fn verify_token_accepts_cli_without_waiting_when_its_sign_in_is_held() -> Result<()> {
    with_database(async |db| {
        // Only Postgres locks one row rather than the database.
        let Some(observer) = db.observer.as_ref() else {
            return Ok(());
        };
        let harness = AuthHarness::new(db).await?;
        let t0 = before_next_hour()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        harness.clock.set(t0 + Duration::from_secs(120));
        let row = ("person_sign_in", token_sid(&cli)?);
        assert_verifies_without_waiting(&parts, token(&cli)?, observer, row).await
    })
    .await
}

// Holding a row on SQLite takes the database's write lock; plain `with_database` has no observer there.
async fn verify_agent_while_sign_in_is_held(db: &TestDatabase) -> Result<()> {
    let Some(observer) = db.observer.as_ref() else {
        return Ok(());
    };
    let harness = AuthHarness::new(db).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let cli = cli_sign_in(&auth, "alice").await?;
    let (_, agent) = agent_sign_in(&auth, token(&cli)?, "held-agent").await?;
    let sid = token_sid(&agent)?;
    let before = connection_history(&auth, &cli, sid).await?;

    harness.clock.set(t0 + Duration::from_secs(120));
    if observer.get_database_backend() == DbBackend::Postgres {
        let row = ("agent_sign_in", sid);
        assert_verifies_without_waiting(&parts, token(&agent)?, observer, row).await?;
    } else {
        let held = hold_row(observer, "agent_sign_in", ("id", sid), LockType::Update).await?;
        let verified = verify_token(&parts, token(&agent)?).await?;
        held.rollback().await?;
        assert!(verified.is_some());
    }

    let after = connection_history(&auth, &cli, sid).await?;
    assert_eq!(after["last_used_at"], before["last_used_at"]);
    Ok(())
}

async fn harness_ending_cli_after_61_minutes(db: &TestDatabase) -> Result<AuthHarness> {
    let mut harness = AuthHarness::new(db).await?;
    harness.sign_in.cli_idle = Some("61m".into());
    harness.sign_in.advanced.access_token = Some("1h".into());
    harness.sign_in.advanced.clock.skew = Some("5m".into());
    let config = harness.state.config.clone();
    harness
        .configure(config, harness.store.clone(), Vec::new())
        .await?;
    Ok(harness)
}

/// A server whose `sign_in.cli_idle` is `idle`, with alice signed in on a command line at `at`.
async fn cli_signed_in_with_idle(
    db: &TestDatabase,
    idle: &str,
    at: SystemTime,
) -> Result<(AuthHarness, AuthState, Parts, Value)> {
    let mut harness = AuthHarness::new(db).await?;
    harness.sign_in.cli_idle = Some(idle.into());
    let config = harness.state.config.clone();
    harness
        .configure(config, harness.store.clone(), Vec::new())
        .await?;
    harness.clock.set(at);
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let cli = cli_sign_in(&auth, "alice").await?;
    Ok((harness, auth, parts, cli))
}

/// The start of this hour, from which a test names its own minutes.
fn this_hour() -> Result<SystemTime> {
    Ok(before_next_hour()? + Duration::from_secs(60))
}

#[tokio::test]
async fn refresh_succeeds_within_cli_idle_and_ends_sign_in_left_unused_past_it() -> Result<()> {
    with_database(async |db| {
        let minutes = |count: u64| Duration::from_secs(count * 60);
        let day = Duration::from_secs(86_400);
        let ten = this_hour()?;
        let (harness, auth, parts, cli) =
            cli_signed_in_with_idle(db, "10d", ten + minutes(50)).await?;
        harness.clock.set(ten + minutes(64));
        verify_token(&parts, token(&cli)?)
            .await?
            .context("used sign-in")?;
        harness.clock.set(ten + day * 10 + minutes(55));
        let refresh = cli["refresh_token"].as_str().context("refresh token")?;
        let (next, _) = rotate_str(&auth, Some("lorebay-cli"), refresh).await?;

        harness.clock.set(ten + day * 21 + minutes(55));
        let refused = refresh_oauth_response(&auth, "lorebay-cli", &next).await?;

        let body = response_json(refused, StatusCode::BAD_REQUEST).await?;
        assert_eq!(body["error"], "invalid_grant");
        let browser = create_browser_session(&auth, "alice").await?;
        let path = (Method::GET, "/namespaces/org-a/tokens");
        let listed = auth_json(
            &auth,
            path,
            Value::Null,
            Some(token(&browser)?),
            StatusCode::OK,
        );
        assert_eq!(listed.await?["items"], json!([]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn refresh_succeeds_twice_within_one_hour_when_cli_idle_is_30_minutes() -> Result<()> {
    with_database(async |db| {
        let minutes = |count: u64| Duration::from_secs(count * 60);
        let ten = this_hour()?;
        let (harness, auth, _, cli) = cli_signed_in_with_idle(db, "30m", ten + minutes(10)).await?;
        let refresh = cli["refresh_token"].as_str().context("refresh token")?;

        harness.clock.set(ten + minutes(35));
        let (next, _) = rotate_str(&auth, Some("lorebay-cli"), refresh).await?;
        harness.clock.set(ten + minutes(55));
        rotate_str(&auth, Some("lorebay-cli"), &next).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn request_ends_cli_sign_in_idle_for_61_minutes_while_its_token_is_valid() -> Result<()> {
    with_database(async |db| {
        let harness = harness_ending_cli_after_61_minutes(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;

        harness.clock.set(t0 + Duration::from_secs(61 * 60));
        let path = (Method::GET, "/me/profile");
        let response = auth_request(&auth, path.0, path.1, Value::Null, Some(token(&cli)?)).await?;

        let body = response_json(response, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(body["code"], "cli_sign_in.ended");
        let detail = body["detail"].as_str().context("detail")?;
        assert!(detail.contains("ended after 61 minutes unused"), "{body}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_ends_idle_cli_sign_in_when_first_try_is_rolled_back() -> Result<()> {
    with_database(async |db| {
        // Only Postgres rolls back a transaction that waits too long for a row.
        let Some(observer) = db.observer.as_ref() else {
            return Ok(());
        };
        let harness = harness_ending_cli_after_61_minutes(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;

        harness.clock.set(t0 + Duration::from_secs(61 * 60));
        let held = hold_row(
            observer,
            "account",
            ("id", token_sub(&cli)?),
            LockType::Update,
        )
        .await?;
        tokio::try_join!(
            assert_cli_ended(&parts, token(&cli)?, CliSignInEndReason::Unused),
            release_after_first_try(observer, held),
        )?;
        Ok(())
    })
    .await
}

async fn release_after_first_try(
    observer: &DatabaseConnection,
    held: DatabaseTransaction,
) -> Result<()> {
    let first = until(Duration::from_secs(5), || async {
        let waiting = lock_waiters(observer).await?;
        Ok((!waiting.is_empty()).then_some(waiting))
    })
    .await?;
    // Only the database's time limit can end that wait while the row is held.
    until(Duration::from_secs(5), || async {
        let waiting = lock_waiters(observer).await?;
        Ok((!waiting.iter().any(|pid| first.contains(pid))).then_some(()))
    })
    .await?;
    held.rollback().await?;
    Ok(())
}

async fn lock_waiters(observer: &DatabaseConnection) -> Result<Vec<i32>> {
    let waiting = observer
        .query_all(
            Query::select()
                .column(Alias::new("pid"))
                .from(Alias::new("pg_stat_activity"))
                .and_where(
                    Expr::col(Alias::new("datname")).eq(Func::cust(Alias::new("current_database"))),
                )
                .and_where(Expr::col(Alias::new("wait_event_type")).eq("Lock")),
        )
        .await?;
    waiting
        .into_iter()
        .map(|row| row.try_get_by_index(0).map_err(Into::into))
        .collect()
}

#[tokio::test]
async fn refresh_token_succeeds_after_89_days_with_default_config() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let refresh_token = cli["refresh_token"].as_str().context("refresh token")?;

        harness.clock.set(t0 + Duration::from_secs(89 * 86_400));
        rotate_str(&auth, Some("lorebay-cli"), refresh_token).await?;
        Ok(())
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
        assert_family_reuse_window((&harness, &auth, &parts), &browser, t0, None).await?;
        harness.clock.set(t0);
        let browser_10_001 = create_browser_session(&auth, "alice").await?;
        assert_late_reuse_at_10_001_ms((&harness, &auth, &parts), &browser_10_001, t0, None)
            .await?;

        harness.clock.set(t0);
        let cli = cli_sign_in(&auth, "alice").await?;
        assert_family_reuse_window((&harness, &auth, &parts), &cli, t0, Some("lorebay-cli"))
            .await?;
        harness.clock.set(t0);
        let cli_10_001 = cli_sign_in(&auth, "alice").await?;
        assert_late_reuse_at_10_001_ms(
            (&harness, &auth, &parts),
            &cli_10_001,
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
        .await?;
        harness.clock.set(t0);
        let (agent_client_2, agent_10_001) =
            agent_sign_in(&auth, token(&cli_live)?, "r1-agent-2").await?;
        assert_late_reuse_at_10_001_ms(
            (&harness, &auth, &parts),
            &agent_10_001,
            t0,
            Some(agent_client_2.as_str()),
        )
        .await
    })
    .await
}

fn family_err_status(client_id: Option<&str>) -> StatusCode {
    if client_id.is_some() {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::UNAUTHORIZED
    }
}

async fn assert_family_reuse_window(
    (harness, auth, parts): (&AuthHarness, &AuthState, &Parts),
    initial: &Value,
    t0: SystemTime,
    client_id: Option<&str>,
) -> Result<()> {
    let expected_err = family_err_status(client_id);
    let r0 = initial["refresh_token"]
        .as_str()
        .context("missing r0")?
        .to_owned();
    let t1 = refresh_for_family(auth, client_id, &r0, StatusCode::OK).await?;
    let r1 = t1["refresh_token"]
        .as_str()
        .context("missing r1")?
        .to_owned();
    assert_ne!(r1, r0);

    // Negative clock skew (`now < rotated_at`) refuses without ending the live owner.
    harness.clock.set(t0 - Duration::from_millis(1));
    refresh_for_family(auth, client_id, &r0, expected_err).await?;

    harness.clock.set(t0 + Duration::from_secs(4));
    let t2 = refresh_for_family(auth, client_id, &r1, StatusCode::OK).await?;
    let r2 = t2["refresh_token"]
        .as_str()
        .context("missing r2")?
        .to_owned();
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

    // Retry did not slide R0's window: at 10.000s R0 is late and ends the owner.
    harness.clock.set(t0 + Duration::from_millis(10_000));
    refresh_for_family(auth, client_id, &r0, expected_err).await?;
    assert_access_invalid(
        parts,
        token(&t2)?,
        client_id,
        CliSignInEndReason::RefreshReused,
    )
    .await?;
    refresh_for_family(auth, client_id, &r2, expected_err).await?;
    Ok(())
}

async fn assert_late_reuse_at_10_001_ms(
    (harness, auth, parts): (&AuthHarness, &AuthState, &Parts),
    initial: &Value,
    t0: SystemTime,
    client_id: Option<&str>,
) -> Result<()> {
    let expected_err = family_err_status(client_id);
    let r0 = initial["refresh_token"]
        .as_str()
        .context("missing r0")?
        .to_owned();
    let t1 = refresh_for_family(auth, client_id, &r0, StatusCode::OK).await?;
    let r1 = t1["refresh_token"]
        .as_str()
        .context("missing r1")?
        .to_owned();
    harness.clock.set(t0 + Duration::from_millis(10_001));
    refresh_for_family(auth, client_id, &r0, expected_err).await?;
    assert_access_invalid(
        parts,
        token(&t1)?,
        client_id,
        CliSignInEndReason::RefreshReused,
    )
    .await?;
    refresh_for_family(auth, client_id, &r1, expected_err).await?;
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
        assert_concurrent_family_retry((db, &auth, &parts), ("session", None), &browser).await?;

        let cli = cli_sign_in(&auth, "alice").await?;
        let c_next = assert_concurrent_family_retry(
            (db, &auth, &parts),
            ("person_sign_in", Some("lorebay-cli")),
            &cli,
        )
        .await?;

        let (agent_client, agent) = agent_sign_in(&auth, token(&c_next)?, "r2-agent").await?;
        assert_concurrent_family_retry(
            (db, &auth, &parts),
            ("agent_sign_in", Some(agent_client.as_str())),
            &agent,
        )
        .await?;
        Ok(())
    })
    .await
}

async fn assert_concurrent_family_retry(
    (db, auth, parts): (&TestDatabase, &AuthState, &Parts),
    (table, client_id): (&str, Option<&str>),
    initial: &Value,
) -> Result<Value> {
    let r0 = initial["refresh_token"].as_str().context("r0")?.to_owned();
    let (a1, a2) = (auth.clone(), auth.clone());
    let (r1, r2) = (r0.clone(), r0);
    let cid1 = client_id.map(str::to_owned);
    let cid2 = client_id.map(str::to_owned);
    let (res1, res2) = race_with_parent_lock(
        db,
        auth,
        (table, token_sid(initial)?),
        move || async move {
            match cid1.as_deref() {
                Some(client) => refresh_oauth_response(&a1, client, &r1).await,
                None => refresh_web_response(&a1, &r1).await,
            }
        },
        move || async move {
            match cid2.as_deref() {
                Some(client) => refresh_oauth_response(&a2, client, &r2).await,
                None => refresh_web_response(&a2, &r2).await,
            }
        },
    )
    .await?;
    let v1 = response_json(res1, StatusCode::OK).await?;
    let v2 = response_json(res2, StatusCode::OK).await?;
    assert_eq!(v1["refresh_token"], v2["refresh_token"]);
    assert_access_valid(parts, token(&v1)?, client_id).await?;
    assert_access_valid(parts, token(&v2)?, client_id).await?;
    let next_rt = v1["refresh_token"]
        .as_str()
        .context("missing refresh_token")?;
    let (_, next) = rotate_str(auth, client_id, next_rt).await?;
    assert_access_valid(parts, token(&next)?, client_id).await?;
    Ok(next)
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
                .value(Alias::new("created_at"), when)
                .value(
                    Alias::new("last_used_at"),
                    Option::<chrono::DateTime<chrono::FixedOffset>>::None,
                )
                .and_where(
                    Expr::col(Alias::new("refresh_token_hash")).eq(sha256_hex(refresh_token)),
                ),
        )
        .await?;
    state.database.commit_write(tx).await?;
    assert_eq!(res.rows_affected(), 1);
    Ok(())
}

async fn corrupt_encrypted_successor(state: &AuthState, prior_refresh: &str) -> Result<()> {
    let tx = state.database.begin_write().await?;
    let res = tx
        .execute(
            Query::update()
                .table(Alias::new("refresh_token_history"))
                .value(Alias::new("encrypted_successor"), vec![0_u8; 32])
                .and_where(Expr::col(Alias::new("token_hash")).eq(sha256_hex(prior_refresh))),
        )
        .await?;
    state.database.commit_write(tx).await?;
    assert_eq!(res.rows_affected(), 1);
    Ok(())
}

pub(super) async fn run_cleanup(state: &AuthState) -> Result<lorebay_auth::RemovedCredentials> {
    Ok(remove_expired_credentials(
        &state.database,
        &state.library,
        state.clock.as_ref(),
        &state.settings,
        &state.agent_timers,
    )
    .await?)
}

async fn rotate_str(
    auth: &AuthState,
    client_id: Option<&str>,
    rt: &str,
) -> Result<(String, Value)> {
    let next = refresh_for_family(auth, client_id, rt, StatusCode::OK).await?;
    let next_rt = next["refresh_token"]
        .as_str()
        .context("missing next")?
        .to_owned();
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
        let ta0 = target_agent.1["refresh_token"]
            .as_str()
            .context("ta0")?
            .to_owned();
        let (ta1, ta1_tok) = rotate_str(&auth, Some(&target_agent.0), &ta0).await?;
        let wrong_resource = format!(
            "{}/org-b/{org_b}",
            auth.bases.mcp.as_str().trim_end_matches('/')
        );

        harness.clock.set(t0 + Duration::from_secs(5));
        assert_wrong_resource_preserves_agent(&auth, &target_agent.0, (&ta0, &wrong_resource))
            .await?;
        assert_access_valid(&parts, token(&ta1_tok)?, Some(&target_agent.0)).await?;
        let (b2, b2_tok, c2, c2_tok, a2, a2_tok) =
            assert_cross_client_and_endpoint_grace_preserves_owner(
                (&auth, &parts),
                (&b0, &b1, &c0, &c1),
                (&agent_client, &other_client, &a0, &a1),
            )
            .await?;

        harness.clock.set(t0 + Duration::from_secs(10));
        // Wrong target_tenant preserves even on late reuse.
        assert_wrong_resource_preserves_agent(&auth, &target_agent.0, (&ta0, &wrong_resource))
            .await?;
        refresh_for_family(&auth, Some(&target_agent.0), &ta1, StatusCode::OK).await?;

        assert_cross_client_and_endpoint_late_revokes_owner(
            (&auth, &parts),
            (&b0, &b2, token(&b2_tok)?, &c0, &c2, token(&c2_tok)?),
            (&agent_client, &other_client, &a0, &a2, token(&a2_tok)?),
        )
        .await
    })
    .await
}

async fn assert_wrong_resource_preserves_agent(
    auth: &AuthState,
    client_id: &str,
    (refresh_token, wrong_resource): (&str, &str),
) -> Result<()> {
    let body = response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": client_id,
                "refresh_token": refresh_token,
                "resource": wrong_resource,
            }),
            None,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(body["error"], "invalid_target");
    assert!(body.get("refresh_token").is_none());
    Ok(())
}

async fn assert_cross_client_and_endpoint_grace_preserves_owner(
    (auth, parts): (&AuthState, &Parts),
    (b0, b1, c0, c1): (&str, &str, &str, &str),
    (agent_client, other_client, a0, a1): (&str, &str, &str, &str),
) -> Result<(String, Value, String, Value, String, Value)> {
    let refused = response_json(
        refresh_web_response(auth, c0).await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(refused["code"], "auth.unauthorized");
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", b0).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, c0).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", a0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, other_client, a0).await?).await?;
    assert_eq!(
        refresh_web_response(auth, a0).await?.status(),
        StatusCode::UNAUTHORIZED
    );

    let (b2, b_tok) = rotate_str(auth, None, b1).await?;
    assert_access_valid(parts, token(&b_tok)?, None).await?;
    let (c2, c_tok) = rotate_str(auth, Some("lorebay-cli"), c1).await?;
    assert_access_valid(parts, token(&c_tok)?, Some("lorebay-cli")).await?;
    let (a2, a_tok) = rotate_str(auth, Some(agent_client), a1).await?;
    assert_access_valid(parts, token(&a_tok)?, Some(agent_client)).await?;
    Ok((b2, b_tok, c2, c_tok, a2, a_tok))
}

async fn assert_cross_client_and_endpoint_late_revokes_owner(
    (auth, parts): (&AuthState, &Parts),
    (b0, b2, b_access, c0, c2, c_access): (&str, &str, &str, &str, &str, &str),
    (agent_client, other_client, a0, a2, a_access): (&str, &str, &str, &str, &str),
) -> Result<()> {
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", b0).await?).await?;
    assert_access_invalid(parts, b_access, None, CliSignInEndReason::RefreshReused).await?;
    let ended = response_json(
        refresh_web_response(auth, b2).await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(ended["code"], "session.ended");

    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, c0).await?).await?;
    assert_access_invalid(
        parts,
        c_access,
        Some("lorebay-cli"),
        CliSignInEndReason::RefreshReused,
    )
    .await?;
    assert_cli_ended_http(
        auth,
        "/namespaces/org-a/agents",
        c_access,
        CliSignInEndReason::RefreshReused,
    )
    .await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", c2).await?).await?;

    assert_oauth_invalid_grant(refresh_oauth_response(auth, other_client, a0).await?).await?;
    assert_access_invalid(
        parts,
        a_access,
        Some(agent_client),
        CliSignInEndReason::RefreshReused,
    )
    .await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, a2).await?).await
}

async fn assert_concurrent_end_and_grace_never_revives(
    (db, auth, parts): (&TestDatabase, &AuthState, &Parts),
    table: &str,
    client_id: Option<&str>,
    initial: &Value,
    disconnect_agent: Option<&str>,
) -> Result<()> {
    let r0 = initial["refresh_token"]
        .as_str()
        .context("missing r0")?
        .to_owned();
    let (r1, t1) = rotate_str(auth, client_id, &r0).await?;
    let sid = token_sid(&t1)?;
    let (end_bearer, end_path, end_method, end_body) =
        end_request(parts, &t1, disconnect_agent).await?;
    let (a1, a2) = (auth.clone(), auth.clone());
    let cid = client_id.map(str::to_owned);
    let r0_bg = r0.clone();
    let (end_res, grace_res) = race_with_parent_lock(
        db,
        auth,
        (table, sid),
        move || async move {
            auth_request(&a1, end_method, &end_path, end_body, Some(&end_bearer)).await
        },
        move || async move {
            match cid.as_deref() {
                Some(client) => refresh_oauth_response(&a2, client, &r0_bg).await,
                None => refresh_web_response(&a2, &r0_bg).await,
            }
        },
    )
    .await?;

    assert_eq!(end_res.status(), StatusCode::OK);
    let expected_err = family_err_status(client_id);
    if grace_res.status() == StatusCode::OK {
        let grace = response_json(grace_res, StatusCode::OK).await?;
        assert_eq!(grace["refresh_token"], r1);
        assert_access_invalid(
            parts,
            token(&grace)?,
            client_id,
            CliSignInEndReason::SignedOut,
        )
        .await?;
    } else {
        assert_eq!(grace_res.status(), expected_err);
    }
    refresh_for_family(auth, client_id, &r0, expected_err).await?;
    refresh_for_family(auth, client_id, &r1, expected_err).await?;
    assert_access_invalid(parts, token(&t1)?, client_id, CliSignInEndReason::SignedOut).await
}

async fn end_request(
    parts: &Parts,
    tokens: &Value,
    disconnect_agent: Option<&str>,
) -> Result<(String, String, Method, Value)> {
    match disconnect_agent {
        Some(bearer) => {
            let agent = resolve_agent(parts, token(tokens)?)
                .await?
                .context("named agent")?;
            Ok((
                bearer.into(),
                format!("/namespaces/org-a/agents/{}/disconnect", agent.agent()?),
                Method::POST,
                json!({"confirm":true}),
            ))
        }
        None => Ok((
            token(tokens)?.into(),
            "/sign-in".into(),
            Method::DELETE,
            json!({}),
        )),
    }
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
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_concurrent_end_and_grace_never_revives(
            (db, &auth, &parts),
            "session",
            None,
            &browser,
            None,
        )
        .await?;

        harness.clock.set(t0);
        let cli_end = cli_sign_in(&auth, "alice").await?;
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_concurrent_end_and_grace_never_revives(
            (db, &auth, &parts),
            "person_sign_in",
            Some("lorebay-cli"),
            &cli_end,
            None,
        )
        .await?;

        harness.clock.set(t0);
        let cli_for_agent = cli_sign_in(&auth, "alice").await?;
        let (end_agent_client, end_agent) =
            agent_sign_in(&auth, token(&cli_for_agent)?, "r5-end-agent").await?;
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_concurrent_end_and_grace_never_revives(
            (db, &auth, &parts),
            "agent_sign_in",
            Some(&end_agent_client),
            &end_agent,
            Some(token(&cli_for_agent)?),
        )
        .await?;

        harness.clock.set(t0);
        let (agent_client, agent) =
            agent_sign_in(&auth, token(&cli_for_agent)?, "r5-agent").await?;
        let a0 = agent["refresh_token"].as_str().context("a0")?.to_owned();
        let (a1, _) = rotate_str(&auth, Some(&agent_client), &a0).await?;
        expire_agent_sign_in(&auth, &a1).await?;
        harness.clock.set(t0 + Duration::from_secs(2));
        assert_oauth_invalid_grant(refresh_oauth_response(&auth, &agent_client, &a0).await?)
            .await?;

        // Expired prior history token does not end a refreshed owner whose expiry extended past it.
        assert_expired_history_keeps_refreshed_owners(&harness, &auth, token(&cli_for_agent)?, t0)
            .await
    })
    .await
}

async fn assert_expired_history_keeps_refreshed_owners(
    harness: &AuthHarness,
    auth: &AuthState,
    cli_bearer: &str,
    t0: SystemTime,
) -> Result<()> {
    harness.clock.set(t0);
    let cli2 = cli_sign_in(auth, "alice").await?;
    let r0 = cli2["refresh_token"].as_str().context("r0")?.to_owned();
    let (r1, _) = rotate_str(auth, Some("lorebay-cli"), &r0).await?;
    let (agent2_client, agent2) = agent_sign_in(auth, cli_bearer, "r5-hist-agent").await?;
    let ar0 = agent2["refresh_token"].as_str().context("ar0")?.to_owned();
    let (ar1, _) = rotate_str(auth, Some(&agent2_client), &ar0).await?;
    let browser2 = create_browser_session(auth, "alice").await?;
    let br0 = browser2["refresh_token"]
        .as_str()
        .context("br0")?
        .to_owned();
    let (br1, _) = rotate_str(auth, None, &br0).await?;

    harness.clock.set(t0 + Duration::from_secs(20 * 86_400));
    let (r2, _) = rotate_str(auth, Some("lorebay-cli"), &r1).await?;
    let (ar2, _) = rotate_str(auth, Some(&agent2_client), &ar1).await?;
    harness.clock.set(t0 + Duration::from_secs(80 * 86_400));
    let (ar3, _) = rotate_str(auth, Some(&agent2_client), &ar2).await?;
    harness.clock.set(t0 + Duration::from_secs(92 * 86_400));
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", &r0).await?).await?;
    rotate_str(auth, Some("lorebay-cli"), &r2).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, &agent2_client, &ar0).await?).await?;
    rotate_str(auth, Some(&agent2_client), &ar3).await?;

    harness.clock.set(t0 + Duration::from_secs(200 * 86_400));
    let (br2, _) = rotate_str(auth, None, &br1).await?;
    harness.clock.set(t0 + Duration::from_secs(401 * 86_400));
    assert_eq!(
        refresh_web_response(auth, &br0).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    rotate_str(auth, None, &br2).await?;
    Ok(())
}

fn delete_replaced_refresh_count(harness: &AuthHarness) -> usize {
    harness
        .take_records()
        .into_iter()
        .flatten()
        .filter(|record| record.operation == WriteOperation::DeleteReplacedRefreshTokens)
        .count()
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
        harness.take_records();
        run_cleanup(&auth).await?;
        assert_eq!(delete_replaced_refresh_count(&harness), 0);
        assert_eq!(rotate_str(&auth, None, &b0).await?.0, b1);
        assert_eq!(rotate_str(&auth, Some("lorebay-cli"), &c0).await?.0, c1);
        assert_eq!(rotate_str(&auth, Some(&agent_client), &a0).await?.0, a1);

        harness.clock.set(t0 + Duration::from_millis(10_000));
        harness.take_records();
        run_cleanup(&auth).await?;
        assert_eq!(delete_replaced_refresh_count(&harness), 3);

        assert_cleared_successors_fail_500_then_end_at_ten_seconds(
            (&harness, &auth, t0),
            (&b0, &b1),
            (&c0, &c1),
            (&agent_client, &a0, &a1),
        )
        .await?;

        // Un-replayed rotated rows clear successors at 10s, then delete past each family's original expiry.
        assert_unreplayed_cleanup_removes_after_original_expiry(&harness, &auth, t0).await
    })
    .await
}

async fn assert_cleared_successors_fail_500_then_end_at_ten_seconds(
    (harness, auth, t0): (&AuthHarness, &AuthState, SystemTime),
    (b0, b1): (&str, &str),
    (c0, c1): (&str, &str),
    (agent_client, a0, a1): (&str, &str, &str),
) -> Result<()> {
    // Inside the grace window after cleanup, missing ciphertext returns 500 without ending owners.
    harness.clock.set(t0 + Duration::from_secs(5));
    assert_eq!(
        refresh_web_response(auth, b0).await?.status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        refresh_oauth_response(auth, "lorebay-cli", c0)
            .await?
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        refresh_oauth_response(auth, agent_client, a0)
            .await?
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let (b2, _) = rotate_str(auth, None, b1).await?;
    let (c2, _) = rotate_str(auth, Some("lorebay-cli"), c1).await?;
    let (a2, _) = rotate_str(auth, Some(agent_client), a1).await?;

    // Retained hashes still detect late reuse at 10s and end all three owners.
    harness.clock.set(t0 + Duration::from_millis(10_000));
    assert_eq!(
        refresh_web_response(auth, b0).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let ended = response_json(
        refresh_web_response(auth, &b2).await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(ended["code"], "session.ended");
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", c0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", &c2).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, a0).await?).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, agent_client, &a2).await?).await
}

async fn assert_unreplayed_cleanup_removes_after_original_expiry(
    harness: &AuthHarness,
    auth: &AuthState,
    t0: SystemTime,
) -> Result<()> {
    harness.clock.set(t0);
    let browser2 = create_browser_session(auth, "alice").await?;
    let bx0 = browser2["refresh_token"]
        .as_str()
        .context("bx0")?
        .to_owned();
    let (bx1, _) = rotate_str(auth, None, &bx0).await?;
    let cli2 = cli_sign_in(auth, "alice").await?;
    let cx0 = cli2["refresh_token"].as_str().context("cx0")?.to_owned();
    let (cx1, _) = rotate_str(auth, Some("lorebay-cli"), &cx0).await?;
    let (agent2_client, agent2) = agent_sign_in(auth, token(&cli2)?, "r6-agent-2").await?;
    let ax0 = agent2["refresh_token"].as_str().context("ax0")?.to_owned();
    let (ax1, _) = rotate_str(auth, Some(&agent2_client), &ax0).await?;

    harness.clock.set(t0 + Duration::from_secs(10));
    harness.take_records();
    run_cleanup(auth).await?;
    assert_eq!(delete_replaced_refresh_count(harness), 3);

    harness.clock.set(t0 + Duration::from_secs(20 * 86_400));
    let (cx2, _) = rotate_str(auth, Some("lorebay-cli"), &cx1).await?;
    let (ax2, _) = rotate_str(auth, Some(&agent2_client), &ax1).await?;
    harness.clock.set(t0 + Duration::from_secs(60 * 86_400));
    let (ax3, _) = rotate_str(auth, Some(&agent2_client), &ax2).await?;
    // The agent's rows expire on day 90, the command line's on day 91.
    harness.clock.set(t0 + Duration::from_secs(90 * 86_400));
    assert!(run_cleanup(auth).await?.refresh_token_history >= 2);
    harness.clock.set(t0 + Duration::from_secs(92 * 86_400));
    assert!(run_cleanup(auth).await?.refresh_token_history >= 2);
    assert_oauth_invalid_grant(refresh_oauth_response(auth, "lorebay-cli", &cx0).await?).await?;
    rotate_str(auth, Some("lorebay-cli"), &cx2).await?;
    assert_oauth_invalid_grant(refresh_oauth_response(auth, &agent2_client, &ax0).await?).await?;
    rotate_str(auth, Some(&agent2_client), &ax3).await?;

    harness.clock.set(t0 + Duration::from_secs(200 * 86_400));
    let (bx2, _) = rotate_str(auth, None, &bx1).await?;
    harness.clock.set(t0 + Duration::from_secs(401 * 86_400));
    let cleaned_401d = run_cleanup(auth).await?;
    assert!(cleaned_401d.refresh_token_history >= 1);
    assert_eq!(
        refresh_web_response(auth, &bx0).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    rotate_str(auth, None, &bx2).await?;
    Ok(())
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

        let browser = create_browser_session(&auth, "alice").await?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&auth, token(&cli)?, "r7-agent").await?;

        let restarted = AuthHarness::open_with(
            db,
            Some(harness.key_file.clone()),
            default_bases()?,
            None,
            None,
        )
        .await?;
        for (client_id, initial) in [
            (None, &browser),
            (Some("lorebay-cli"), &cli),
            (Some(agent_client.as_str()), &agent),
        ] {
            harness.clock.set(t0);
            let r0 = initial["refresh_token"].as_str().context("r0")?.to_owned();
            let (r1, _) = rotate_str(&auth, client_id, &r0).await?;

            restarted.clock.set(t0 + Duration::from_secs(2));
            let (grace_rt, _) = rotate_str(&restarted.state, client_id, &r0).await?;
            assert_eq!(grace_rt, r1);

            corrupt_encrypted_successor(&auth, &r0).await?;
            let err = match client_id {
                Some(client) => refresh_oauth_response(&restarted.state, client, &r0).await?,
                None => refresh_web_response(&restarted.state, &r0).await?,
            };
            assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
            rotate_str(&restarted.state, client_id, &r1).await?;
        }
        Ok(())
    })
    .await
}

async fn assert_access_invalid(
    parts: &Parts,
    bearer: &str,
    client_id: Option<&str>,
    expected_cli_reason: CliSignInEndReason,
) -> Result<()> {
    match client_id {
        Some("lorebay-cli") => assert_cli_ended(parts, bearer, expected_cli_reason).await?,
        None => assert!(verify_token(parts, bearer).await.is_err()),
        Some(_) => {
            let detail = assert_agent_ended_detail(parts, bearer).await?;
            match expected_cli_reason {
                CliSignInEndReason::RefreshReused => assert_eq!(
                    detail,
                    "Lorebay disconnected this tool because its credentials were used again after being replaced. \
                     Ask alice to reconnect it; nothing you do is recorded in Lorebay until then."
                ),
                CliSignInEndReason::SignedOut => {
                    assert!(detail.contains("alice disconnected "), "{detail}");
                    assert!(
                        detail.contains(
                            "alice reconnects Lorebay in this tool, then pastes a join prompt."
                        ),
                        "{detail}"
                    );
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RefuseOrgCount {
    tenant_id: String,
}

impl CallerPolicy for RefuseOrgCount {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let answer = if call.operation == CallOperation::Read("list_requests")
            && call.caller.tenant_id == self.tenant_id
        {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.count_refused")
                    .sentence("Waiting count is refused.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(answer)).boxed()
    }
}

#[tokio::test]
async fn list_namespaces_orders_pages_and_counts_own_active_links() -> Result<()> {
    with_database(async |db| {
        let org_z = future_org_id(1);
        let harness = AuthHarness::new(db).await?;
        harness.create_org(org_z, "org-z").await?;
        let (auth_z, _) = harness.apply_org(org_z, "org-z", &["alice", "bob"]).await?;
        let alice_account = account_id_of(&harness, "alice").await?;
        sleep(Duration::from_millis(2)).await;
        let org_a = create_org(
            &auth_z,
            NewOrg::builder()
                .details(TenantDetails::new(
                    "Org A".into(),
                    TenantSlug::try_from("org-a".to_owned())?,
                )?)
                .creator(alice_account)
                .channel(ActorChannel::WebApi)
                .build(),
        )
        .await?;
        let alice_cli = cli_sign_in(&auth_z, "alice").await?;
        let bob_cli = cli_sign_in(&auth_z, "bob").await?;
        let alice_browser = create_browser_session(&auth_z, "alice").await?;
        setup_waiting_request(&harness, &auth_z, token(&alice_cli)?, token(&bob_cli)?).await?;
        let org_a_id = Uuid::parse_str(&org_a.tenant.id)?;
        let expected_alice = expected_alice_namespaces(&harness, org_z, org_a_id).await?;
        let alice_cursor =
            assert_alice_namespaces(&auth_z, token(&alice_cli)?, &expected_alice).await?;
        assert_bob_namespaces(&harness, &auth_z, token(&bob_cli)?, org_z).await?;
        assert_namespace_query_refusals(
            &auth_z,
            token(&alice_cli)?,
            token(&bob_cli)?,
            &alice_cursor,
        )
        .await?;
        harness.apply_users(org_z, "org-z", &["bob"]).await?;
        assert_unlinked_namespace_refusals(&auth_z, token(&alice_browser)?).await?;
        assert_removed_org_and_policy_refusal(
            &harness,
            &auth_z,
            token(&alice_browser)?,
            &expected_alice,
            &org_a.tenant.id,
        )
        .await?;
        harness
            .apply_users(org_z, "org-z", &["bob", "carol"])
            .await?;
        assert_admin_adds_independent_person(&harness, &auth_z, &org_a, token(&alice_browser)?)
            .await
    })
    .await
}

async fn assert_unlinked_namespace_refusals(auth: &AuthState, browser: &str) -> Result<()> {
    for namespace in ["org-z", "unknown"] {
        let refusal = response_json(
            auth_request(
                auth,
                Method::GET,
                &format!("/namespaces/{namespace}/people"),
                Value::Null,
                Some(browser),
            )
            .await?,
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(refusal["code"], "not_found.generic");
    }
    Ok(())
}

#[tokio::test]
async fn invite_org_person_preserves_existing_accounts_across_sign_up_modes() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let seed = past_org_id(1);
        harness.create_org(seed, "seed").await?;
        let (auth, _) = harness.apply_org(seed, "seed", &["alice", "bob"]).await?;
        AccountInbound::new(auth.clone())
            .change_account_email(
                account_id_of(&harness, "bob").await?,
                "bob@example.com",
                chrono::Utc::now(),
            )
            .await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
        let store = identity_fixture::FakeHostedStore::new(issuer.url.clone());
        for (index, mode) in [
            SignUpMode::Open,
            SignUpMode::InviteOnly,
            SignUpMode::Allowlist,
            SignUpMode::Closed,
        ]
        .into_iter()
        .enumerate()
        {
            let mut auth = auth.clone();
            auth.sign_up_policy = Arc::new(ConfiguredSignUp::builder().mode(mode).build());
            let org = create_org(
                &auth,
                NewOrg::builder()
                    .details(TenantDetails::new(
                        format!("Invitation {index}"),
                        TenantSlug::try_from(format!("invitation-{index}"))?,
                    )?)
                    .creator(account_id_of(&harness, "alice").await?)
                    .channel(ActorChannel::WebApi)
                    .build(),
            )
            .await?;
            let caller = token_caller(&auth, token(&browser)?, &org.tenant.slug).await?;
            let invite = OrgPersonInvitation::builder()
                .namespace(org.tenant.slug.clone())
                .actor_account_id(account_id_of(&harness, "alice").await?)
                .email("bob@example.com")
                .username("bob")
                .name("Bob")
                .role(OrgRole::Member)
                .caller(caller)
                .build();
            assert_invitation_existing(&auth, &invite, token(&browser)?).await?;
            let fresh = OrgPersonInvitation {
                email: format!("fresh-{index}@example.com"),
                username: format!("fresh-{index}"),
                name: "Fresh".into(),
                ..invite
            };
            assert_invitation_new(&harness, &auth, &fresh, &store, mode).await?;
        }
        guard.finish().await
    })
    .await
}

async fn assert_invitation_existing(
    auth: &AuthState,
    invitation: &OrgPersonInvitation,
    browser: &str,
) -> Result<()> {
    let added = invite_org_person(
        auth,
        invitation.clone(),
        || async { anyhow::bail!("existing accounts must not call the provider") },
        |_| async { anyhow::bail!("existing accounts need no provider cleanup") },
    )
    .await?;
    assert!(matches!(
        invite_org_person(
            auth,
            invitation.clone(),
            || async { anyhow::bail!("duplicate must not call the provider") },
            |_| async { Ok(()) }
        )
        .await,
        Err(InviteOrgPersonError::AddPerson(
            AddOrgPersonError::AlreadyMember
        ))
    ));
    let slug = &invitation.namespace;
    response_json(
        auth_request(
            auth,
            Method::DELETE,
            &format!("/namespaces/{slug}/people/{}", added.id),
            json!({"confirm":true}),
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let returning = OrgPersonInvitation {
        name: "Changed".into(),
        ..invitation.clone()
    };
    let restored = invite_org_person(
        auth,
        returning,
        || async { anyhow::bail!("restoration must not call the provider") },
        |_| async { Ok(()) },
    )
    .await?;
    assert_eq!(restored.id, added.id);
    assert_eq!(restored.name, added.name);
    assert!(restored.created_at >= added.created_at);
    assert_eq!(restored.removed_at, None);
    Ok(())
}

async fn assert_invitation_new(
    harness: &AuthHarness,
    auth: &AuthState,
    invitation: &OrgPersonInvitation,
    store: &identity_fixture::FakeHostedStore,
    mode: SignUpMode,
) -> Result<()> {
    let before = store.request("list", json!({})).await?;
    let before_records = harness.snapshot_records().len();
    let result = invite_org_person(
        auth,
        invitation.clone(),
        || {
            store.provision_invitation(
                NewAccount::builder()
                    .username(invitation.username.clone())
                    .email(Some(invitation.email.clone()))
                    .password(None)
                    .build(),
            )
        },
        |outside| async move {
            store
                .request("delete", json!({"subject":outside.subject}))
                .await?;
            Ok(())
        },
    )
    .await;
    let records = harness
        .snapshot_records()
        .into_iter()
        .skip(before_records)
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        !records
            .iter()
            .any(|record| record.operation == WriteOperation::CreateSetupLink)
    );
    if mode == SignUpMode::Closed {
        assert!(matches!(
            result,
            Err(InviteOrgPersonError::Inbound(
                InboundError::SignUpNotAllowed
            ))
        ));
        assert_eq!(store.request("list", json!({})).await?, before);
        assert!(records.is_empty());
    } else {
        let person = result?;
        assert_eq!(person.username, invitation.username);
        assert_eq!(
            records
                .iter()
                .filter(|record| record.operation == WriteOperation::CreateAccount)
                .count(),
            1
        );
    }
    assert_invitation_has_no_setup_link(auth, &invitation.email).await
}

async fn assert_invitation_has_no_setup_link(auth: &AuthState, email: &str) -> Result<()> {
    let mut restrictive = auth.clone();
    restrictive.sign_up_policy = Arc::new(
        ConfiguredSignUp::builder()
            .mode(SignUpMode::InviteOnly)
            .build(),
    );
    assert!(
        matches!(
            AccountInbound::new(restrictive)
                .get_sign_up_policy(email, None)
                .await,
            Err(InboundError::SignUpNotAllowed)
        ),
        "invitation must leave no live addressed setup link"
    );
    Ok(())
}

#[tokio::test]
async fn invite_org_person_refuses_non_admin_and_concurrent_demotion_before_account_creation()
-> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let seed = past_org_id(1);
        harness.create_org(seed, "seed").await?;
        let (auth, _) = harness
            .apply_org(seed, "seed", &["alice", "bob", "carol"])
            .await?;
        let alice = create_browser_session(&auth, "alice").await?;
        let bob = create_browser_session(&auth, "bob").await?;
        let (invitation, bob_person) =
            invitation_actor_fixture(&harness, &auth, token(&alice)?).await?;
        let slug = &invitation.namespace;
        let carol = create_browser_session(&auth, "carol").await?;
        let member_invitation = OrgPersonInvitation {
            actor_account_id: account_id_of(&harness, "carol").await?,
            caller: token_caller(&auth, token(&carol)?, slug).await?,
            ..invitation.clone()
        };
        assert_invitation_role_refusal(&harness, &auth, member_invitation).await?;
        let stale_bob = OrgPersonInvitation {
            actor_account_id: account_id_of(&harness, "bob").await?,
            caller: token_caller(&auth, token(&bob)?, slug).await?,
            ..invitation.clone()
        };
        set_invitation_role(&auth, token(&alice)?, slug, &bob_person.id, "member").await?;
        assert_invitation_role_refusal(&harness, &auth, stale_bob).await?;
        set_invitation_role(&auth, token(&alice)?, slug, &bob_person.id, "admin").await?;
        assert_invitation_join_failure_rolls_back(&harness, &auth, &invitation).await?;
        for change in [InvitationAdminChange::Demote, InvitationAdminChange::Remove] {
            assert_invitation_admin_change_cleanup(
                &harness,
                &auth,
                &invitation,
                token(&bob)?,
                change,
            )
            .await?;
            if matches!(change, InvitationAdminChange::Demote) {
                set_invitation_role(
                    &auth,
                    token(&bob)?,
                    slug,
                    &invitation.caller.person_id,
                    "admin",
                )
                .await?;
            }
        }
        Ok(())
    })
    .await
}

async fn invitation_actor_fixture(
    harness: &AuthHarness,
    auth: &AuthState,
    browser: &str,
) -> Result<(OrgPersonInvitation, Person)> {
    let org = create_org(
        auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Invitations".into(),
                TenantSlug::try_from("invite-org".to_owned())?,
            )?)
            .creator(account_id_of(harness, "alice").await?)
            .channel(ActorChannel::WebApi)
            .build(),
    )
    .await?;
    let caller = token_caller(auth, browser, &org.tenant.slug).await?;
    let join = OrgPersonJoin::builder()
        .tenant_id(Uuid::parse_str(&org.tenant.id)?)
        .actor_account_id(account_id_of(harness, "alice").await?)
        .target_account_id(account_id_of(harness, "bob").await?)
        .username("bob")
        .name("Bob")
        .role(OrgRole::Admin)
        .caller(caller.clone())
        .build();
    let bob_person = add_org_person(auth, join.clone()).await?;
    let member = OrgPersonJoin {
        target_account_id: account_id_of(harness, "carol").await?,
        username: "carol".into(),
        name: "Carol".into(),
        role: OrgRole::Member,
        ..join
    };
    add_org_person(auth, member).await?;
    let invitation = OrgPersonInvitation::builder()
        .namespace(org.tenant.slug.clone())
        .actor_account_id(account_id_of(harness, "alice").await?)
        .email("refused@example.com")
        .username("refused")
        .name("Refused")
        .role(OrgRole::Member)
        .caller(caller)
        .build();
    Ok((invitation, bob_person))
}

async fn assert_invitation_role_refusal(
    harness: &AuthHarness,
    auth: &AuthState,
    invitation: OrgPersonInvitation,
) -> Result<()> {
    let before_records = harness.snapshot_records().len();
    let result = invite_org_person(
        auth,
        invitation,
        || async { anyhow::bail!("refused actor must not reach provider") },
        |_| async { anyhow::bail!("no identity should need cleanup") },
    )
    .await;
    assert!(matches!(
        result,
        Err(InviteOrgPersonError::AddPerson(
            AddOrgPersonError::RoleNotAllowed { .. }
        ))
    ));
    assert!(
        harness
            .snapshot_records()
            .into_iter()
            .skip(before_records)
            .flatten()
            .next()
            .is_none()
    );
    Ok(())
}

async fn set_invitation_role(
    auth: &AuthState,
    browser: &str,
    slug: &str,
    person: &str,
    role: &str,
) -> Result<()> {
    response_json(
        auth_request(
            auth,
            Method::PATCH,
            &format!("/namespaces/{slug}/people/{person}"),
            json!({"role":role}),
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

#[derive(Clone, Debug)]
struct RefuseOrgPerson;

impl CallerPolicy for RefuseOrgPerson {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let answer = if call.operation == CallOperation::Write(WriteOperation::AddPerson) {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.invitation_refused")
                    .sentence("Org invitation refused.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(answer)).boxed()
    }
}

async fn assert_invitation_join_failure_rolls_back(
    harness: &AuthHarness,
    auth: &AuthState,
    invitation: &OrgPersonInvitation,
) -> Result<()> {
    let mut refusing = auth.clone();
    refusing.library = harness
        .state_with_policy(Arc::new(RefuseOrgPerson))?
        .library;
    let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
    let store = identity_fixture::FakeHostedStore::new(issuer.url.clone());
    let cleanup_store = &store;
    let outside = OnceLock::new();
    let before = store.request("list", json!({})).await?;
    let result = invite_org_person(
        &refusing,
        invitation.clone(),
        || async {
            let identity = store
                .provision_invitation(
                    NewAccount::builder()
                        .username(invitation.username.clone())
                        .email(Some(invitation.email.clone()))
                        .password(None)
                        .build(),
                )
                .await?;
            outside
                .set(identity.clone())
                .map_err(|_| anyhow::anyhow!("provider called twice"))?;
            Ok(identity)
        },
        |identity| async move {
            cleanup_store
                .request("delete", json!({"subject":identity.subject}))
                .await?;
            Ok(())
        },
    )
    .await;
    assert!(
        matches!(result, Err(InviteOrgPersonError::AddPerson(AddOrgPersonError::Caller(CallerError::Refused(refusal))))
        if refusal.code == "test.invitation_refused")
    );
    assert_eq!(store.request("list", json!({})).await?, before);
    assert!(
        matches!(
            AccountInbound::new(auth.clone())
                .ensure_account(outside.get().context("provider identity")?.clone())
                .await,
            Err(InboundError::SignUpNotAllowed)
        ),
        "failed org join must roll back the preceding Personal account creation"
    );
    guard.finish().await
}

#[derive(Clone, Copy, Debug)]
enum InvitationAdminChange {
    Demote,
    Remove,
}

async fn apply_invitation_admin_change(
    auth: &AuthState,
    invitation: &OrgPersonInvitation,
    browser: &str,
    change: InvitationAdminChange,
) -> Result<()> {
    if matches!(change, InvitationAdminChange::Demote) {
        return set_invitation_role(
            auth,
            browser,
            &invitation.namespace,
            &invitation.caller.person_id,
            "member",
        )
        .await;
    }
    response_json(
        auth_request(
            auth,
            Method::DELETE,
            &format!(
                "/namespaces/{}/people/{}",
                invitation.namespace, invitation.caller.person_id
            ),
            json!({"confirm":true}),
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn assert_invitation_admin_change_cleanup(
    harness: &AuthHarness,
    auth: &AuthState,
    invitation: &OrgPersonInvitation,
    browser: &str,
    change: InvitationAdminChange,
) -> Result<()> {
    let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
    let store = identity_fixture::FakeHostedStore::new(issuer.url.clone());
    let cleanup_store = &store;
    let before = store.request("list", json!({})).await?;
    let outside = Arc::new(OnceLock::new());
    let before_records = harness.snapshot_records().len();
    let result = invite_org_person(
        auth,
        invitation.clone(),
        || async {
            let identity = store
                .provision_invitation(
                    NewAccount::builder()
                        .username(invitation.username.clone())
                        .email(Some(invitation.email.clone()))
                        .password(None)
                        .build(),
                )
                .await?;
            outside
                .set(identity.clone())
                .map_err(|_| anyhow::anyhow!("provider called twice"))?;
            // This API write must finish while the provider callback is active: no DB transaction spans it.
            apply_invitation_admin_change(auth, invitation, browser, change).await?;
            Ok(identity)
        },
        |identity| async move {
            cleanup_store
                .request("delete", json!({"subject":identity.subject}))
                .await?;
            Ok(())
        },
    )
    .await;
    match change {
        InvitationAdminChange::Demote => assert!(matches!(
            result,
            Err(InviteOrgPersonError::AddPerson(
                AddOrgPersonError::RoleNotAllowed { .. }
            ))
        )),
        InvitationAdminChange::Remove => assert!(matches!(
            result,
            Err(InviteOrgPersonError::AddPerson(AddOrgPersonError::NotFound))
        )),
    }
    assert_eq!(store.request("list", json!({})).await?, before);
    assert_invitation_account_absent(
        harness,
        auth,
        outside.get().context("provisioned identity")?.clone(),
        before_records,
    )
    .await?;
    guard.finish().await
}

async fn assert_invitation_account_absent(
    harness: &AuthHarness,
    auth: &AuthState,
    outside: lorebay_auth::OutsideAccount,
    before_records: usize,
) -> Result<()> {
    assert!(
        !harness
            .snapshot_records()
            .into_iter()
            .skip(before_records)
            .flatten()
            .any(|record| matches!(
                record.operation,
                WriteOperation::CreateAccount | WriteOperation::CreateSetupLink
            ))
    );
    assert!(
        matches!(
            AccountInbound::new(auth.clone())
                .ensure_account(outside)
                .await,
            Err(InboundError::SignUpNotAllowed)
        ),
        "refused invitation must leave no account or identity link"
    );
    Ok(())
}

async fn assert_admin_adds_independent_person(
    harness: &AuthHarness,
    auth: &AuthState,
    org: &CreatedOrg,
    browser: &str,
) -> Result<()> {
    let caller = token_caller(auth, browser, &org.tenant.slug).await?;
    let alice = account_id_of(harness, "alice").await?;
    let bob = account_id_of(harness, "bob").await?;
    let carol = account_id_of(harness, "carol").await?;
    let join = OrgPersonJoin::builder()
        .tenant_id(Uuid::parse_str(&org.tenant.id)?)
        .actor_account_id(alice)
        .target_account_id(bob)
        .username("bob")
        .name("Bob")
        .role(OrgRole::Member)
        .caller(caller.clone())
        .build();
    harness.take_records();
    let added = add_org_person(auth, join.clone()).await?;
    assert_ne!(added.id, caller.person_id);
    assert_single_org_add(harness, &caller);
    assert!(matches!(
        add_org_person(auth, join.clone()).await,
        Err(AddOrgPersonError::AlreadyMember)
    ));
    let people = org_people(auth, browser, &org.tenant.slug).await?;
    assert!(
        people["items"]
            .as_array()
            .context("org people")?
            .iter()
            .any(|person| person["id"] == added.id && person["username"] == "bob")
    );
    assert_org_member_cannot_add(auth, &org.tenant.slug, &join, carol).await?;
    assert_personal_join_refusals(harness, auth, browser, &join).await?;
    assert_org_restore(harness, auth, browser, &join, &added).await
}

fn assert_single_org_add(harness: &AuthHarness, caller: &Caller) {
    let commits = harness.take_records();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].len(), 1);
    assert_eq!(commits[0][0].operation, WriteOperation::AddPerson);
    assert_eq!(commits[0][0].caller.as_ref(), Some(caller));
}

async fn org_people(auth: &AuthState, browser: &str, slug: &str) -> Result<Value> {
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/{slug}/people"),
            Value::Null,
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

async fn assert_org_member_cannot_add(
    auth: &AuthState,
    slug: &str,
    join: &OrgPersonJoin,
    target: Uuid,
) -> Result<()> {
    let bob = create_browser_session(auth, "bob").await?;
    let caller = token_caller(auth, token(&bob)?, slug).await?;
    assert_eq!(caller.org_role, Some(OrgRole::Member));
    let before = org_people(auth, token(&bob)?, slug).await?;
    let member_join = OrgPersonJoin {
        actor_account_id: join.target_account_id,
        target_account_id: target,
        username: "carol".into(),
        name: "Carol".into(),
        caller,
        ..join.clone()
    };
    assert!(matches!(
        add_org_person(auth, member_join).await,
        Err(AddOrgPersonError::RoleNotAllowed { .. })
    ));
    assert_eq!(org_people(auth, token(&bob)?, slug).await?, before);
    Ok(())
}

async fn assert_personal_join_refusals(
    harness: &AuthHarness,
    auth: &AuthState,
    browser: &str,
    join: &OrgPersonJoin,
) -> Result<()> {
    let personal = harness.personal_tenant("alice").await?;
    let own = OrgPersonJoin {
        tenant_id: Uuid::parse_str(&personal.id)?,
        caller: token_caller(auth, browser, &personal.slug).await?,
        ..join.clone()
    };
    assert!(matches!(
        add_org_person(auth, own).await,
        Err(AddOrgPersonError::PersonalNamespace { .. })
    ));
    let foreign = harness.personal_tenant("bob").await?;
    let foreign_join = OrgPersonJoin {
        tenant_id: Uuid::parse_str(&foreign.id)?,
        ..join.clone()
    };
    assert!(
        matches!(
            add_org_person(auth, foreign_join).await,
            Err(AddOrgPersonError::NotFound)
        ),
        "foreign Personal namespace must not reveal its kind or name"
    );
    Ok(())
}

async fn assert_org_restore(
    harness: &AuthHarness,
    auth: &AuthState,
    browser: &str,
    join: &OrgPersonJoin,
    added: &Person,
) -> Result<()> {
    response_json(
        auth_request(
            auth,
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", added.id),
            json!({"confirm":true}),
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    harness.take_records();
    let returning = OrgPersonJoin {
        name: "Bob Returned".into(),
        role: OrgRole::Admin,
        ..join.clone()
    };
    sleep(Duration::from_millis(2)).await;
    let restored = add_org_person(auth, returning).await?;
    assert_eq!(restored.id, added.id);
    assert_eq!(restored.name, added.name);
    assert!(restored.created_at > added.created_at);
    assert_eq!(restored.removed_at, None);
    assert_single_org_add(harness, &join.caller);
    assert_restored_bob_timestamps(auth, browser, join, &added.id, restored.created_at).await
}

async fn assert_restored_bob_timestamps(
    auth: &AuthState,
    browser: &str,
    join: &OrgPersonJoin,
    bob_id: &str,
    created_at: i64,
) -> Result<()> {
    let expected_added_at = serde_json::to_value(ApiTime(
        DateTime::from_timestamp_millis(created_at).context("restored created_at")?,
    ))?;
    let people = org_people(auth, browser, "org-a").await?;
    let bob = people["items"]
        .as_array()
        .context("org people")?
        .iter()
        .find(|person| person["id"] == bob_id)
        .context("restored Bob")?;
    assert_eq!(bob["username"], "bob");
    assert_eq!(bob["added_at"], expected_added_at);
    let session = create_browser_session(auth, "bob").await?;
    let namespaces = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces",
            Value::Null,
            Some(token(&session)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let org = namespaces["items"]
        .as_array()
        .context("namespaces")?
        .iter()
        .find(|item| item["id"] == join.tenant_id.to_string())
        .context("restored org membership")?;
    assert_eq!(org["role"], "admin");
    assert_eq!(org["joined_at"], expected_added_at);
    Ok(())
}

async fn setup_waiting_request(
    harness: &AuthHarness,
    auth: &AuthState,
    alice_token: &str,
    bob_token: &str,
) -> Result<()> {
    let alice = token_caller(auth, alice_token, "org-z").await?;
    let bob = token_caller(auth, bob_token, "org-z").await?;
    create_space_as_owner(
        &harness.state.library,
        &alice,
        NewSpace::new("Shared".into(), None)?,
    )
    .await?;
    add_space_member(
        &harness.state.library,
        &alice,
        "shared",
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    harness
        .state
        .library
        .run_write(async |write| {
            submit_person_request(
                write,
                &bob,
                PersonRequestSource::Space("shared"),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "docs/intro".into(),
                        None,
                        "Summary".into(),
                        "Body".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    Ok(())
}

async fn expected_alice_namespaces(
    harness: &AuthHarness,
    org_z: Uuid,
    org_a: Uuid,
) -> Result<Vec<Value>> {
    let personal = harness.personal_tenant("alice").await?;
    let personal_person = harness.people_in(&personal.id).await?.remove(0);
    let org_z_person = harness
        .people_in(&org_z.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "alice")
        .context("missing alice in org-z")?;
    let org_a_person = harness
        .people_in(&org_a.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "alice")
        .context("missing alice in org-a")?;
    let transaction = harness.state.database.connection().begin().await?;
    let orgs = tenants_by_id(&transaction, &[org_z.to_string(), org_a.to_string()]).await?;
    transaction.commit().await?;
    Ok(vec![
        expected_namespace_item(&personal, &personal_person, ("personal", None), 0)?,
        expected_namespace_item(
            &orgs[&org_z.to_string()],
            &org_z_person,
            ("org", Some("member")),
            1,
        )?,
        expected_namespace_item(
            &orgs[&org_a.to_string()],
            &org_a_person,
            ("org", Some("admin")),
            0,
        )?,
    ])
}

fn expected_namespace_item(
    tenant: &Tenant,
    person: &Person,
    (kind, role): (&str, Option<&str>),
    waiting: u64,
) -> Result<Value> {
    let joined_at =
        DateTime::from_timestamp_millis(person.created_at).context("invalid person created_at")?;
    let mut item = json!({
        "id": tenant.id,
        "slug": tenant.slug,
        "name": tenant.name,
        "kind": kind,
        "role": role,
        "joined_at": ApiTime(joined_at),
        "waiting": waiting,
    });
    if kind == "personal" {
        item["name"] = json!(format!("{}'s org", tenant.name));
        item["person_name"] = json!(tenant.name);
    }
    Ok(item)
}

async fn assert_alice_namespaces(
    auth: &AuthState,
    alice_token: &str,
    expected_alice: &[Value],
) -> Result<String> {
    let full = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces",
            Value::Null,
            Some(alice_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(full["items"], json!(expected_alice));
    assert_eq!(full["next_cursor"], Value::Null);
    let mut cursor: Option<String> = None;
    let mut first_cursor = None;
    let mut paged = Vec::new();
    for _ in 0..expected_alice.len() {
        let path = cursor.as_deref().map_or_else(
            || "/namespaces?limit=1".to_owned(),
            |c| format!("/namespaces?limit=1&cursor={c}"),
        );
        let page = response_json(
            auth_request(auth, Method::GET, &path, Value::Null, Some(alice_token)).await?,
            StatusCode::OK,
        )
        .await?;
        let items = page["items"].as_array().context("items array")?;
        assert_eq!(items.len(), 1);
        paged.push(items[0].clone());
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if first_cursor.is_none() {
            first_cursor.clone_from(&cursor);
        }
    }
    assert_eq!(paged, expected_alice);
    assert_eq!(cursor, None);
    first_cursor.context("missing first page cursor")
}

async fn assert_bob_namespaces(
    harness: &AuthHarness,
    auth: &AuthState,
    bob_token: &str,
    org_z: Uuid,
) -> Result<()> {
    let bob_personal = harness.personal_tenant("bob").await?;
    let bob_personal_person = harness.people_in(&bob_personal.id).await?.remove(0);
    let bob_org_person = harness
        .people_in(&org_z.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "bob")
        .context("missing bob in org-z")?;
    let transaction = harness.state.database.connection().begin().await?;
    let org = tenants_by_id(&transaction, from_ref(&org_z.to_string()))
        .await?
        .remove(&org_z.to_string())
        .context("missing org-z")?;
    transaction.commit().await?;
    let bob_page = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces",
            Value::Null,
            Some(bob_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(
        bob_page["items"],
        json!([
            expected_namespace_item(&bob_personal, &bob_personal_person, ("personal", None), 0)?,
            expected_namespace_item(&org, &bob_org_person, ("org", Some("member")), 0)?,
        ])
    );
    assert_eq!(bob_page["next_cursor"], Value::Null);
    Ok(())
}

async fn assert_namespace_query_refusals(
    auth: &AuthState,
    alice_token: &str,
    bob_token: &str,
    alice_cursor: &str,
) -> Result<()> {
    let invalid = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces?limit=0",
            Value::Null,
            Some(alice_token),
        )
        .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(
        invalid,
        json!({
            "type": "about:blank",
            "title": "Validation failed",
            "status": 422,
            "code": "validation.failed",
            "detail": "Send a limit from 1 to 100.",
            "exit_code": 2,
            "errors": [{"field": "limit", "code": "out_of_range", "detail": "Send a limit from 1 to 100."}]
        })
    );
    let foreign = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces?cursor={alice_cursor}"),
            Value::Null,
            Some(bob_token),
        )
        .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(
        foreign,
        json!({
            "type": "about:blank",
            "title": "Validation failed",
            "status": 422,
            "code": "validation.failed",
            "detail": "Send a cursor this list returned.",
            "exit_code": 2,
            "errors": [{"field": "cursor", "code": "invalid", "detail": "Send a cursor this list returned."}]
        })
    );
    Ok(())
}

async fn assert_removed_org_and_policy_refusal(
    harness: &AuthHarness,
    auth: &AuthState,
    alice_browser: &str,
    expected_alice: &[Value],
    org_a_id: &str,
) -> Result<()> {
    let after_removal = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces",
            Value::Null,
            Some(alice_browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(
        after_removal["items"],
        json!([expected_alice[0].clone(), expected_alice[2].clone()])
    );
    assert_eq!(after_removal["next_cursor"], Value::Null);
    let refusing = harness.state_with_policy(Arc::new(RefuseOrgCount {
        tenant_id: org_a_id.to_owned(),
    }))?;
    let refused = response_json(
        auth_request(
            &refusing,
            Method::GET,
            "/namespaces",
            Value::Null,
            Some(alice_browser),
        )
        .await?,
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(
        refused,
        json!({
            "type": "about:blank",
            "title": "Not allowed",
            "status": 403,
            "code": "test.count_refused",
            "detail": "Waiting count is refused.",
            "exit_code": 1
        })
    );
    Ok(())
}

/// A server's config with its live sign-in limit and hourly start limit.
type LimitConfig = (Config, u32, u32);

fn cap_rate_config(limit: u32, rate_limit: u32) -> LimitConfig {
    let config = Config::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .build();
    (config, limit, rate_limit)
}

async fn setup_limit_harness(
    db: &TestDatabase,
    config: LimitConfig,
) -> Result<(AuthHarness, AuthState, Uuid, Value)> {
    let harness = AuthHarness::new(db).await?;
    finish_limit_harness(harness, config).await
}

async fn finish_limit_harness(
    mut harness: AuthHarness,
    (config, limit, rate_limit): LimitConfig,
) -> Result<(AuthHarness, AuthState, Uuid, Value)> {
    // The hourly window scenarios move the clock hours past the sign-in.
    harness.sign_in.advanced.access_token = Some("24h".into());
    let timers = timers_with_retention(Duration::from_secs(30 * 86_400));
    harness
        .configure_with_timers(config, timers, harness.store.clone(), Vec::new())
        .await?;
    harness.state.settings.agent_sign_in_limit = limit;
    harness.state.settings.agent_sign_in_rate_limit =
        NonZeroU32::new(rate_limit).context("a positive start limit")?;
    let org_a = past_org_id(1);
    let org_b = past_org_id(2);
    harness.create_org(org_a, "org-a").await?;
    harness.create_org(org_b, "org-b").await?;
    harness.apply_users(org_b, "org-b", &["alice"]).await?;
    let (auth, _) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let browser = create_browser_session(&auth, "alice").await?;
    Ok((harness, auth, org_b, browser))
}

async fn register_named_client(auth: &AuthState, name: &str) -> Result<String> {
    let reg = response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/register",
            json!({
                "client_name": name,
                "redirect_uris": [OAUTH_REDIRECT],
                "token_endpoint_auth_method": "none"
            }),
            None,
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(reg["client_id"].as_str().context("client_id")?.to_owned())
}

fn auth_input_for(auth: &AuthState, namespace: &str, client_id: &str) -> Result<Value> {
    let org_id = auth.org_tenant.get().context("missing org tenant")?;
    Ok(json!({
        "client_id": client_id,
        "redirect_uri": OAUTH_REDIRECT,
        "response_type": "code",
        "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/{namespace}/{org_id}", auth.bases.mcp.as_str().trim_end_matches('/'))
    }))
}

async fn post_sign_in_decision(
    auth: &AuthState,
    namespace: &str,
    bearer: &str,
    body: Value,
    idem_key: Option<&str>,
) -> Result<Response> {
    let path = format!("/namespaces/{namespace}/sign-ins");
    match idem_key {
        Some(key) => {
            auth_request_with_headers(
                auth,
                (Method::POST, &path),
                body,
                Some(bearer),
                &[("idempotency-key", key)],
            )
            .await
        }
        None => auth_request(auth, Method::POST, &path, body, Some(bearer)).await,
    }
}

fn code_from_redirect(decision: &Value) -> Result<String> {
    let redirect = Url::parse(decision["redirect"].as_str().context("redirect")?)?;
    Ok(redirect
        .query_pairs()
        .find(|(k, _)| k == "code")
        .context("code query")?
        .1
        .into_owned())
}

#[tokio::test]
async fn live_sign_in_cap_counts_active_unended_and_idempotency_exclusions() -> Result<()> {
    with_database(async |db| verify_cap_slot_categories_and_handoffs(db).await).await?;
    with_database(async |db| verify_handoffs_at_cap_and_with_one_remaining_start(db).await).await?;
    with_database(async |db| verify_cap_refusal_does_not_charge_rate_limit(db).await).await?;
    with_database(async |db| verify_default_cap_twenty_five_across_hours(db).await).await
}

async fn decide_json(
    auth: &AuthState,
    (ns, tok): (&str, &str),
    body: Value,
    key: Option<&str>,
    status: StatusCode,
) -> Result<Value> {
    response_json(
        post_sign_in_decision(auth, ns, tok, body, key).await?,
        status,
    )
    .await
}

async fn verify_cap_slot_categories_and_handoffs(db: &TestDatabase) -> Result<()> {
    let (harness, auth, org_b, browser) = setup_limit_harness(db, cap_rate_config(1, 50)).await?;
    let tok = token(&browser)?.to_owned();
    let c1 = register_named_client(&auth, "CapShared").await?;
    let c2 = register_named_client(&auth, "CapShared").await?;
    let i1 = auth_input_for(&auth, "org-a", &c1)?;
    let i2 = auth_input_for(&auth, "org-a", &c2)?;
    read_sign_in_request(&auth, &tok, &i1).await?;
    read_sign_in_request(&auth, &tok, &i2).await?;
    let k1 = Uuid::now_v7().to_string();
    let d1 = decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(&k1),
        StatusCode::CREATED,
    )
    .await?;
    let _d2 = decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i2, "decision": "connect", "posts": false}),
        None,
        StatusCode::CREATED,
    )
    .await?;
    let t1 = response_json(
        exchange_code_response(&auth, &c1, &code_from_redirect(&d1)?).await?,
        StatusCode::OK,
    )
    .await?;
    let sid1 = token_sid(&t1)?;
    let _unnamed_ok = t1;
    assert_cap_402(&auth, &tok, "org-a", 1, &c2).await?;
    let replay = decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(&k1),
        StatusCode::CREATED,
    )
    .await?;
    assert_eq!(replay["outcome"], "done");
    assert!(replay.get("redirect").is_none());
    assert_unused_counts_toward_cap(&harness, &auth, sid1, &c2).await?;
    verify_cancel_and_handoff_idempotency(&auth, &tok, &c2).await?;
    expire_unended_sign_in(&auth, sid1).await?;
    assert_cap_402(&auth, &tok, "org-a", 1, &c2).await?;
    verify_other_tenant_independent_and_disconnect(&harness, &auth, org_b, (&tok, &c2)).await
}

async fn assert_unused_counts_toward_cap(
    harness: &AuthHarness,
    auth: &AuthState,
    sid1: Uuid,
    c2: &str,
) -> Result<()> {
    let t0 = harness.clock.now();
    harness.clock.set(t0 + Duration::from_secs(45 * 86_400));
    let unused_tok = token(&create_browser_session(auth, "alice").await?)?.to_owned();
    let unused_read = auth_json(
        auth,
        (Method::GET, &format!("/namespaces/org-a/sign-ins/{sid1}")),
        Value::Null,
        Some(&unused_tok),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(unused_read["state"], "unused");
    assert_eq!(unused_read["ending"], Value::Null);
    assert_cap_402(auth, &unused_tok, "org-a", 1, c2).await?;
    harness.clock.set(t0);
    Ok(())
}

async fn assert_cap_402(
    auth: &AuthState,
    tok: &str,
    ns: &str,
    limit: u32,
    client: &str,
) -> Result<()> {
    let input = auth_input_for(auth, ns, client)?;
    read_sign_in_request(auth, tok, &input).await?;
    let body = decide_json(
        auth,
        (ns, tok),
        json!({"request": input, "decision": "connect", "posts": false}),
        None,
        StatusCode::PAYMENT_REQUIRED,
    )
    .await?;
    assert_eq!(body["code"], "agent_sign_in.too_many");
    assert_eq!(body["exit_code"], 1);
    let expected_word = if limit == 1 {
        "1 connected tool".to_owned()
    } else {
        format!("{limit} connected tools")
    };
    assert_eq!(
        body["detail"],
        format!(
            "You can have up to {expected_word} in {ns} · set by this server. Disconnect a connected tool or agent to connect another."
        )
    );
    Ok(())
}

async fn verify_cancel_and_handoff_idempotency(
    auth: &AuthState,
    tok: &str,
    c2: &str,
) -> Result<()> {
    let owner = token_caller(auth, token(&cli_sign_in(auth, "alice").await?)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let c3 = register_named_client(auth, "CapCancel").await?;
    let i3 = auth_input_for(auth, "org-a", &c3)?;
    read_sign_in_request(auth, tok, &i3).await?;
    let k_cancel = Uuid::now_v7().to_string();
    let canceled = decide_json(
        auth,
        ("org-a", tok),
        json!({"request": i3, "decision": "cancel"}),
        Some(&k_cancel),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(canceled["outcome"], "done");
    assert!(
        canceled["redirect"]
            .as_str()
            .context("cancel redirect")?
            .contains("error=access_denied")
    );
    let cancel_replay = decide_json(
        auth,
        ("org-a", tok),
        json!({"request": i3, "decision": "cancel"}),
        Some(&k_cancel),
        StatusCode::OK,
    )
    .await?;
    assert!(cancel_replay.get("redirect").is_none());
    let mismatch = decide_json(
        auth,
        ("org-a", tok),
        json!({"request": i3, "decision": "connect", "posts": false}),
        Some(&k_cancel),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(mismatch["code"], "idempotency.key_reused");
    verify_second_agent_handoff_at_cap(auth, tok, c2, &prompt).await
}

async fn handoff_request_id(
    auth: &AuthState,
    tok: &str,
    agent_tok: &Value,
    prompt: &SpaceJoinPrompt,
    name: &str,
) -> Result<String> {
    let join_path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    let wait = auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": name, "code": prompt.join_code, "new_agent": true}),
        Some(token(agent_tok)?),
        StatusCode::ACCEPTED,
    )
    .await?;
    let short_tok = wait["short_link"]
        .as_str()
        .context("short_link")?
        .rsplit('/')
        .next()
        .context("tok")?;
    Ok(auth_json(
        auth,
        (Method::GET, &format!("/namespaces/org-a/links/{short_tok}")),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?["request"]
        .as_str()
        .context("req")?
        .to_owned())
}

async fn verify_second_agent_handoff_at_cap(
    auth: &AuthState,
    tok: &str,
    client_other: &str,
    prompt: &SpaceJoinPrompt,
) -> Result<()> {
    let list = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/sign-ins"),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    let sid_unused = list["items"][0]["id"]
        .as_str()
        .context("unused sid")?
        .to_owned();
    auth_json(
        auth,
        (
            Method::POST,
            &format!("/namespaces/org-a/sign-ins/{sid_unused}/disconnect"),
        ),
        json!({"confirm": true}),
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    let (client_live, code_live) = register_and_authorize(auth, tok, "CapShared").await?;
    let live_tok = response_json(
        exchange_code_response(auth, &client_live, &code_live).await?,
        StatusCode::OK,
    )
    .await?;
    let alpha = auth_json(
        auth,
        (
            Method::POST,
            &format!("/namespaces/org-a/spaces/{}/join", prompt.space.id),
        ),
        json!({"name": "Alpha", "code": prompt.join_code}),
        Some(token(&live_tok)?),
        StatusCode::OK,
    )
    .await?["agent"]["id"]
        .as_str()
        .context("alpha")?
        .to_owned();
    assert_cap_402(auth, tok, "org-a", 1, client_other).await?;
    let req_id = handoff_request_id(auth, tok, &live_tok, prompt, "Beta").await?;
    let k_ho = Uuid::now_v7().to_string();
    let ho_ok = decide_json(auth, ("org-a", tok), json!({"request": req_id, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), Some(&k_ho), StatusCode::CREATED).await?;
    assert!(ho_ok.get("redirect").is_none());
    let ho_replay = decide_json(auth, ("org-a", tok), json!({"request": req_id, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), Some(&k_ho), StatusCode::CREATED).await?;
    assert!(ho_replay.get("redirect").is_none());
    Ok(())
}

async fn confirm_second_sign_in_handoff(
    auth: &AuthState,
    tok: &str,
    (agent_tok, prompt): (&Value, &SpaceJoinPrompt),
    (agent_id, name): (&str, &str),
) -> Result<Value> {
    let req_id = second_sign_in_request_id(auth, tok, (agent_tok, prompt), name).await?;
    decide_json(
        auth,
        ("org-a", tok),
        json!({"request": req_id, "decision": "connect", "agent": agent_id, "name": name, "posts": false}),
        None,
        StatusCode::CREATED,
    )
    .await
}

async fn join_alpha_agent(
    auth: &AuthState,
    prompt: &SpaceJoinPrompt,
    agent_tok: &Value,
) -> Result<String> {
    let join_path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    Ok(auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": "Alpha", "code": prompt.join_code}),
        Some(token(agent_tok)?),
        StatusCode::OK,
    )
    .await?["agent"]["id"]
        .as_str()
        .context("alpha")?
        .to_owned())
}

async fn setup_space_and_alpha(
    auth: &AuthState,
    tok: &str,
) -> Result<(SpaceJoinPrompt, Value, String)> {
    let owner = token_caller(auth, token(&cli_sign_in(auth, "alice").await?)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let (c1, code1) = register_and_authorize(auth, tok, "SharedTool").await?;
    let t1 = response_json(
        exchange_code_response(auth, &c1, &code1).await?,
        StatusCode::OK,
    )
    .await?;
    let alpha = join_alpha_agent(auth, &prompt, &t1).await?;
    Ok((prompt, t1, alpha))
}

async fn verify_handoffs_at_cap_and_with_one_remaining_start(db: &TestDatabase) -> Result<()> {
    let (_harness, auth, _org_b, browser) = setup_limit_harness(db, cap_rate_config(3, 3)).await?;
    let tok = token(&browser)?.to_owned();
    let (prompt, _, alpha) = setup_space_and_alpha(&auth, &tok).await?;
    let (c2, code2) = register_and_authorize(&auth, &tok, "SharedTool").await?;
    let t2 = response_json(
        exchange_code_response(&auth, &c2, &code2).await?,
        StatusCode::OK,
    )
    .await?;
    confirm_second_sign_in_handoff(&auth, &tok, (&t2, &prompt), (&alpha, "Alpha")).await?;
    let req_beta = handoff_request_id(&auth, &tok, &t2, &prompt, "Beta").await?;
    decide_json(&auth, ("org-a", &tok), json!({"request": req_beta, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), None, StatusCode::CREATED).await?;
    let (c3, code3) = register_and_authorize(&auth, &tok, "SharedTool").await?;
    let t3 = response_json(
        exchange_code_response(&auth, &c3, &code3).await?,
        StatusCode::OK,
    )
    .await?;
    let c_over = register_named_client(&auth, "CapExOver").await?;
    assert_cap_402(&auth, &tok, "org-a", 3, &c_over).await?;
    confirm_second_sign_in_handoff(&auth, &tok, (&t3, &prompt), (&alpha, "Alpha")).await?;
    let sid3 = token_sid(&t3)?;
    auth_json(
        &auth,
        (
            Method::POST,
            &format!("/namespaces/org-a/sign-ins/{sid3}/disconnect"),
        ),
        json!({"confirm": true}),
        Some(&tok),
        StatusCode::OK,
    )
    .await?;
    let i_over = auth_input_for(&auth, "org-a", &c_over)?;
    read_sign_in_request(&auth, &tok, &i_over).await?;
    let rate_limited = decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i_over, "decision": "connect", "posts": false}),
        None,
        StatusCode::TOO_MANY_REQUESTS,
    )
    .await?;
    assert_eq!(rate_limited["code"], "agent_sign_in.too_many_connects");
    Ok(())
}

async fn expire_unended_sign_in(auth: &AuthState, sid: Uuid) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    let epoch: chrono::DateTime<chrono::FixedOffset> = "1970-01-01T00:00:00+00:00".parse()?;
    tx.execute(
        Query::update()
            .table(Alias::new("agent_sign_in"))
            .value(Alias::new("refresh_expires_at"), epoch)
            .and_where(Expr::col(Alias::new("id")).eq(sid)),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(())
}

async fn disconnect_org_a_agents(auth: &AuthState, tok: &str) -> Result<()> {
    let agents = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/agents"),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    for agent in agents["items"].as_array().context("agents items")? {
        if let Some(aid) = agent["id"].as_str() {
            let path = format!("/namespaces/org-a/agents/{aid}/disconnect");
            auth_json(
                auth,
                (Method::POST, &path),
                json!({"confirm": true}),
                Some(tok),
                StatusCode::OK,
            )
            .await?;
        }
    }
    Ok(())
}

async fn verify_other_tenant_independent_and_disconnect(
    _harness: &AuthHarness,
    auth: &AuthState,
    org_b: Uuid,
    (tok, c2): (&str, &str),
) -> Result<()> {
    let list = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/sign-ins"),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    let live_sid = list["items"]
        .as_array()
        .context("items")?
        .iter()
        .find(|r| r["ending"] == Value::Null)
        .and_then(|r| r["id"].as_str())
        .context("live sid")?
        .to_owned();
    expire_unended_sign_in(auth, Uuid::parse_str(&live_sid)?).await?;
    assert_cap_402(auth, tok, "org-a", 1, c2).await?;
    let mut b_auth = auth.clone();
    b_auth.org_tenant = lorebay_auth::OrgTenant::default();
    b_auth.org_tenant.set(org_b.to_string())?;
    let (_cb, _code_b) = register_and_authorize(&b_auth, tok, "OrgB").await?;
    let i_a = auth_input_for(auth, "org-a", c2)?;
    read_sign_in_request(auth, tok, &i_a).await?;
    disconnect_org_a_agents(auth, tok).await?;
    let dc_path = format!("/namespaces/org-a/sign-ins/{live_sid}/disconnect");
    auth_json(
        auth,
        (Method::POST, &dc_path),
        json!({"confirm": true}),
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    decide_json(
        auth,
        ("org-a", tok),
        json!({"request": i_a, "decision": "connect", "posts": false}),
        None,
        StatusCode::CREATED,
    )
    .await?;
    Ok(())
}

async fn verify_cap_refusal_does_not_charge_rate_limit(db: &TestDatabase) -> Result<()> {
    let (harness, auth, _org_b, browser) = setup_limit_harness(db, cap_rate_config(1, 1)).await?;
    let tok = token(&browser)?.to_owned();
    let (c1, code1) = register_and_authorize(&auth, &tok, "CapRate1").await?;
    let t1 = response_json(
        exchange_code_response(&auth, &c1, &code1).await?,
        StatusCode::OK,
    )
    .await?;
    let sid1 = token_sid(&t1)?;
    harness
        .clock
        .set(aligned_now()? + Duration::from_secs(3_600));
    let tok = token(&create_browser_session(&auth, "alice").await?)?.to_owned();
    let c2 = register_named_client(&auth, "CapRate2").await?;
    assert_cap_402(&auth, &tok, "org-a", 1, &c2).await?;
    assert_cap_402(&auth, &tok, "org-a", 1, &c2).await?;
    response_json(
        auth_request(
            &auth,
            Method::POST,
            &format!("/namespaces/org-a/sign-ins/{sid1}/disconnect"),
            json!({"confirm": true}),
            Some(&tok),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let i2 = auth_input_for(&auth, "org-a", &c2)?;
    read_sign_in_request(&auth, &tok, &i2).await?;
    response_json(
        post_sign_in_decision(
            &auth,
            "org-a",
            &tok,
            json!({"request": i2, "decision": "connect", "posts": false}),
            None,
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(())
}

async fn connect_client_times(
    auth: &AuthState,
    tok: &str,
    client: &str,
    count: usize,
) -> Result<()> {
    for _ in 0..count {
        let input = auth_input_for(auth, "org-a", client)?;
        read_sign_in_request(auth, tok, &input).await?;
        let d = response_json(
            post_sign_in_decision(
                auth,
                "org-a",
                tok,
                json!({"request": input, "decision": "connect", "posts": false}),
                None,
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        response_json(
            exchange_code_response(auth, client, &code_from_redirect(&d)?).await?,
            StatusCode::OK,
        )
        .await?;
    }
    Ok(())
}

async fn verify_default_cap_twenty_five_across_hours(db: &TestDatabase) -> Result<()> {
    let default_cfg = Config::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .build();
    let (harness, auth, _org_b, browser) = setup_limit_harness(db, (default_cfg, 25, 20)).await?;
    let tok = token(&browser)?.to_owned();
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let client = register_named_client(&auth, "DefClient").await?;
    connect_client_times(&auth, &tok, &client, 20).await?;
    harness.clock.set(t0 + Duration::from_secs(3_600));
    let tok = token(&create_browser_session(&auth, "alice").await?)?.to_owned();
    connect_client_times(&auth, &tok, &client, 5).await?;
    assert_cap_402(&auth, &tok, "org-a", 25, &client).await
}

#[tokio::test]
async fn oauth_token_race_enforces_live_cap_and_commits_code_spend() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _org_b, browser) =
            setup_limit_harness(db, cap_rate_config(2, 50)).await?;
        let tok = token(&browser)?.to_owned();
        let (c_seed, code_seed) = register_and_authorize(&auth, &tok, "RaceSeed").await?;
        let seed_tok = response_json(
            exchange_code_response(&auth, &c_seed, &code_seed).await?,
            StatusCode::OK,
        )
        .await?;
        let sid_seed = token_sid(&seed_tok)?;
        let (ca, code_a) = register_and_authorize(&auth, &tok, "RaceA").await?;
        let (cb, code_b) = register_and_authorize(&auth, &tok, "RaceB").await?;
        let org_a = Uuid::parse_str(auth.org_tenant.get().context("org-a")?)?;
        let alice_person = person_id_in(&harness, org_a, "alice").await?;
        let (res_a, res_b) =
            race_two_code_exchanges(db, &auth, alice_person, (&ca, &code_a), (&cb, &code_b))
                .await?;
        verify_race_winner_loser_and_spent_code(
            (&auth, &tok),
            (sid_seed, &ca, &code_a, &cb, &code_b),
            (res_a, res_b),
        )
        .await
    })
    .await
}

async fn race_two_code_exchanges(
    db: &TestDatabase,
    auth: &AuthState,
    person_id: Uuid,
    (ca, code_a): (&str, &str),
    (cb, code_b): (&str, &str),
) -> Result<(Response, Response)> {
    let (a1, ca, code_a) = (auth.clone(), ca.to_owned(), code_a.to_owned());
    let (a2, cb, code_b) = (auth.clone(), cb.to_owned(), code_b.to_owned());
    if let Some(observer) = db.observer.as_ref() {
        let held = hold_row(
            observer,
            "account_person",
            ("person_id", person_id),
            LockType::Update,
        )
        .await?;
        let t1 = tokio::spawn(async move { exchange_code_response(&a1, &ca, &code_a).await });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |w| {
            w[0].contains("account_person") && w[0].contains("FOR NO KEY UPDATE")
        })
        .await?;
        let t2 = tokio::spawn(async move { exchange_code_response(&a2, &cb, &code_b).await });
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter()
                .all(|q| q.contains("account_person") && q.contains("FOR NO KEY UPDATE"))
        })
        .await?;
        held.commit().await?;
        Ok((t1.await??, t2.await??))
    } else {
        let (r1, r2) = tokio::join!(
            exchange_code_response(&a1, &ca, &code_a),
            exchange_code_response(&a2, &cb, &code_b)
        );
        Ok((r1?, r2?))
    }
}

async fn verify_race_winner_loser_and_spent_code(
    (auth, tok): (&AuthState, &str),
    (sid_seed, ca, code_a, cb, code_b): (Uuid, &str, &str, &str, &str),
    (res_a, res_b): (Response, Response),
) -> Result<()> {
    let (_wc, loser_res, winner_tok, loser_client, loser_code) =
        match (res_a.status(), res_b.status()) {
            (StatusCode::OK, StatusCode::BAD_REQUEST) => (
                code_a,
                res_b,
                response_json(res_a, StatusCode::OK).await?,
                cb,
                code_b,
            ),
            (StatusCode::BAD_REQUEST, StatusCode::OK) => (
                code_b,
                res_a,
                response_json(res_b, StatusCode::OK).await?,
                ca,
                code_a,
            ),
            other => anyhow::bail!("expected one 200 and one 400 race result, got {other:?}"),
        };
    let loser_body = response_json(loser_res, StatusCode::BAD_REQUEST).await?;
    assert_eq!(loser_body["error"], "invalid_grant");
    assert_eq!(
        loser_body["error_description"],
        "You can have up to 2 connected tools in org-a · set by this server. Disconnect a connected tool or agent to connect another."
    );
    let sid_win = token_sid(&winner_tok)?;
    let dc_seed = format!("/namespaces/org-a/sign-ins/{sid_seed}/disconnect");
    auth_json(
        auth,
        (Method::POST, &dc_seed),
        json!({"confirm": true}),
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    assert_spent_and_missing_codes_generic(
        (auth, tok),
        ca,
        (loser_client, loser_code),
        (
            &winner_tok,
            sid_win,
            loser_body["error_description"].as_str().context("desc")?,
        ),
    )
    .await
}

async fn assert_spent_and_missing_codes_generic(
    (auth, tok): (&AuthState, &str),
    ca: &str,
    (loser_client, loser_code): (&str, &str),
    (winner_tok, sid_win, cap_desc): (&Value, Uuid, &str),
) -> Result<()> {
    let retry_spent = response_json(
        exchange_code_response(auth, loser_client, loser_code).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    let generic_grant_desc =
        "The authorization grant is invalid, expired or belongs to another client.";
    assert_eq!(retry_spent["error"], "invalid_grant");
    assert_ne!(retry_spent["error_description"], cap_desc);
    assert_eq!(retry_spent["error_description"], generic_grant_desc);
    auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/session-start"),
        Value::Null,
        Some(token(winner_tok)?),
        StatusCode::OK,
    )
    .await?;
    let dc_win = format!("/namespaces/org-a/sign-ins/{sid_win}/disconnect");
    auth_json(
        auth,
        (Method::POST, &dc_win),
        json!({"confirm": true}),
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    let wrong_ver = auth_json(auth, (Method::POST, "/oauth/token"), json!({"grant_type": "authorization_code", "client_id": ca, "code": "missing", "redirect_uri": OAUTH_REDIRECT, "code_verifier": PKCE_VERIFIER}), None, StatusCode::BAD_REQUEST).await?;
    assert_eq!(wrong_ver["error"], "invalid_grant");
    assert_ne!(wrong_ver["error_description"], cap_desc);
    assert_eq!(
        wrong_ver["error_description"],
        "The authorization grant is invalid, expired or belongs to another client."
    );
    let (cf, code_f) = register_and_authorize(auth, tok, "RaceFresh").await?;
    response_json(
        exchange_code_response(auth, &cf, &code_f).await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn agent_sign_in_start_rate_limit_fixed_hour_window_and_exclusions() -> Result<()> {
    with_database(async |db| verify_rate_limit_singular_and_exclusions(db).await).await?;
    with_database(async |db| verify_second_account_and_one_remaining_handoff_rate(db).await)
        .await?;
    with_database(async |db| verify_rate_limit_default_twenty_cross_tenant(db).await).await
}

async fn assert_rate_limited(
    auth: &AuthState,
    (ns, tok): (&str, &str),
    input: &Value,
    limit: u32,
    (expected_retry_at, expected_retry_after): (SystemTime, &str),
) -> Result<()> {
    read_sign_in_request(auth, tok, input).await?;
    let limited = post_sign_in_decision(
        auth,
        ns,
        tok,
        json!({"request": input, "decision": "connect", "posts": false}),
        None,
    )
    .await?;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        limited
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some(expected_retry_after)
    );
    let body = response_json(limited, StatusCode::TOO_MANY_REQUESTS).await?;
    assert_eq!(body["code"], "agent_sign_in.too_many_connects");
    assert_eq!(body["exit_code"], 1);
    let retry_str = body["retry_at"].as_str().context("retry_at")?;
    let parsed_retry = DateTime::parse_from_rfc3339(retry_str)?.with_timezone(&chrono::Utc);
    assert_eq!(
        parsed_retry,
        DateTime::<chrono::Utc>::from(expected_retry_at)
    );
    let noun = if limit == 1 {
        "1 tool connection".to_owned()
    } else {
        format!("{limit} tool connections")
    };
    assert_eq!(
        body["detail"],
        format!(
            "You've started {noun} this hour. Try again at {} UTC.",
            lorebay_messages::english_clock(lorebay_messages::ceil_minute(parsed_retry))
        )
    );
    Ok(())
}

async fn verify_rate_limit_singular_and_exclusions(db: &TestDatabase) -> Result<()> {
    let (harness, auth, org_b, browser) = setup_limit_harness(db, cap_rate_config(50, 1)).await?;
    let tok = token(&browser)?.to_owned();
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let c1 = register_named_client(&auth, "RateOne").await?;
    let i1 = auth_input_for(&auth, "org-a", &c1)?;
    read_sign_in_request(&auth, &tok, &i1).await?;
    let k1 = Uuid::now_v7().to_string();
    let d1 = decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(&k1),
        StatusCode::CREATED,
    )
    .await?;
    let agent_tok = response_json(
        exchange_code_response(&auth, &c1, &code_from_redirect(&d1)?).await?,
        StatusCode::OK,
    )
    .await?;
    harness.clock.set(t0 + Duration::from_secs(1_800));
    let c2 = register_named_client(&auth, "RateTwo").await?;
    let mut b_auth = auth.clone();
    b_auth.org_tenant = lorebay_auth::OrgTenant::default();
    b_auth.org_tenant.set(org_b.to_string())?;
    let i2 = auth_input_for(&b_auth, "org-b", &c2)?;
    assert_rate_limited(
        &b_auth,
        ("org-b", &tok),
        &i2,
        1,
        (t0 + Duration::from_secs(3_600), "1800"),
    )
    .await?;
    assert_rate_limit_exclusions_and_reset(
        (&harness, &auth, &b_auth),
        &tok,
        (&c1, &i1, &k1, &i2),
        &agent_tok,
        t0,
    )
    .await
}

async fn assert_rate_limit_exclusions_and_reset(
    (harness, auth, b_auth): (&AuthHarness, &AuthState, &AuthState),
    tok: &str,
    (c1, i1, k1, i2): (&str, &Value, &str, &Value),
    agent_tok: &Value,
    t0: SystemTime,
) -> Result<()> {
    decide_json(
        b_auth,
        ("org-b", tok),
        json!({"request": i2, "decision": "cancel"}),
        None,
        StatusCode::OK,
    )
    .await?;
    decide_json(
        auth,
        ("org-a", tok),
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(k1),
        StatusCode::CREATED,
    )
    .await?;
    response_json(
        refresh_oauth_response(auth, c1, agent_tok["refresh_token"].as_str().context("rt")?)
            .await?,
        StatusCode::OK,
    )
    .await?;
    verify_handoff_allowed_under_rate_limit(auth, tok, agent_tok).await?;
    harness
        .clock
        .set(t0 + Duration::from_secs(3_600) - Duration::from_millis(1));
    assert_eq!(
        post_sign_in_decision(
            b_auth,
            "org-b",
            tok,
            json!({"request": i2, "decision": "connect", "posts": false}),
            None
        )
        .await?
        .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    harness.clock.set(t0 + Duration::from_secs(3_600));
    decide_json(
        b_auth,
        ("org-b", tok),
        json!({"request": i2, "decision": "connect", "posts": false}),
        None,
        StatusCode::CREATED,
    )
    .await?;
    Ok(())
}

async fn verify_rate_limit_default_twenty_cross_tenant(db: &TestDatabase) -> Result<()> {
    let default_cfg = Config::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .build();
    let (harness, auth, org_b, browser) = setup_limit_harness(db, (default_cfg, 50, 20)).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let tok = token(&browser)?.to_owned();
    let client = register_named_client(&auth, "RateDefClient").await?;
    for _ in 0..12 {
        let input = auth_input_for(&auth, "org-a", &client)?;
        read_sign_in_request(&auth, &tok, &input).await?;
        decide_json(
            &auth,
            ("org-a", &tok),
            json!({"request": input, "decision": "connect", "posts": false}),
            None,
            StatusCode::CREATED,
        )
        .await?;
    }
    let mut b_auth = auth.clone();
    b_auth.org_tenant = lorebay_auth::OrgTenant::default();
    b_auth.org_tenant.set(org_b.to_string())?;
    for _ in 12..20 {
        let input = auth_input_for(&b_auth, "org-b", &client)?;
        read_sign_in_request(&b_auth, &tok, &input).await?;
        decide_json(
            &b_auth,
            ("org-b", &tok),
            json!({"request": input, "decision": "connect", "posts": false}),
            None,
            StatusCode::CREATED,
        )
        .await?;
    }
    harness.clock.set(t0 + Duration::from_secs(600));
    let i21 = auth_input_for(&auth, "org-a", &client)?;
    assert_rate_limited(
        &auth,
        ("org-a", &tok),
        &i21,
        20,
        (t0 + Duration::from_secs(3_600), "3000"),
    )
    .await
}

async fn verify_handoff_allowed_under_rate_limit(
    auth: &AuthState,
    tok: &str,
    agent_tok: &Value,
) -> Result<()> {
    let owner = token_caller(auth, token(&cli_sign_in(auth, "alice").await?)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Rate".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "rate").await?;
    let join_path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    let alpha = auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": "Alpha", "code": prompt.join_code}),
        Some(token(agent_tok)?),
        StatusCode::OK,
    )
    .await?["agent"]["id"]
        .as_str()
        .context("alpha")?
        .to_owned();
    let req_id = handoff_request_id(auth, tok, agent_tok, &prompt, "Beta").await?;
    decide_json(auth, ("org-a", tok), json!({"request": req_id, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), None, StatusCode::CREATED).await?;
    Ok(())
}

async fn verify_second_account_and_one_remaining_handoff_rate(db: &TestDatabase) -> Result<()> {
    let (harness, auth, _org_b, _alice_browser) =
        setup_limit_harness(db, cap_rate_config(50, 2)).await?;
    let org_a = Uuid::parse_str(auth.org_tenant.get().context("org-a")?)?;
    let (auth, _) = harness.apply_org(org_a, "org-a", &["alice", "bob"]).await?;
    let tok = token(&create_browser_session(&auth, "alice").await?)?.to_owned();
    let bob_tok = token(&create_browser_session(&auth, "bob").await?)?.to_owned();
    let (prompt, t1, alpha) = setup_space_and_alpha(&auth, &tok).await?;
    let req_beta = handoff_request_id(&auth, &tok, &t1, &prompt, "Beta").await?;
    decide_json(&auth, ("org-a", &tok), json!({"request": req_beta, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), None, StatusCode::CREATED).await?;
    let (c_last, code_last) = register_and_authorize(&auth, &tok, "SharedTool").await?;
    let t_last = response_json(
        exchange_code_response(&auth, &c_last, &code_last).await?,
        StatusCode::OK,
    )
    .await?;
    confirm_second_sign_in_handoff(&auth, &tok, (&t_last, &prompt), (&alpha, "Alpha")).await?;
    let c_over = register_named_client(&auth, "RateOver").await?;
    let i_over = auth_input_for(&auth, "org-a", &c_over)?;
    read_sign_in_request(&auth, &tok, &i_over).await?;
    assert_eq!(
        post_sign_in_decision(
            &auth,
            "org-a",
            &tok,
            json!({"request": i_over, "decision": "connect", "posts": false}),
            None
        )
        .await?
        .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    register_and_authorize(&auth, &bob_tok, "BobUnaffected").await?;
    Ok(())
}

#[tokio::test]
async fn handoff_replay_survives_agent_rename_and_handoff_cleanup() -> Result<()> {
    with_database(async |db| verify_handoff_replay_across_rename_and_sweep(db).await).await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReplayExpectation {
    Canceled,
    Connected,
}

impl ReplayExpectation {
    const fn status(self) -> StatusCode {
        match self {
            Self::Canceled => StatusCode::OK,
            Self::Connected => StatusCode::CREATED,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReplayCase {
    key: String,
    payload: Value,
    first: Value,
    expectation: ReplayExpectation,
}

async fn confirm_replay_case(
    auth: &AuthState,
    tok: &str,
    payload: Value,
    expectation: ReplayExpectation,
) -> Result<ReplayCase> {
    let key = Uuid::now_v7().to_string();
    let first = decide_json(
        auth,
        ("org-a", tok),
        payload.clone(),
        Some(&key),
        expectation.status(),
    )
    .await?;
    Ok(ReplayCase::builder()
        .key(key)
        .payload(payload)
        .first(first)
        .expectation(expectation)
        .build())
}

async fn second_sign_in_request_id(
    auth: &AuthState,
    tok: &str,
    (agent_tok, prompt): (&Value, &SpaceJoinPrompt),
    name: &str,
) -> Result<String> {
    let join_path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    let wait = auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": name, "code": prompt.join_code}),
        Some(token(agent_tok)?),
        StatusCode::ACCEPTED,
    )
    .await?;
    let short = wait["short_link"]
        .as_str()
        .context("sl")?
        .rsplit('/')
        .next()
        .context("tok")?;
    Ok(auth_json(
        auth,
        (Method::GET, &format!("/namespaces/org-a/links/{short}")),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?["request"]
        .as_str()
        .context("req")?
        .to_owned())
}

async fn verify_handoff_replay_across_rename_and_sweep(db: &TestDatabase) -> Result<()> {
    let (harness, auth, _org_b, browser) = setup_limit_harness(db, cap_rate_config(50, 50)).await?;
    let tok = token(&browser)?.to_owned();
    let t0 = harness.clock.now();
    let (prompt, t1, alpha) = setup_space_and_alpha(&auth, &tok).await?;
    let req_agent = handoff_request_id(&auth, &tok, &t1, &prompt, "Beta").await?;
    let c_agent = confirm_replay_case(&auth, &tok, json!({"request": req_agent, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}), ReplayExpectation::Connected).await?;
    let beta = c_agent.first["join"]["agent"]["id"]
        .as_str()
        .context("beta")?
        .to_owned();
    let (c2, code2) = register_and_authorize(&auth, &tok, "SharedTool").await?;
    let t2 = response_json(
        exchange_code_response(&auth, &c2, &code2).await?,
        StatusCode::OK,
    )
    .await?;
    let req_ss = second_sign_in_request_id(&auth, &tok, (&t2, &prompt), "Alpha").await?;
    let c_ss = confirm_replay_case(&auth, &tok, json!({"request": req_ss, "decision": "connect", "agent": alpha, "name": "Alpha", "posts": false}), ReplayExpectation::Connected).await?;
    let req_can = handoff_request_id(&auth, &tok, &t1, &prompt, "Gamma").await?;
    let c_can = confirm_replay_case(
        &auth,
        &tok,
        json!({"request": req_can, "decision": "cancel"}),
        ReplayExpectation::Canceled,
    )
    .await?;
    rename_and_verify_handoff_replays(
        (&harness, &auth, &tok, t0),
        (&prompt, &t1, &t2),
        (&alpha, &beta),
        &[c_agent, c_ss, c_can],
    )
    .await
}

async fn rename_and_verify_handoff_replays(
    (harness, auth, tok, t0): (&AuthHarness, &AuthState, &str, SystemTime),
    (prompt, t1, t2): (&SpaceJoinPrompt, &Value, &Value),
    (alpha, beta): (&str, &str),
    cases: &[ReplayCase],
) -> Result<()> {
    let join_path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": "Alpha Renamed", "code": prompt.join_code, "rename_of": alpha}),
        Some(token(t2)?),
        StatusCode::OK,
    )
    .await?;
    auth_json(
        auth,
        (Method::POST, &join_path),
        json!({"name": "Beta Renamed", "code": prompt.join_code, "rename_of": beta}),
        Some(token(t1)?),
        StatusCode::OK,
    )
    .await?;
    for step in [0, 1] {
        if step == 1 {
            harness.clock.set(t0 + Duration::from_secs(601));
            run_cleanup(auth).await?;
        }
        for case in cases {
            let replayed = decide_json(
                auth,
                ("org-a", tok),
                case.payload.clone(),
                Some(&case.key),
                case.expectation.status(),
            )
            .await?;
            assert_eq!(replayed["sign_in"]["id"], case.first["sign_in"]["id"]);
            match case.expectation {
                ReplayExpectation::Connected => {
                    assert_eq!(
                        (
                            &replayed["join"]["agent"]["id"],
                            &replayed["join"]["admission"]["space_id"]
                        ),
                        (
                            &case.first["join"]["agent"]["id"],
                            &case.first["join"]["admission"]["space_id"]
                        )
                    );
                }
                ReplayExpectation::Canceled => {
                    assert_eq!(replayed["join"]["outcome"], "canceled");
                }
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn sign_in_rate_limit_concurrency_abort_and_cancel_membership_race() -> Result<()> {
    with_database(async |db| verify_aborted_code_write_leaves_start_available(db).await).await?;
    with_database(async |db| verify_dropped_commit_releases_memory_reservation(db).await).await?;
    with_database(async |db| verify_pg_concurrent_approvals_do_not_deadlock_pool(db).await).await?;
    with_database(async |db| {
        verify_pg_fresh_cancel_validates_locked_link_without_claiming_key(db).await
    })
    .await
}

#[tokio::test]
async fn register_client_leaves_attempt_when_dropped_request_saves_nothing() -> Result<()> {
    with_database(async |db| {
        // A server on Postgres counts in the transaction, so a rollback already counts nothing.
        if db.database.backend() != Backend::Sqlite {
            return Ok(());
        }
        let mut harness = AuthHarness::new(db).await?;
        let (debited, released) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        harness.set_rate_limits(Arc::new(SynchronizedRateLimitStore {
            inner: Arc::new(MemoryRateLimitStore::new(harness.clock.clone())),
            debited: Arc::clone(&debited),
            released: Arc::clone(&released),
        }))?;
        harness.sign_in.advanced.registration.per_hour = Some(1);
        harness
            .configure(
                harness.state.config.clone(),
                harness.store.clone(),
                Vec::new(),
            )
            .await?;
        let auth = harness.state.clone();
        install_commit_failure(db, "oauth_client").await?;
        {
            let request = register_named_client(&auth, "Dropped");
            tokio::pin!(request);
            tokio::select! {
                biased;
                () = debited.notified() => {}
                answer = &mut request => anyhow::bail!("finished before the count: {answer:?}"),
            }
        }
        timeout(Duration::from_secs(5), released.notified())
            .await
            .context("the dropped request's attempt stayed counted")?;
        remove_commit_failure(db, "oauth_client").await?;
        register_named_client(&auth, "Next").await?;
        Ok(())
    })
    .await
}

struct SynchronizedRateLimitStore {
    inner: Arc<dyn RateLimitStore>,
    debited: Arc<Notify>,
    released: Arc<Notify>,
}

impl RateLimitStore for SynchronizedRateLimitStore {
    fn capabilities(&self) -> RateLimitCapabilities {
        self.inner.capabilities()
    }

    fn check<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Decision>> {
        self.inner.check(key)
    }

    fn hit<'a>(
        &'a self,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> BoxFuture<'a, Result<Decision>> {
        self.inner.hit(key, window, limit)
    }

    fn hit_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> Option<BoxFuture<'a, Result<TransactionHit>>> {
        let inner = self
            .inner
            .hit_in_transaction(transaction, key, window, limit)?;
        let debited = Arc::clone(&self.debited);
        Some(Box::pin(async move {
            let hit = inner.await?;
            debited.notify_one();
            Ok(hit)
        }))
    }

    fn release_reservation<'a>(
        &'a self,
        reservation: RateLimitReservation,
    ) -> BoxFuture<'a, Result<()>> {
        let inner = self.inner.release_reservation(reservation);
        let released = Arc::clone(&self.released);
        Box::pin(async move {
            let outcome = inner.await;
            released.notify_one();
            outcome
        })
    }

    fn reset<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        self.inner.reset(key)
    }
}

enum CommitFailureHook {
    Install,
    Remove,
}

async fn install_commit_failure(db: &TestDatabase, table: &str) -> Result<()> {
    configure_commit_failure(db, table, CommitFailureHook::Install).await
}

async fn remove_commit_failure(db: &TestDatabase, table: &str) -> Result<()> {
    configure_commit_failure(db, table, CommitFailureHook::Remove).await
}

#[expect(
    clippy::disallowed_methods,
    reason = "sea-query has no deferred-FK trigger DDL for testing commit-time failures"
)]
async fn configure_commit_failure(
    db: &TestDatabase,
    table: &str,
    action: CommitFailureHook,
) -> Result<()> {
    let conn = db
        .observer
        .as_ref()
        .unwrap_or_else(|| db.database.connection());
    let backend = conn.get_database_backend();
    let hook = format!("test_fail_commit_on_{table}");
    let stmts: Vec<String> = match (action, backend) {
        (CommitFailureHook::Install, DbBackend::Sqlite) => vec![
            "CREATE TABLE test_commit_parent (id INTEGER PRIMARY KEY)".to_owned(),
            "CREATE TABLE test_commit_guard (parent_id INTEGER NOT NULL REFERENCES test_commit_parent(id) DEFERRABLE INITIALLY DEFERRED)".to_owned(),
            format!("CREATE TRIGGER {hook} AFTER INSERT ON {table} BEGIN INSERT INTO test_commit_guard (parent_id) VALUES (999); END"),
        ],
        (CommitFailureHook::Install, DbBackend::Postgres) => vec![
            "CREATE TABLE test_commit_parent (id INTEGER PRIMARY KEY)".to_owned(),
            "CREATE TABLE test_commit_guard (parent_id INTEGER NOT NULL REFERENCES test_commit_parent(id) DEFERRABLE INITIALLY DEFERRED)".to_owned(),
            format!("CREATE FUNCTION {hook}() RETURNS trigger AS $$ BEGIN INSERT INTO test_commit_guard (parent_id) VALUES (999); RETURN NEW; END; $$ LANGUAGE plpgsql"),
            format!("CREATE TRIGGER {hook} AFTER INSERT ON {table} FOR EACH ROW EXECUTE FUNCTION {hook}()"),
        ],
        (CommitFailureHook::Remove, DbBackend::Sqlite) => vec![
            format!("DROP TRIGGER IF EXISTS {hook}"),
            "DROP TABLE IF EXISTS test_commit_guard".to_owned(),
            "DROP TABLE IF EXISTS test_commit_parent".to_owned(),
        ],
        (CommitFailureHook::Remove, DbBackend::Postgres) => vec![
            format!("DROP TRIGGER IF EXISTS {hook} ON {table}"),
            format!("DROP FUNCTION IF EXISTS {hook}()"),
            "DROP TABLE IF EXISTS test_commit_guard".to_owned(),
            "DROP TABLE IF EXISTS test_commit_parent".to_owned(),
        ],
        (_, other) => anyhow::bail!("unsupported backend {other:?}"),
    };
    for sql in stmts {
        conn.execute_raw(Statement::from_string(backend, sql))
            .await?;
    }
    Ok(())
}

async fn assert_retried_start_uses_last_slot(
    auth: &AuthState,
    tok: &str,
    request: &Value,
    key: &str,
    next_client: &str,
) -> Result<()> {
    let retried = decide_json(
        auth,
        ("org-a", tok),
        json!({"request": request, "decision": "connect", "posts": false}),
        Some(key),
        StatusCode::CREATED,
    )
    .await?;
    assert!(code_from_redirect(&retried).is_ok());
    let next = register_named_client(auth, next_client).await?;
    let next_input = auth_input_for(auth, "org-a", &next)?;
    read_sign_in_request(auth, tok, &next_input).await?;
    let limited = decide_json(
        auth,
        ("org-a", tok),
        json!({"request": next_input, "decision": "connect", "posts": false}),
        None,
        StatusCode::TOO_MANY_REQUESTS,
    )
    .await?;
    assert_eq!(limited["code"], "agent_sign_in.too_many_connects");
    Ok(())
}

async fn verify_aborted_code_write_leaves_start_available(db: &TestDatabase) -> Result<()> {
    let (_harness, auth, _org_b, browser) = setup_limit_harness(db, cap_rate_config(10, 1)).await?;
    let tok = token(&browser)?.to_owned();
    let c1 = register_named_client(&auth, "AbortCommit").await?;
    let i1 = auth_input_for(&auth, "org-a", &c1)?;
    read_sign_in_request(&auth, &tok, &i1).await?;
    install_commit_failure(db, "oauth_code").await?;
    let key = Uuid::now_v7().to_string();
    decide_json(
        &auth,
        ("org-a", &tok),
        json!({"request": i1, "decision": "connect", "posts": false}),
        Some(&key),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await?;
    remove_commit_failure(db, "oauth_code").await?;
    assert_retried_start_uses_last_slot(&auth, &tok, &i1, &key, "AbortNext").await
}

async fn verify_dropped_commit_releases_memory_reservation(db: &TestDatabase) -> Result<()> {
    if db.database.backend() != Backend::Sqlite {
        return Ok(());
    }
    let mut harness = AuthHarness::new(db).await?;
    let debited = Arc::new(Notify::new());
    let released = Arc::new(Notify::new());
    let spy: Arc<dyn RateLimitStore> = Arc::new(SynchronizedRateLimitStore {
        inner: Arc::new(MemoryRateLimitStore::new(harness.clock.clone())),
        debited: Arc::clone(&debited),
        released: Arc::clone(&released),
    });
    harness.set_rate_limits(spy)?;
    let (_harness, auth, _org_b, browser) =
        finish_limit_harness(harness, cap_rate_config(10, 1)).await?;
    let tok = token(&browser)?.to_owned();
    let c1 = register_named_client(&auth, "DropCommit").await?;
    let i1 = auth_input_for(&auth, "org-a", &c1)?;
    read_sign_in_request(&auth, &tok, &i1).await?;
    install_commit_failure(db, "oauth_code").await?;
    // Registering the client debited too; take the permit it left.
    debited.notified().now_or_never();

    let key = Uuid::now_v7().to_string();
    {
        let debited_wait = debited.notified();
        tokio::pin!(debited_wait);
        let request_fut = post_sign_in_decision(
            &auth,
            "org-a",
            &tok,
            json!({"request": i1, "decision": "connect", "posts": false}),
            Some(&key),
        );
        tokio::pin!(request_fut);
        tokio::select! {
            biased;
            () = &mut debited_wait => {}
            response = &mut request_fut => {
                let response = response?;
                anyhow::bail!("request finished before rate-limit debit: {}", response.status());
            }
        }
    }

    timeout(Duration::from_secs(5), released.notified())
        .await
        .context("dropped request failed to release rate-limit reservation")?;
    remove_commit_failure(db, "oauth_code").await?;
    assert_retried_start_uses_last_slot(&auth, &tok, &i1, &key, "DropNext").await
}

async fn verify_pg_concurrent_approvals_do_not_deadlock_pool(db: &TestDatabase) -> Result<()> {
    let Some(observer) = db
        .observer
        .as_ref()
        .filter(|obs| obs.get_database_backend() == DbBackend::Postgres)
    else {
        return Ok(());
    };
    let (_harness, auth, _org_b, browser) =
        setup_limit_harness(db, cap_rate_config(20, 20)).await?;
    let tok = token(&browser)?.to_owned();
    let mut clients = Vec::new();
    let mut names = Vec::new();
    for idx in 0..10 {
        let name = format!("PoolC{idx}");
        let cid = register_named_client(&auth, &name).await?;
        read_sign_in_request(&auth, &tok, &auth_input_for(&auth, "org-a", &cid)?).await?;
        names.push(name);
        clients.push(cid);
    }
    let tx = observer.begin().await?;
    let rows = tx
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("oauth_client"))
                .and_where(Expr::col(Alias::new("client_name")).is_in(names))
                .lock(LockType::Update),
        )
        .await?;
    assert_eq!(rows.len(), 10);
    let mut tasks = Vec::new();
    for cid in &clients {
        let (a, t, i) = (
            auth.clone(),
            tok.clone(),
            auth_input_for(&auth, "org-a", cid)?,
        );
        tasks.push(tokio::spawn(async move {
            post_sign_in_decision(
                &a,
                "org-a",
                &t,
                json!({"request": i, "decision": "connect", "posts": false}),
                None,
            )
            .await
        }));
    }
    wait_for_database_lock_waiters(observer, 10, |w| {
        w.iter().all(|q| q.contains("oauth_client"))
    })
    .await?;
    tx.commit().await?;
    for task in tasks {
        assert_eq!(task.await??.status(), StatusCode::CREATED);
    }
    Ok(())
}

async fn verify_pg_fresh_cancel_validates_locked_link_without_claiming_key(
    db: &TestDatabase,
) -> Result<()> {
    let Some(observer) = db
        .observer
        .as_ref()
        .filter(|obs| obs.get_database_backend() == DbBackend::Postgres)
    else {
        return Ok(());
    };
    let (harness, auth, _org_b, browser) = setup_limit_harness(db, cap_rate_config(10, 10)).await?;
    let tok = token(&browser)?.to_owned();
    let cli = token(&cli_sign_in(&auth, "alice").await?)?.to_owned();
    let org_a = Uuid::parse_str(auth.org_tenant.get().context("org-a")?)?;
    let alice_person = person_id_in(&harness, org_a, "alice").await?;
    let c1 = register_named_client(&auth, "CancelRace").await?;
    let i1 = auth_input_for(&auth, "org-a", &c1)?;
    read_sign_in_request(&auth, &tok, &i1).await?;
    let k_race =
        race_removal_before_cancel(observer, &auth, (&tok, &cli), alice_person, &i1).await?;
    harness.apply_users(org_a, "org-a", &["alice"]).await?;
    let fresh_tok = token(&create_browser_session(&auth, "alice").await?)?.to_owned();
    let retried = decide_json(
        &auth,
        ("org-a", &fresh_tok),
        json!({"request": i1, "decision": "cancel"}),
        Some(&k_race),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(retried["outcome"], "done");
    assert!(
        retried["redirect"]
            .as_str()
            .context("fresh cancel redirect")?
            .contains("error=access_denied")
    );
    Ok(())
}

async fn race_removal_before_cancel(
    observer: &sea_orm::DatabaseConnection,
    auth: &AuthState,
    (tok, cli): (&str, &str),
    alice_person: Uuid,
    input: &Value,
) -> Result<String> {
    let held = hold_row(
        observer,
        "account_person",
        ("person_id", alice_person),
        LockType::Update,
    )
    .await?;
    let (a1, p_del, b_cli) = (
        auth.clone(),
        format!("/namespaces/org-a/people/{alice_person}"),
        cli.to_owned(),
    );
    let remove = tokio::spawn(async move {
        auth_request(
            &a1,
            Method::DELETE,
            &p_del,
            json!({"confirm":true}),
            Some(&b_cli),
        )
        .await
    });
    wait_for_database_lock_waiters(observer, 1, |w| w[0].contains("account_person")).await?;
    let k_race = Uuid::now_v7().to_string();
    let (a2, t2, i2, k2) = (auth.clone(), tok.to_owned(), input.clone(), k_race.clone());
    let cancel = tokio::spawn(async move {
        post_sign_in_decision(
            &a2,
            "org-a",
            &t2,
            json!({"request": i2, "decision": "cancel"}),
            Some(&k2),
        )
        .await
    });
    wait_for_database_lock_waiters(observer, 2, |w| {
        w.iter().all(|q| q.contains("account_person"))
    })
    .await?;
    held.commit().await?;
    assert_eq!(remove.await??.status(), StatusCode::OK);
    assert_eq!(cancel.await??.status(), StatusCode::UNAUTHORIZED);
    Ok(k_race)
}

async fn start_shared_key_servers(
    db: &TestDatabase,
    org_id: Uuid,
    t0: SystemTime,
) -> Result<(AuthHarness, AuthHarness, RunningJobs, RunningJobs)> {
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
    a.clock.set(t0);
    b.clock.set(t0);
    let (ra, rb) = (
        a.start_signing_keys_job(db).await?,
        b.start_signing_keys_job(db).await?,
    );
    Ok((a, b, ra, rb))
}

async fn wait_for_jwks_count(state: &AuthState, count: usize) -> Result<JwkSet> {
    timeout(Duration::from_secs(10), async {
        loop {
            let jwks = read_jwks(state).await?;
            if jwks.keys.len() == count {
                return Ok(jwks);
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await?
}

fn token_kid(jwt: &str) -> Result<String> {
    decode_header(jwt)?.kid.context("missing kid in JWT header")
}

async fn rotate_harness_key(harness: &AuthHarness) -> Result<()> {
    let keys = harness
        .parts
        .get::<Arc<dyn KeyProvider>>()
        .context("missing KeyProvider")?;
    rotate_signing_key(
        &harness.state.database,
        keys.as_ref(),
        &harness.state.settings,
        harness.clock.as_ref(),
    )
    .await
}

#[tokio::test]
async fn rotated_key_keeps_old_tokens_valid_until_they_expire() -> Result<()> {
    with_database(async |db| {
        let org = past_org_id(1);
        let t0 = aligned_now()?;
        let (a, b, ra, rb) = start_shared_key_servers(db, org, t0).await?;
        let cli = cli_sign_in(&a.state, "alice").await?;
        let (old_kid, rt0) = (
            token_kid(token(&cli)?)?,
            cli["refresh_token"].as_str().context("rt0")?.to_owned(),
        );
        rotate_harness_key(&a).await?;
        wait_for_jwks_count(&a.state, 2).await?;
        wait_for_jwks_count(&b.state, 2).await?;
        let c = AuthHarness::open_with(
            db,
            Some(a.key_file.clone()),
            default_bases()?,
            None,
            Some(org),
        )
        .await?;
        assert_eq!(read_jwks(&c.state).await?.keys.len(), 2);
        assert!(verify_token(&c.parts, token(&cli)?).await?.is_some());

        a.clock.set(t0 + Duration::from_secs(59));
        b.clock.set(t0 + Duration::from_secs(59));
        let (rt1, t59) = rotate_str(&a.state, Some("lorebay-cli"), &rt0).await?;
        let last_old = token(&t59)?.to_owned();
        assert_eq!(token_kid(&last_old)?, old_kid);
        assert!(verify_token(&b.parts, &last_old).await?.is_some());

        a.clock.set(t0 + Duration::from_secs(60));
        b.clock.set(t0 + Duration::from_secs(60));
        let (rt2, t60) = rotate_str(&a.state, Some("lorebay-cli"), &rt1).await?;
        let new_kid = token_kid(token(&t60)?)?;
        assert_ne!(new_kid, old_kid);
        assert!(verify_token(&b.parts, token(&t60)?).await?.is_some());

        b.clock.set(t0 + Duration::from_secs(960));
        assert!(verify_token(&b.parts, &last_old).await?.is_some());
        b.clock.set(t0 + Duration::from_secs(1019));
        assert!(verify_token(&b.parts, &last_old).await?.is_none());

        for (secs, expected) in [(1559, 2), (1560, 1)] {
            a.clock.set(t0 + Duration::from_secs(secs));
            b.clock.set(t0 + Duration::from_secs(secs));
            assert_eq!(read_jwks(&a.state).await?.keys.len(), expected);
            let jwks_b = read_jwks(&b.state).await?;
            assert_eq!(jwks_b.keys.len(), expected);
            if expected == 1 {
                assert_eq!(
                    jwks_b.keys[0].common.key_id.as_deref(),
                    Some(new_kid.as_str())
                );
            }
        }
        rotate_str(&a.state, Some("lorebay-cli"), &rt2).await?;
        ra.stop().await;
        rb.stop().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rotate_signing_key_succeeds_when_write_lock_outlasts_one_attempt() -> Result<()> {
    with_observed_sqlite(async |db| {
        let harness = AuthHarness::new(db).await?;
        let provider = harness.parts.get::<Arc<dyn KeyProvider>>();
        let keys = CapturingKeys::builder()
            .inner(provider.context("missing KeyProvider")?.clone())
            .build();
        let observer = db.observer.as_ref().context("missing observer")?;
        let lock = hold_row(
            observer,
            "token_signing_key",
            ("id", Uuid::nil()),
            LockType::Update,
        )
        .await?;
        let (rotated, released) = tokio::join!(
            rotate_signing_key(
                &db.database,
                &keys,
                &harness.state.settings,
                harness.clock.as_ref(),
            ),
            async {
                // The first write starts as soon as the new key is wrapped.
                until(Duration::from_secs(10), async || {
                    let wrapped = keys.material.lock().unwrap_or_else(PoisonError::into_inner);
                    Ok(wrapped.is_some().then_some(()))
                })
                .await?;
                sleep(DEFAULT_WRITE_TIME * 2).await;
                lock.rollback().await?;
                anyhow::Ok(())
            }
        );
        released?;
        rotated?;
        let key_file = Some(harness.key_file.clone());
        let reopened = AuthHarness::open_with(db, key_file, default_bases()?, None, None).await?;
        assert_eq!(read_jwks(&reopened.state).await?.keys.len(), 2);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn refresh_retry_returns_same_successor_across_key_rotation() -> Result<()> {
    with_database(async |db| {
        let org = past_org_id(1);
        let t0 = aligned_now()?;
        let (a, b, ra, rb) = start_shared_key_servers(db, org, t0).await?;
        let browser = create_browser_session(&a.state, "alice").await?;
        let cli = cli_sign_in(&a.state, "alice").await?;
        let (agent_client, agent) = agent_sign_in(&a.state, token(&cli)?, "rot-agent").await?;
        rotate_harness_key(&a).await?;
        wait_for_jwks_count(&a.state, 2).await?;
        wait_for_jwks_count(&b.state, 2).await?;

        for (client_id, initial) in [
            (None, &browser),
            (Some("lorebay-cli"), &cli),
            (Some(agent_client.as_str()), &agent),
        ] {
            a.clock.set(t0 + Duration::from_secs(59));
            let r0 = initial["refresh_token"].as_str().context("r0")?.to_owned();
            let (r1, _) = rotate_str(&a.state, client_id, &r0).await?;

            b.clock.set(t0 + Duration::from_secs(61));
            let (retry, _) = rotate_str(&b.state, client_id, &r0).await?;
            assert_eq!(retry, r1);
            rotate_str(&b.state, client_id, &r1).await?;
        }
        ra.stop().await;
        rb.stop().await;
        Ok(())
    })
    .await
}

/// A provider that never answers its first `unwrap`.
struct SilentOnceKeys {
    inner: Arc<dyn KeyProvider>,
    answered_nothing: AtomicBool,
}

impl KeyProvider for SilentOnceKeys {
    fn capabilities(&self) -> KeyProviderCapabilities {
        self.inner.capabilities()
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        self.inner.generate(context)
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        if !self.answered_nothing.swap(true, Ordering::Relaxed) {
            return Box::pin(pending());
        }
        self.inner.unwrap(context, wrapped)
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        self.inner.wrap(context, key)
    }
}

#[tokio::test]
async fn rotate_signing_key_succeeds_when_provider_leaves_first_call_unanswered() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let provider = harness.parts.get::<Arc<dyn KeyProvider>>();
        let keys = SilentOnceKeys {
            inner: provider.context("missing KeyProvider")?.clone(),
            answered_nothing: AtomicBool::new(false),
        };
        let rotation = rotate_signing_key(
            &db.database,
            &keys,
            &harness.state.settings,
            harness.clock.as_ref(),
        );
        timeout(Duration::from_secs(5), rotation)
            .await
            .context("rotation waited on the unanswered call")??;
        let key_file = Some(harness.key_file.clone());
        let reopened = AuthHarness::open_with(db, key_file, default_bases()?, None, None).await?;
        assert_eq!(read_jwks(&reopened.state).await?.keys.len(), 2);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rotate_signing_key_refuses_without_a_current_key_it_can_open() -> Result<()> {
    with_database(async |db| {
        let dir = tempfile::tempdir()?;
        let unused_file = dir.path().join("unused-keys");
        let unused_keys = LocalKeyFile::new(Some(unused_file.clone()));
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .build();
        let settings = settings(&config)?;
        let clock = SettableClock::default();
        assert!(
            rotate_signing_key(&db.database, &unused_keys, &settings, &clock)
                .await
                .is_err()
        );
        assert!(!unused_file.exists());

        let a = AuthHarness::open_with(db, None, default_bases()?, None, None).await?;
        let jwks_before = read_jwks(&a.state).await?;
        assert_eq!(jwks_before.keys.len(), 1);

        let wrong_keys = LocalKeyFile::new(Some(dir.path().join("wrong-keys")));
        assert!(
            rotate_signing_key(&db.database, &wrong_keys, &settings, &clock)
                .await
                .is_err()
        );
        assert_eq!(read_jwks(&a.state).await?, jwks_before);

        let b = AuthHarness::open_with(db, Some(a.key_file.clone()), default_bases()?, None, None)
            .await?;
        assert_eq!(read_jwks(&b.state).await?, jwks_before);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_in_cleanup_job_removes_unused_clients_and_keeps_pending_clients() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let bearer = token(&browser)?;
        let unused = response_json(
            auth_request(
                &auth,
                Method::POST,
                "/oauth/register",
                json!({"client_name":"Unused","redirect_uris":[OAUTH_REDIRECT],"token_endpoint_auth_method":"none"}),
                None,
            ).await?,
            StatusCode::CREATED,
        ).await?["client_id"].as_str().context("unused client_id")?.to_owned();
        let (pending, code) = register_and_authorize(&auth, bearer, "Pending").await?;
        expire_client_created_at(&auth, &unused).await?;
        expire_client_created_at(&auth, &pending).await?;
        let unused_input = authorize_input(&auth, &unused, "org-a")?;
        read_sign_in_request(&auth, bearer, &unused_input).await?;
        let mut settings = auth.settings.clone();
        settings.sign_in_clean_up = Duration::from_millis(50);
        let job = jobs(&settings)
            .into_iter()
            .find(|job| job.key() == "sign_in_cleanup")
            .context("missing sign_in_cleanup job")?;
        let runner = JobRunner::start(db.runner_settings(Arc::new(parts)), vec![job]).await?;
        let path = authorize_query_path(&unused_input)?;
        let cleaned = timeout(Duration::from_secs(60), async {
            while auth_request(&auth, Method::GET, &path, Value::Null, Some(bearer))
                .await?
                .status()
                == StatusCode::OK
            {
                sleep(Duration::from_millis(20)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await;
        runner.stop().await;
        cleaned.context("sign-in cleanup job did not remove the unused client")??;
        read_sign_in_request(&auth, bearer, &authorize_input(&auth, &pending, "org-a")?).await?;
        response_json(
            auth_request(&auth, Method::POST, "/oauth/token", json!({
                "grant_type":"authorization_code", "client_id":pending, "code":code,
                "redirect_uri":OAUTH_REDIRECT, "code_verifier":PKCE_VERIFIER
            }), None).await?,
            StatusCode::OK,
        ).await?;
        Ok(())
    }).await
}

#[tokio::test]
async fn authorize_client_keeps_first_code_when_cleanup_contends() -> Result<()> {
    with_database(async |db| {
        if db.database.backend() != Backend::Postgres {
            return Ok(());
        }
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "team").await?;
        let (auth, _) = harness.apply_org(org, "team", &["alice"]).await?;
        let observer = db.observer.as_ref().context("missing observer")?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let prior_refresh = cli["refresh_token"].as_str().context("rt")?;
        response_json(refresh_oauth_response(&auth, "lorebay-cli", prior_refresh).await?, StatusCode::OK).await?;
        set_refresh_history_epoch(&auth, prior_refresh).await?;
        let client = response_json(
            auth_request(&auth, Method::POST, "/oauth/register", json!({
                "client_name":"Concurrent consent","redirect_uris":[OAUTH_REDIRECT],"token_endpoint_auth_method":"none"
            }), None).await?,
            StatusCode::CREATED,
        ).await?["client_id"].as_str().context("client_id")?.to_owned();
        expire_client_created_at(&auth, &client).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (auth_gate, cleanup_gate) = hold_cleanup_triggers(observer).await?;
        let cleanup_auth = auth.clone();
        let cleanup_task = spawn(async move { run_cleanup(&cleanup_auth).await });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |w| w[0].contains("refresh_token_history")).await?;
        let bearer = token(&browser)?.to_owned();
        let approval_auth = auth.clone();
        let approval_input = authorize_input(&auth, &client, "team")?;
        let approval_task = spawn(async move {
            auth_request(&approval_auth, Method::POST, "/namespaces/team/sign-ins",
                json!({"request": approval_input, "decision": "connect", "posts": false}), Some(&bearer)).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter().any(|q| q.contains("refresh_token_history")) && w.iter().any(|q| q.contains("oauth_code"))
        }).await?;
        cleanup_gate.commit().await?;
        wait_for_database_lock_waiters(auth.database.connection(), 2, |w| {
            w.iter().any(|q| q.contains("oauth_code")) && w.iter().any(|q| q.contains("oauth_client"))
        }).await?;
        auth_gate.commit().await?;
        cleanup_task.await??;
        let approval = response_json(approval_task.await??, StatusCode::CREATED).await?;
        let redirect = Url::parse(approval["redirect"].as_str().context("redirect")?)?;
        let code = redirect.query_pairs().find(|(k, _)| k == "code").context("code")?.1.into_owned();
        let tokens = response_json(
            auth_request(&auth, Method::POST, "/oauth/token", json!({
                "grant_type":"authorization_code", "client_id":client, "code":code,
                "redirect_uri":OAUTH_REDIRECT, "code_verifier":PKCE_VERIFIER
            }), None).await?,
            StatusCode::OK,
        ).await?;
        join_agent_setup(&auth, token(&browser)?, (&tokens, "Concurrent agent")).await?;
        Ok(())
    }).await
}

fn authorize_input(auth: &AuthState, client_id: &str, namespace: &str) -> Result<Value> {
    let org_id = auth.org_tenant.get().context("missing org tenant")?;
    Ok(json!({
        "client_id": client_id, "redirect_uri": OAUTH_REDIRECT, "response_type": "code",
        "code_challenge": PKCE_CHALLENGE, "code_challenge_method": "S256",
        "resource": format!("{}/{}/{org_id}", auth.bases.mcp.as_str().trim_end_matches('/'), namespace)
    }))
}

fn authorize_query_path(input: &Value) -> Result<String> {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, value) in input
        .as_object()
        .context("missing authorization arguments")?
    {
        query.append_pair(key, value.as_str().context("non-string argument")?);
    }
    Ok(format!("/me/sign-in-requests/authorize?{}", query.finish()))
}

async fn expire_client_created_at(auth: &AuthState, client_id: &str) -> Result<()> {
    let uuid = Uuid::from_slice(&URL_SAFE_NO_PAD.decode(client_id)?)?;
    let tx = auth.database.begin_write().await?;
    let updated = tx
        .execute(
            Query::update()
                .table(Alias::new("oauth_client"))
                .value(
                    Alias::new("created_at"),
                    DateTime::UNIX_EPOCH.fixed_offset(),
                )
                .and_where(Expr::col(Alias::new("client_id")).eq(uuid)),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(updated.rows_affected(), 1);
    Ok(())
}

async fn set_refresh_history_epoch(auth: &AuthState, refresh_token: &str) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    let updated = tx
        .execute(
            Query::update()
                .table(Alias::new("refresh_token_history"))
                .value(
                    Alias::new("expires_at"),
                    DateTime::UNIX_EPOCH.fixed_offset(),
                )
                .and_where(Expr::col(Alias::new("token_hash")).eq(sha256_hex(refresh_token))),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(updated.rows_affected(), 1);
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no trigger builder for pausing uncommitted authorization or cleanup"
)]
async fn hold_cleanup_triggers(
    observer: &DatabaseConnection,
) -> Result<(DatabaseTransaction, DatabaseTransaction)> {
    observer
        .execute_unprepared(
            "CREATE FUNCTION hold_authorization_code() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(284303); RETURN NEW; END $$;
             CREATE TRIGGER hold_authorization_code BEFORE INSERT ON oauth_code
             FOR EACH ROW EXECUTE FUNCTION hold_authorization_code();
             CREATE FUNCTION hold_credential_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(284304); RETURN NULL; END $$;
             CREATE TRIGGER hold_credential_cleanup BEFORE DELETE ON refresh_token_history
             FOR EACH STATEMENT EXECUTE FUNCTION hold_credential_cleanup()",
        )
        .await?;
    let auth_tx = observer.begin().await?;
    auth_tx
        .query_one(
            Query::select().expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(284303_i64)),
        )
        .await?;
    let cleanup_tx = observer.begin().await?;
    cleanup_tx
        .query_one(
            Query::select().expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(284304_i64)),
        )
        .await?;
    Ok((auth_tx, cleanup_tx))
}

#[tokio::test]
async fn signed_in_person_checks_session_cli_idle_account_and_role() -> Result<()> {
    with_database(async |db| {
        let t0 = this_hour()?;
        let (harness, auth, parts, org) = org_for_sign_in_lookup(db, t0).await?;
        let resolver = caller_resolver(&parts, WEB_API_SURFACE)?;
        let web = create_browser_session(&auth, "bob").await?;
        let cli = cli_sign_in(&auth, "bob").await?;
        let bob = person_id_in(&harness, org, "bob").await?;
        let alice = person_id_in(&harness, org, "alice").await?;
        let carol = person_id_in(&harness, org, "carol").await?;
        let dana = person_id_in(&harness, org, "dana").await?;
        let cli_lookup = person_lookup(org, bob, token_sid(&cli)?, Some(ActorChannel::Cli));
        assert_channels_and_role((&auth, &resolver), org, bob, (&web, &cli)).await?;
        promote_bob_admin(&auth, &resolver, org, (alice, bob)).await?;
        assert_lookup_role(
            (&auth, &resolver),
            cli_lookup,
            Some(OrgRole::Admin),
            Some(ActorChannel::Cli),
            true,
        )
        .await?;
        assert_cli_expiry_and_idle((&harness, &auth, &resolver), (t0, bob, org), cli_lookup)
            .await?;
        assert_web_sign_out_and_stop((&harness, &auth, &resolver), org, bob).await?;
        assert_deleted_and_removed_person((&harness, &auth, &resolver), org, (carol, dana)).await
    })
    .await
}

async fn assert_channels_and_role(
    ctx: (&AuthState, &Arc<dyn lorebay_core::CallerResolver>),
    org: Uuid,
    bob: Uuid,
    (web, cli): (&Value, &Value),
) -> Result<()> {
    let web_lookup = person_lookup(org, bob, token_sid(web)?, Some(ActorChannel::Web));
    let cli_lookup = person_lookup(org, bob, token_sid(cli)?, Some(ActorChannel::Cli));
    assert_lookup_role(
        ctx,
        web_lookup,
        Some(OrgRole::Member),
        Some(ActorChannel::Web),
        false,
    )
    .await?;
    assert_lookup_role(
        ctx,
        cli_lookup,
        Some(OrgRole::Member),
        Some(ActorChannel::Cli),
        true,
    )
    .await?;
    let legacy_web = person_lookup(org, bob, token_sid(web)?, None);
    let legacy_cli = person_lookup(org, bob, token_sid(cli)?, None);
    assert_lookup_role(ctx, legacy_web, Some(OrgRole::Member), None, false).await?;
    assert_lookup_role(ctx, legacy_cli, Some(OrgRole::Member), None, true).await?;
    for wrong in [
        person_lookup(org, bob, token_sid(web)?, Some(ActorChannel::Cli)),
        person_lookup(org, bob, token_sid(cli)?, Some(ActorChannel::Web)),
        person_lookup(org, bob, token_sid(web)?, Some(ActorChannel::WebApi)),
        person_lookup(org, bob, token_sid(web)?, Some(ActorChannel::Mcp)),
    ] {
        let (unlocked, _, locked) = probe_lookup(ctx.0, ctx.1, wrong).await?;
        assert!(unlocked.is_none() && locked.is_none());
    }
    Ok(())
}

async fn assert_cli_expiry_and_idle(
    (harness, auth, resolver): (
        &AuthHarness,
        &AuthState,
        &Arc<dyn lorebay_core::CallerResolver>,
    ),
    (t0, bob, org): (SystemTime, Uuid, Uuid),
    cli_lookup: lorebay_core::PersonSignInLookup,
) -> Result<()> {
    let cli_exp = cli_sign_in(auth, "bob").await?;
    let cli_exp_id = token_sid(&cli_exp)?;
    let cli_exp_lookup = person_lookup(org, bob, cli_exp_id, Some(ActorChannel::Cli));
    // Seed an expired CLI sign-in whose `last_used_at` stays inside `cli_idle` when checked at t0 + 6m.
    let exp_at = DateTime::<chrono::Utc>::from(t0 + Duration::from_secs(5 * 60));
    let tx = auth.database.begin_write().await?;
    let res = tx
        .execute(
            Query::update()
                .table(Alias::new("person_sign_in"))
                .value(Alias::new("expires_at"), exp_at)
                .and_where(Expr::col(Alias::new("id")).eq(cli_exp_id)),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(res.rows_affected(), 1);
    harness.clock.set(t0 + Duration::from_secs(6 * 60));
    let (exp_u, _, exp_l) = probe_lookup(auth, resolver, cli_exp_lookup).await?;
    assert!(exp_u.is_none() && exp_l.is_none());
    let cli_ended = cli_sign_in(auth, "bob").await?;
    let cli_ended_lookup = person_lookup(org, bob, token_sid(&cli_ended)?, Some(ActorChannel::Cli));
    auth_json(
        auth,
        (Method::DELETE, "/sign-in"),
        Value::Null,
        Some(token(&cli_ended)?),
        StatusCode::OK,
    )
    .await?;
    let (ce_u, _, ce_l) = probe_lookup(auth, resolver, cli_ended_lookup).await?;
    assert!(ce_u.is_none() && ce_l.is_none());
    let web = create_browser_session(auth, "bob").await?;
    let web_lookup = person_lookup(org, bob, token_sid(&web)?, Some(ActorChannel::Web));
    harness.clock.set(t0 + Duration::from_secs(17 * 60));
    let (cli_u, _, cli_l) = probe_lookup(auth, resolver, cli_lookup).await?;
    assert!(cli_u.is_none() && cli_l.is_none());
    assert!(probe_lookup(auth, resolver, web_lookup).await?.0.is_some());
    harness
        .clock
        .set(harness.clock.now() + Duration::from_secs(121 * 60));
    assert!(probe_lookup(auth, resolver, web_lookup).await?.0.is_none());
    Ok(())
}

async fn assert_web_sign_out_and_stop(
    (harness, auth, resolver): (
        &AuthHarness,
        &AuthState,
        &Arc<dyn lorebay_core::CallerResolver>,
    ),
    org: Uuid,
    bob: Uuid,
) -> Result<()> {
    let web2 = create_browser_session(auth, "bob").await?;
    let web2_lookup = person_lookup(org, bob, token_sid(&web2)?, Some(ActorChannel::Web));
    auth_json(
        auth,
        (Method::DELETE, "/sign-in"),
        Value::Null,
        Some(token(&web2)?),
        StatusCode::OK,
    )
    .await?;
    assert!(probe_lookup(auth, resolver, web2_lookup).await?.0.is_none());
    let cli_stop = cli_sign_in(auth, "bob").await?;
    let cli_stop_lookup = person_lookup(org, bob, token_sid(&cli_stop)?, Some(ActorChannel::Cli));
    let account = account_id_of(harness, "bob").await?;
    auth.library
        .run_write(async |w| lorebay_auth::change_account_stop(w, account, true).await)
        .await?;
    assert_lookup_caller_error(auth, resolver, cli_stop_lookup, "caller.account_stopped").await
}

async fn assert_deleted_and_removed_person(
    (harness, auth, resolver): (
        &AuthHarness,
        &AuthState,
        &Arc<dyn lorebay_core::CallerResolver>,
    ),
    org: Uuid,
    (carol, dana): (Uuid, Uuid),
) -> Result<()> {
    let carol_cli = cli_sign_in(auth, "carol").await?;
    let carol_lookup = person_lookup(org, carol, token_sid(&carol_cli)?, Some(ActorChannel::Cli));
    let carol_account = account_id_of(harness, "carol").await?;
    delete_account(auth, carol_account).await?;
    assert_lookup_caller_error(auth, resolver, carol_lookup, "caller.account_deleted").await?;
    let dana_cli = cli_sign_in(auth, "dana").await?;
    let dana_lookup = person_lookup(org, dana, token_sid(&dana_cli)?, Some(ActorChannel::Cli));
    let alice_web = create_browser_session(auth, "alice").await?;
    let path = format!("/namespaces/org-a/people/{dana}");
    auth_json(
        auth,
        (Method::DELETE, &path),
        json!({"confirm": true}),
        Some(token(&alice_web)?),
        StatusCode::OK,
    )
    .await?;
    let (u, _, l) = probe_lookup(auth, resolver, dana_lookup).await?;
    assert!(u.is_none() && l.is_none());
    Ok(())
}

async fn assert_lookup_caller_error(
    auth: &AuthState,
    resolver: &Arc<dyn lorebay_core::CallerResolver>,
    lookup: lorebay_core::PersonSignInLookup,
    expected_code: &str,
) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    let u_err = resolver
        .signed_in_person_in_transaction(&tx, lookup)
        .await
        .err()
        .context("expected error")?;
    let l_err = resolver
        .lock_person_authority_in_transaction(&tx, lookup)
        .await
        .err()
        .context("expected error")?;
    auth.database.commit_write(tx).await?;
    for err in [u_err, l_err] {
        assert_eq!(
            err.downcast_ref::<CallerError>().map(CallerError::code),
            Some(expected_code)
        );
    }
    Ok(())
}

async fn org_for_sign_in_lookup(
    db: &TestDatabase,
    at: SystemTime,
) -> Result<(AuthHarness, AuthState, Parts, Uuid)> {
    let mut harness = AuthHarness::new(db).await?;
    harness.sign_in.browser_idle = Some("2h".into());
    harness.sign_in.cli_idle = Some("10m".into());
    let config = harness.state.config.clone();
    harness
        .configure(config, harness.store.clone(), Vec::new())
        .await?;
    harness.clock.set(at);
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness
        .apply_org(org, "org-a", &["alice", "bob", "carol", "dana"])
        .await?;
    let admins = [("alice".to_owned(), "alice".to_owned())]
        .into_iter()
        .collect();
    lorebay_auth::join_server_admins(&auth, &org.to_string(), &admins, harness.map.as_ref())
        .await?;
    Ok((harness, auth, parts, org))
}

fn person_lookup(
    tenant_id: Uuid,
    person: Uuid,
    sign_in: Uuid,
    channel: Option<ActorChannel>,
) -> lorebay_core::PersonSignInLookup {
    lorebay_core::PersonSignInLookup::builder()
        .tenant_id(tenant_id)
        .person(person)
        .sign_in(sign_in)
        .channel(channel)
        .build()
}

async fn probe_lookup(
    auth: &AuthState,
    resolver: &Arc<dyn lorebay_core::CallerResolver>,
    lookup: lorebay_core::PersonSignInLookup,
) -> Result<(Option<Caller>, Option<Caller>, Option<Option<String>>)> {
    let tx = auth.database.begin_write().await?;
    let unlocked = resolver
        .signed_in_person_in_transaction(&tx, lookup)
        .await?;
    let authority = resolver
        .lock_person_authority_in_transaction(&tx, lookup)
        .await?;
    let sign_in = match authority.as_ref().and_then(|c| c.account_id.as_deref()) {
        Some(id) => {
            resolver
                .lock_person_sign_in_in_transaction(&tx, Uuid::parse_str(id)?, lookup)
                .await?
        }
        None => None,
    };
    auth.database.commit_write(tx).await?;
    Ok((unlocked, authority, sign_in))
}

async fn assert_lookup_role(
    (auth, resolver): (&AuthState, &Arc<dyn lorebay_core::CallerResolver>),
    lookup: lorebay_core::PersonSignInLookup,
    expected: Option<lorebay_core::OrgRole>,
    expected_channel: Option<ActorChannel>,
    expect_device: bool,
) -> Result<()> {
    let (unlocked, authority, sign_in) = probe_lookup(auth, resolver, lookup).await?;
    let unlocked = unlocked.context("unlocked")?;
    let authority = authority.context("authority")?;
    let device = sign_in.context("sign_in")?;
    assert_eq!(unlocked.org_role, expected);
    assert_eq!(authority.org_role, expected);
    assert_eq!(unlocked.channel, expected_channel);
    assert_eq!(authority.channel, expected_channel);
    assert_eq!(unlocked.sign_in_device.is_some(), expect_device);
    assert_eq!(device.is_some(), expect_device);
    Ok(())
}

async fn promote_bob_admin(
    auth: &AuthState,
    _resolver: &Arc<dyn lorebay_core::CallerResolver>,
    _org: Uuid,
    (_alice, bob): (Uuid, Uuid),
) -> Result<()> {
    let session = create_browser_session(auth, "alice").await?;
    let caller =
        super::account_deletion::org_person_identity(auth, token(&session)?, "org-a").await?;
    let lib_caller = VerifiedCaller::Person(caller.clone()).library_caller();
    let namespace = lorebay_core::read_namespace(&auth.library, &lib_caller, "org-a").await?;
    let change = lorebay_auth::OrgPersonChange {
        name: None,
        role: Some(OrgRole::Admin),
    };
    auth.library
        .run_write(async |w| {
            lorebay_auth::change_org_person_in(w, &caller, &namespace, bob, change).await
        })
        .await?;
    Ok(())
}
