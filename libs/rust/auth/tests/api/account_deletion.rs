use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::{HeaderMap, Method, StatusCode};
use lorebay_auth::{
    AuthState, MCP_SURFACE, ProfileChange, ProfileError, TenantDeletionError, caller_resolver,
    change_profile, delete_org_tenant,
};
use lorebay_core::{
    Caller, OperationWriteRecord, RecordRef, Refs, TenantError, TenantSlug, WriteOperation,
    WriteScope, tenants_by_id,
};
use lorebay_storage::{ErasureCause, PurgeClass, Scope, ScopeKind, covering_tombstones};
use lorebay_types::{Parts, sha256_hex};
use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseConnection, TransactionTrait};
use serde_json::{Value, json};
use tokio::spawn;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, PKCE_CHALLENGE, PKCE_VERIFIER, agent_sign_in,
    approved_device_code, auth_request, cli_sign_in, hold_row, past_org_id, probe_nowait,
    register_and_authorize, response_json, wait_for_database_lock_waiters, with_database,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct UserCreds {
    cli: Value,
    agent_client: String,
    agent: Value,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OrgCreds {
    org_id: Uuid,
    state: AuthState,
    parts: Arc<Parts>,
    alice: UserCreds,
    bob: UserCreds,
}

#[tokio::test]
async fn delete_org_tenant_ends_sign_ins_bound_to_tenant() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (org_a, org_b) = (past_org_id(1), past_org_id(2));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let creds_a = issue_org_creds(&harness, org_a, "org-a").await?;
        let creds_b = issue_org_creds(&harness, org_b, "org-b").await?;
        let device_code = approved_device_code(&creds_a.state, token(&creds_a.alice.cli)?).await?;
        let (code_client, pending_code) =
            register_and_authorize(&creds_a.state, token(&creds_a.alice.cli)?, "Pending").await?;
        let alice_personal = harness.personal_tenant("alice").await?;
        let bob_personal = harness.personal_tenant("bob").await?;
        let bob_account = harness.account_id_from_records(&bob_personal.id)?;
        harness.take_records();

        delete_org_tenant(&harness.state, None, &org_a.to_string()).await?;
        assert_delete_record(&harness.take_records(), org_a);

        assert_org_a_ended(&creds_a, &device_code, (&code_client, &pending_code)).await?;
        assert_org_b_live(&creds_b).await?;
        assert_slug_held(&harness.state, bob_account, "org-a").await?;
        let tombstone_id = assert_one_day_tombstone(&harness, org_a).await?;

        delete_org_tenant(&harness.state, None, &org_a.to_string()).await?;
        let repeat_commits = harness.take_records();
        assert_eq!(repeat_commits.len(), 1);
        assert!(repeat_commits[0].is_empty());
        assert_eq!(
            assert_one_day_tombstone(&harness, org_a).await?,
            tombstone_id
        );

        let Err(personal_err) = delete_org_tenant(&harness.state, None, &alice_personal.id).await
        else {
            anyhow::bail!("personal namespace deletion should be refused");
        };
        assert!(matches!(
            &personal_err,
            TenantDeletionError::Tenant(error) if error.code() == "tenant.personal_namespace"
        ));
        assert!(harness.take_records().is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn delete_org_tenant_journals_earlier_entry_when_retried() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org_a = past_org_id(1);
        harness.create_org(org_a, "org-a").await?;
        harness.take_records();

        harness.blobs.set_fail_journal(true);
        let Err(error) = delete_org_tenant(&harness.state, None, &org_a.to_string()).await else {
            anyhow::bail!("failing journal must fail delete_org_tenant");
        };
        assert!(matches!(error, TenantDeletionError::Unavailable(_)));

        let tx = db.database.connection().begin().await?;
        assert!(
            tenants_by_id(&tx, from_ref(&org_a.to_string()))
                .await?
                .is_empty()
        );
        tx.commit().await?;
        assert_delete_record(&harness.take_records(), org_a);
        assert!(harness.blobs.journal_entries().is_empty());

        harness.blobs.set_fail_journal(false);
        delete_org_tenant(&harness.state, None, &org_a.to_string()).await?;
        let retry_commits = harness.take_records();
        assert_eq!(retry_commits.len(), 1);
        assert!(retry_commits[0].is_empty());

        let tombstone_id = assert_one_day_tombstone(&harness, org_a).await?;
        let entries = harness.blobs.journal_entries();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].name < entries[1].name);
        let first: Value = serde_json::from_slice(&entries[0].bytes)?;
        let second: Value = serde_json::from_slice(&entries[1].bytes)?;
        assert_ne!(first["id"], second["id"]);
        assert_eq!(first["tombstones"][0]["id"], tombstone_id.to_string());
        assert_eq!(second["tombstones"], json!([]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn remove_member_ends_sign_ins_only_in_that_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (org_a, org_b) = (past_org_id(1), past_org_id(2));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (auth_a, _) = harness.apply_org(org_a, "org-a", &["alice", "bob"]).await?;
        let (auth_b, _) = harness.apply_org(org_b, "org-b", &["alice", "bob"]).await?;

        let bob_a = cli_sign_in(&auth_a, "bob").await?;
        let bob_b = cli_sign_in(&auth_b, "bob").await?;

        harness.apply_users(org_a, "org-a", &["alice"]).await?;

        let a_problem = response_json(
            auth_request(
                &auth_a,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&bob_a)?),
            )
            .await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(a_problem["code"], "auth.unauthorized");

        response_json(
            auth_request(
                &auth_b,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&bob_b)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let refreshed = response_json(
            auth_request(
                &auth_b,
                Method::POST,
                "/sign-in/refresh",
                json!({ "refresh_token": refresh(&bob_b)? }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert!(refreshed["access_token"].is_string());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn authorization_answers_name_taken_when_agent_name_in_other_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (creds_a, creds_b) = two_org_creds(&harness).await?;
        let reg = response_json(
            auth_request(
                &creds_b.state,
                Method::POST,
                "/oauth/register",
                json!({
                    "client_name": "alice-org-a",
                    "redirect_uris": [OAUTH_REDIRECT],
                    "token_endpoint_auth_method": "none"
                }),
                None,
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        let client_id = reg["client_id"].as_str().context("missing client_id")?;
        let err = response_json(
            auth_request(
                &creds_b.state,
                Method::POST,
                "/authorization-decision",
                json!({
                    "client_id": client_id,
                    "redirect_uri": OAUTH_REDIRECT,
                    "response_type": "code",
                    "code_challenge": PKCE_CHALLENGE,
                    "code_challenge_method": "S256",
                    "decision": "approve",
                    "agent_name": "alice-org-a",
                    "replace_existing": true
                }),
                Some(token(&creds_b.alice.cli)?),
            )
            .await?,
            StatusCode::BAD_REQUEST,
        )
        .await?;
        assert_eq!(err["code"], "request.invalid_body");
        assert_eq!(err["errors"][0]["field"], "agent_name");
        assert_eq!(err["errors"][0]["code"], "taken");
        assert_agent_refresh_ok(&creds_a.state, &creds_a.alice).await
    })
    .await
}

#[tokio::test]
async fn agent_revoke_answers_not_found_when_agent_in_other_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (creds_a, creds_b) = two_org_creds(&harness).await?;
        let err = response_json(
            auth_request(
                &creds_b.state,
                Method::DELETE,
                "/agents/alice-org-a",
                json!({}),
                Some(token(&creds_b.alice.cli)?),
            )
            .await?,
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(err["code"], "agent.not_found");

        let org_b_agents = response_json(
            auth_request(
                &creds_b.state,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&creds_b.alice.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let items = org_b_agents.as_array().context("missing agents array")?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "alice-org-b");

        let org_a_agents = response_json(
            auth_request(
                &creds_a.state,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&creds_a.alice.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let items_a = org_a_agents.as_array().context("missing agents array")?;
        assert_eq!(items_a.len(), 1);
        assert_eq!(items_a[0]["name"], "alice-org-a");
        assert_agent_refresh_ok(&creds_a.state, &creds_a.alice).await?;
        assert_cross_org_code_exchange(&harness, &creds_a, &creds_b, db.observer.as_ref()).await
    })
    .await
}

async fn assert_cross_org_code_exchange(
    harness: &AuthHarness,
    creds_a: &OrgCreds,
    creds_b: &OrgCreds,
    observer: Option<&DatabaseConnection>,
) -> Result<()> {
    let (client_id, code) =
        register_and_authorize(&creds_a.state, token(&creds_a.alice.cli)?, "alice-cross").await?;
    let cross_tokens = exchange_auth_code(&creds_b.state, &client_id, &code).await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, token(&creds_a.alice.cli)?).await?,
        ["alice-cross", "alice-org-a"]
    );
    assert_eq!(
        listed_agent_names(&creds_b.state, token(&creds_b.alice.cli)?).await?,
        ["alice-org-b"]
    );
    let refreshed = response_json(
        auth_request(
            &creds_a.state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": client_id,
                "refresh_token": refresh(&cross_tokens)?
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(refreshed["access_token"].is_string());

    if let Some(observer) = observer {
        assert_cross_org_exchange_lock_order(observer, creds_a, creds_b).await?;
    }

    harness
        .apply_users(creds_b.org_id, "org-b", &["alice"])
        .await?;
    let (bob_client, bob_code) =
        register_and_authorize(&creds_a.state, token(&creds_a.bob.cli)?, "bob-cross").await?;
    exchange_auth_code(&creds_b.state, &bob_client, &bob_code).await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, token(&creds_a.bob.cli)?).await?,
        ["bob-cross", "bob-org-a"]
    );
    Ok(())
}

async fn assert_cross_org_exchange_lock_order(
    observer: &DatabaseConnection,
    creds_a: &OrgCreds,
    creds_b: &OrgCreds,
) -> Result<()> {
    let (lock_client, lock_code) =
        register_and_authorize(&creds_a.state, token(&creds_a.alice.cli)?, "alice-lock").await?;
    let held_a = hold_row(
        observer,
        "space_tenant",
        ("id", creds_a.org_id),
        LockType::Update,
    )
    .await?;
    let state_b = creds_b.state.clone();
    let client = lock_client.clone();
    let code = lock_code.clone();
    let exchange_task = spawn(async move {
        auth_request(
            &state_b,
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
    });
    wait_for_database_lock_waiters(creds_a.state.database.connection(), 1, |_| true).await?;
    let code_unlocked = probe_nowait(
        observer,
        "oauth_code",
        ("code_hash", sha256_hex(&lock_code)),
        LockType::Update,
    )
    .await?;
    assert!(
        code_unlocked,
        "oauth_code must stay unlocked while tenant A is held FOR UPDATE"
    );
    held_a.rollback().await?;
    response_json(exchange_task.await??, StatusCode::OK).await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, token(&creds_a.alice.cli)?).await?,
        ["alice-cross", "alice-lock", "alice-org-a"]
    );
    assert_eq!(
        listed_agent_names(&creds_b.state, token(&creds_b.alice.cli)?).await?,
        ["alice-org-b"]
    );
    Ok(())
}

async fn exchange_auth_code(state: &AuthState, client_id: &str, code: &str) -> Result<Value> {
    response_json(
        auth_request(
            state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "authorization_code",
                "client_id": client_id,
                "code": code,
                "redirect_uri": OAUTH_REDIRECT,
                "code_verifier": PKCE_VERIFIER
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

async fn listed_agent_names(state: &AuthState, bearer: &str) -> Result<Vec<String>> {
    let response = response_json(
        auth_request(state, Method::GET, "/agents", json!({}), Some(bearer)).await?,
        StatusCode::OK,
    )
    .await?;
    response
        .as_array()
        .context("missing agents array")?
        .iter()
        .map(|item| {
            item["name"]
                .as_str()
                .map(str::to_owned)
                .context("missing agent name")
        })
        .collect()
}

async fn two_org_creds(harness: &AuthHarness) -> Result<(OrgCreds, OrgCreds)> {
    let (org_a, org_b) = (past_org_id(1), past_org_id(2));
    harness.create_org(org_a, "org-a").await?;
    harness.create_org(org_b, "org-b").await?;
    let creds_a = issue_org_creds(harness, org_a, "org-a").await?;
    let creds_b = issue_org_creds(harness, org_b, "org-b").await?;
    Ok((creds_a, creds_b))
}

async fn assert_agent_refresh_ok(state: &AuthState, user: &UserCreds) -> Result<()> {
    let refreshed = response_json(
        auth_request(
            state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": user.agent_client,
                "refresh_token": refresh(&user.agent)?
            }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(refreshed["access_token"].is_string());
    Ok(())
}

async fn issue_org_creds(harness: &AuthHarness, org_id: Uuid, slug: &str) -> Result<OrgCreds> {
    let (state, parts) = harness.apply_org(org_id, slug, &["alice", "bob"]).await?;
    let alice_cli = cli_sign_in(&state, "alice").await?;
    let (alice_client, alice_agent) =
        agent_sign_in(&state, token(&alice_cli)?, &format!("alice-{slug}")).await?;
    let bob_cli = cli_sign_in(&state, "bob").await?;
    let (bob_client, bob_agent) =
        agent_sign_in(&state, token(&bob_cli)?, &format!("bob-{slug}")).await?;
    Ok(OrgCreds {
        org_id,
        state,
        parts: Arc::new(parts),
        alice: UserCreds {
            cli: alice_cli,
            agent_client: alice_client,
            agent: alice_agent,
        },
        bob: UserCreds {
            cli: bob_cli,
            agent_client: bob_client,
            agent: bob_agent,
        },
    })
}

async fn assert_org_a_ended(
    creds: &OrgCreds,
    device_code: &str,
    pending_code: (&str, &str),
) -> Result<()> {
    assert_org_a_users_ended(creds).await?;
    assert_org_a_grants_ended(creds, device_code, pending_code).await
}

async fn assert_org_a_users_ended(creds: &OrgCreds) -> Result<()> {
    for user in [&creds.alice, &creds.bob] {
        let cli_err = response_json(
            auth_request(
                &creds.state,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&user.cli)?),
            )
            .await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(cli_err["code"], "auth.unauthorized");

        let refresh_err = response_json(
            auth_request(
                &creds.state,
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "refresh_token",
                    "client_id": user.agent_client,
                    "refresh_token": refresh(&user.agent)?
                }),
                None,
            )
            .await?,
            StatusCode::BAD_REQUEST,
        )
        .await?;
        assert_eq!(refresh_err["error"], "invalid_grant");
    }
    Ok(())
}

async fn assert_org_a_grants_ended(
    creds: &OrgCreds,
    device_code: &str,
    (code_client, pending_code): (&str, &str),
) -> Result<()> {
    let cli_refresh_err = response_json(
        auth_request(
            &creds.state,
            Method::POST,
            "/sign-in/refresh",
            json!({ "refresh_token": refresh(&creds.alice.cli)? }),
            None,
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(cli_refresh_err["code"], "auth.unauthorized");

    let resolved = resolve_agent(&creds.parts, token(&creds.alice.agent)?).await?;
    assert!(resolved.is_none());

    let code_err = response_json(
        auth_request(
            &creds.state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "authorization_code",
                "client_id": code_client,
                "code": pending_code,
                "redirect_uri": OAUTH_REDIRECT,
                "code_verifier": PKCE_VERIFIER
            }),
            None,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(code_err["error"], "invalid_grant");

    let device_err = response_json(
        auth_request(
            &creds.state,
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
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(device_err["error"], "invalid_grant");
    Ok(())
}

async fn assert_org_b_live(creds: &OrgCreds) -> Result<()> {
    for user in [&creds.alice, &creds.bob] {
        response_json(
            auth_request(
                &creds.state,
                Method::GET,
                "/agents",
                json!({}),
                Some(token(&user.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        response_json(
            auth_request(
                &creds.state,
                Method::POST,
                "/sign-in/refresh",
                json!({ "refresh_token": refresh(&user.cli)? }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert!(
            resolve_agent(&creds.parts, token(&user.agent)?)
                .await?
                .is_some()
        );
        response_json(
            auth_request(
                &creds.state,
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "refresh_token",
                    "client_id": user.agent_client,
                    "refresh_token": refresh(&user.agent)?
                }),
                None,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
    }
    Ok(())
}

async fn assert_slug_held(state: &AuthState, bob_account: Uuid, slug: &str) -> Result<()> {
    let Err(error) = change_profile(
        state,
        bob_account,
        ProfileChange::builder()
            .username(TenantSlug::try_from(slug.to_owned())?)
            .build(),
    )
    .await
    else {
        anyhow::bail!("deleted org slug must stay reserved");
    };
    assert!(matches!(
        error,
        ProfileError::Tenant(TenantError::SlugTaken { .. })
    ));
    Ok(())
}

async fn assert_one_day_tombstone(harness: &AuthHarness, org_id: Uuid) -> Result<Uuid> {
    let tombstones = covering_tombstones(
        harness.state.database.connection(),
        &[Scope::builder().kind(ScopeKind::Tenant).id(org_id).build()],
    )
    .await?;
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].scope.kind, ScopeKind::Tenant);
    assert_eq!(tombstones[0].scope.id, org_id);
    assert_eq!(tombstones[0].cause, ErasureCause::Deletion);
    assert_eq!(tombstones[0].class, PurgeClass::Day);
    Ok(tombstones[0].id)
}

fn assert_delete_record(commits: &[Vec<OperationWriteRecord>], org_id: Uuid) {
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].len(), 1);
    let record = &commits[0][0];
    assert_eq!(record.operation, WriteOperation::DeleteTenant);
    assert!(record.caller.is_none());
    assert_eq!(record.scope, WriteScope::Tenant(org_id.to_string()));
    assert_eq!(
        record.refs,
        [Refs::builder()
            .record(Some(RecordRef::builder().kind("tenant").id(org_id).build()))
            .build()]
    );
}

async fn resolve_agent(parts: &Parts, bearer: &str) -> Result<Option<Caller>> {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {bearer}").parse()?);
    caller_resolver(parts, MCP_SURFACE)?.resolve(&headers).await
}

fn token(tokens: &Value) -> Result<&str> {
    tokens["access_token"]
        .as_str()
        .context("missing access_token")
}

fn refresh(tokens: &Value) -> Result<&str> {
    tokens["refresh_token"]
        .as_str()
        .context("missing refresh_token")
}
