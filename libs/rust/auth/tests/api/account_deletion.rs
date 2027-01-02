use lorebay_core::StorageOrigin;
use lorebay_http::PageSizes;
use lorebay_storage::Settings as StorageSettings;
use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Body;
use axum::extract::FromRequestParts;
use axum::http::{Extensions, Method, Request, StatusCode, header};
use axum::response::Response;
use chrono::{TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountDeletionError, AccountEmailLookup, AccountEmailRead, AccountEmailState, AccountInbound,
    AuthState, DatabaseAccounts, OrgPersonJoin, OrgRole, OrgTenant, OutsideIdentity, PersonCaller,
    ProfileChange, ProfileError, TenantDeletionError, VerifiedCaller, account_email_states_in,
    account_is_live, account_purge_functions, add_org_person, change_profile, delete_account,
    delete_org_tenant, deleting_accounts_in, notification_accounts_in,
    notification_tenant_links_in, org_role_in, previous_account_addresses_in,
};
use lorebay_core::{
    ACCOUNT_DELETION_STARTED, Allowance, Caller, CallerError, CliSignInEndReason, Entitlements,
    EntitlementsCapabilities, FreedBytes, Limit, LimitSubject, NewGoal, NewGoalCheck, NewSpace,
    OperationWriteRecord, PageOptions, Preview, RecordRef, Refs, Refusal, RefusalKind, RoleChange,
    SpaceAccessError, SpaceRole, StoreAsk, TenantError, TenantSlug, WriteAsk, WriteOperation,
    WriteScope, WriteSubject, add_space_member, create_space_as_owner, get_goal, person_by_id,
    read_space, resolve_tenant, set_goal, tenants_by_id,
};
use lorebay_http::{ClientIp, ListenerKind, TargetNamespace};
use lorebay_messages::Message;
use lorebay_storage::{
    DeletionLate, ErasureCause, Location, ObjectKind, PurgeClass, Root, Scope, ScopeKind,
    covering_tombstones, reapply_journal,
};
use lorebay_types::{Clock, Parts, sha256_hex};
use sea_orm::sea_query::{Alias, Cond, Expr, ExprTrait, LockType, Query};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DatabaseTransaction, TransactionTrait,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio::spawn;
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, PKCE_VERIFIER, TestDatabase, agent_sign_in, approved_device_code,
    assert_agent_ended, assert_cli_ended, assert_cli_ended_http, assert_commits, auth_json,
    auth_request, auth_request_with_headers, auth_router, cli_sign_in, cli_sign_in_named,
    count_where, create_browser_session, create_password_account, default_bases,
    delete_account_record, delete_tenant_record, future_org_id, hold_row, join_agent_setup,
    password_sign_in, past_org_id, person_id_in, probe_nowait, register_and_authorize,
    remove_person_record, resolve_agent, response_json, token, token_sid, until, verbatim,
    verify_token, wait_for_database_lock_waiters, wait_for_events, with_database,
    with_database_fixture,
};
use super::org_people::make_org;
use super::tokens::{refresh_oauth_response, run_cleanup};

lorebay_testkit::identity_fixture!();

const LONG_WAIT: Duration = Duration::from_secs(10);
const WAKE_WAIT: Duration = Duration::from_secs(5);
const TEST_ISSUER: &str = "https://issuer.example";
const TEST_SUBJECT: &str = "alice-outside-id";

#[tokio::test]
async fn delete_account_refuses_goal_without_successor() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::new(db).await?;
        let (state, caller, _) = seed_org_goal(&h).await?;
        let account = Uuid::parse_str(caller.account_id.as_deref().context("account")?)?;
        h.take_records();
        let result = delete_account(&state, account).await;
        let live = account_is_live(&state, account).await?;
        let records = h.take_records();
        assert!(
            result.is_err(),
            "result: {result:?}, account live: {live}, records: {records:?}"
        );
        let Err(AccountDeletionError::Access(error)) = result else {
            anyhow::bail!("expected goal succession refusal");
        };
        assert!(matches!(error, SpaceAccessError::GoalOwnerRequired));
        let problem = error.problem().context("goal problem")?;
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("goal.owner_required", 409, 1)
        );
        assert!(live);
        assert!(records.is_empty());
        create_browser_session(&state, "alice").await?;
        Ok(())
    })
    .await
}

pub(super) async fn seed_org_goal(h: &AuthHarness) -> Result<(AuthState, Caller, String)> {
    let org = past_org_id(1);
    h.create_org(org, "goal-org").await?;
    let (state, _) = h.apply_org(org, "goal-org", &["alice"]).await?;
    let session = create_browser_session(&state, "alice").await?;
    let caller = org_person_caller(&state, token(&session)?, "goal-org").await?;
    let space = create_space_as_owner(
        &state.library,
        &caller,
        NewSpace::new("Goals".into(), None)?,
    )
    .await?;
    seed_goal(&state, &caller, &space.slug).await?;
    Ok((state, caller, space.slug))
}

pub(super) async fn seed_goal(state: &AuthState, caller: &Caller, space: &str) -> Result<Uuid> {
    let input = NewGoal {
        period: None,
        offer_to: None,
        title: "Launch".into(),
        outcome: "People can use the release".into(),
        constraints: None,
        checks: vec![NewGoalCheck {
            wording: Some("The release is usable".into()),
            evidence_needed: None,
            kind: None,
            target: None,
            decider: None,
        }],
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: Vec::new(),
    };
    let goal = state
        .library
        .run_write(async |write| set_goal(write, caller, space, input).await)
        .await?;
    Ok(goal.id)
}

async fn pending_deletion_goal(
    h: &AuthHarness,
    owners: &[&str],
) -> Result<(AuthState, Caller, String, Value)> {
    let (_, alice, space) = seed_org_goal(h).await.context("seed org goal")?;
    let mut names = vec!["alice"];
    names.extend_from_slice(owners);
    let (state, _) = h
        .apply_org(Uuid::parse_str(&alice.tenant_id)?, "goal-org", &names)
        .await
        .context("add owners to org")?;
    let session = create_browser_session(&state, "bob").await?;
    let bob = org_person_caller(&state, token(&session)?, "goal-org").await?;
    for owner in owners {
        add_space_member(&state.library, &alice, &space, owner, SpaceRole::Owner).await?;
    }
    delete_account(
        &state,
        Uuid::parse_str(alice.account_id.as_deref().context("alice account")?)?,
    )
    .await
    .context("accept alice deletion")?;
    Ok((state, bob, space, session))
}

#[tokio::test]
async fn pending_deletion_goal_refuses_successor_org_departure() -> Result<()> {
    with_database(async |db| {
        let h = AuthHarness::new(db).await?;
        let (state, bob, space, session) = pending_deletion_goal(&h, &["bob"]).await?;
        let before = get_goal(&state.library, &bob, &space, "G-1", None).await?;
        let removal_path = format!("/namespaces/goal-org/people/{}", bob.person_id());
        let preview = auth_request(
            &state,
            Method::DELETE,
            &removal_path,
            json!({"confirm": false}),
            Some(token(&session)?),
        )
        .await?;
        let confirmation =
            response_json(preview, StatusCode::UNPROCESSABLE_ENTITY).await?["confirmation"]
                .as_str()
                .context("missing confirmation")?
                .to_owned();
        h.take_records();
        let response = auth_request(
            &state,
            Method::DELETE,
            &removal_path,
            json!({"confirm": true, "confirmation": confirmation}),
            Some(token(&session)?),
        )
        .await?;
        let problem = response_json(response, StatusCode::CONFLICT).await?;
        assert_eq!(problem["code"], "goal.owner_required");
        assert_eq!(problem["exit_code"], 1);
        assert!(h.take_records().is_empty());
        let after = get_goal(&state.library, &bob, &space, "G-1", None).await?;
        assert_eq!(serde_json::to_value(after)?, serde_json::to_value(before)?);
        Ok(())
    })
    .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct UserCreds {
    pub(super) cli: Value,
    agent_client: String,
    pub(super) agent: Value,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct OrgCreds {
    org_id: Uuid,
    pub(super) state: AuthState,
    pub(super) parts: Arc<Parts>,
    pub(super) alice: UserCreds,
    bob: UserCreds,
}

#[tokio::test]
async fn delete_org_tenant_ends_sign_ins_bound_to_tenant() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::open_with(
            db,
            None,
            default_bases()?,
            Some(Arc::new(identity_fixture::FakeHostedStore::new(
                "http://127.0.0.1:1".to_owned(),
            ))),
            None,
        )
        .await?;
        let (org_a, org_b) = (past_org_id(1), past_org_id(2));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let creds_a = issue_org_creds(&harness, org_a, "org-a").await?;
        let ended_cli_a = setup_ended_org_cli(&creds_a).await?;
        let creds_b = issue_org_creds(&harness, org_b, "org-b").await?;
        let browser = create_browser_session(&creds_a.state, "alice").await?;
        let device_code = approved_device_code(&creds_a.state, token(&browser)?, None).await?;
        let (code_client, pending_code) =
            register_and_authorize(&creds_a.state, token(&creds_a.alice.cli)?, "Pending").await?;
        let alice_personal = harness.personal_tenant("alice").await?;
        let bob_personal = harness.personal_tenant("bob").await?;
        let bob_account = harness.account_id_from_records(&bob_personal.id)?;
        harness.take_records();

        delete_org_tenant(&harness.state, None, &org_a.to_string()).await?;
        assert_delete_record(&harness.take_records(), org_a);

        assert_org_a_ended(&creds_a, &device_code, (&code_client, &pending_code)).await?;
        assert_ended_org_cli_erased(&creds_a, &ended_cli_a).await?;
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
async fn remove_member_ends_sign_ins_only_in_that_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (org_a, org_b) = (past_org_id(1), past_org_id(2));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice", "bob"]).await?;
        let (auth_b, parts_b) = harness.apply_org(org_b, "org-b", &["alice", "bob"]).await?;

        let bob_a = cli_sign_in(&auth_a, "bob").await?;
        let bob_b = cli_sign_in(&auth_b, "bob").await?;

        let named = setup_ended_worker(&auth_a, &parts_a, token(&bob_a)?, "Removed worker").await?;
        let second = setup_ended_worker(&auth_a, &parts_a, token(&bob_a)?, "Second worker").await?;
        harness.apply_users(org_a, "org-a", &["alice"]).await?;

        assert_removal_moment(&auth_a, org_a, &named, None, "removed").await?;
        assert_removal_moment(&auth_a, org_a, &second, None, "removed").await?;

        assert_cli_ended_http(
            &auth_a,
            "/namespaces/org-a/agents",
            token(&bob_a)?,
            CliSignInEndReason::Removed,
        )
        .await?;
        assert_cli_ended(&parts_a, token(&bob_a)?, CliSignInEndReason::Removed).await?;

        assert!(verify_token(&parts_b, token(&bob_b)?).await?.is_some());

        response_json(
            auth_request(
                &auth_b,
                Method::GET,
                "/namespaces/org-b/agents",
                json!({}),
                Some(token(&bob_b)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let refreshed = response_json(
            refresh_oauth_response(&auth_b, "lorebay-cli", refresh(&bob_b)?).await?,
            StatusCode::OK,
        )
        .await?;
        assert!(refreshed["access_token"].is_string());
        Ok(())
    })
    .await
}

async fn setup_ended_worker(
    auth: &AuthState,
    parts: &Parts,
    person: &str,
    name: &str,
) -> Result<Caller> {
    let (client, code) = register_and_authorize(auth, person, name).await?;
    let agent = exchange_auth_code(auth, &client, &code).await?;
    join_agent_setup(auth, person, (&agent, name)).await?;
    let named = resolve_agent(parts, token(&agent)?)
        .await?
        .context("named worker")?;
    response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type":"authorization_code", "client_id":client, "code":code,
                "redirect_uri":OAUTH_REDIRECT, "code_verifier":PKCE_VERIFIER
            }),
            None,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_agent_ended(parts, token(&agent)?).await?;
    Ok(named)
}

async fn assert_removal_moment(
    auth: &AuthState,
    tenant: Uuid,
    named: &Caller,
    actor: Option<Uuid>,
    reason: &str,
) -> Result<()> {
    let endings = wait_for_events(auth.database.connection(), 1, |event| {
        event.kind == "agent.disconnected"
            && event.tenant_id == Some(tenant)
            && event.refs.record.as_ref().is_some_and(|record| {
                Some(record.id.to_string()) == named.agent().ok().map(str::to_owned)
            })
    })
    .await?;
    assert_eq!(
        endings.len(),
        1,
        "removal must record the named agent ending"
    );
    let event = &endings[0];
    let sponsor = Uuid::parse_str(&named.person_id)?;
    assert_eq!(
        event.recipients,
        (actor != Some(sponsor))
            .then_some(sponsor)
            .into_iter()
            .collect::<Vec<_>>()
    );
    let agent = Uuid::parse_str(named.agent()?)?;
    assert_eq!(event.refs.record.as_ref().context("agent ref")?.id, agent);
    assert_eq!(event.metadata["reason"], reason);
    assert_eq!(event.actor.as_ref().map(|actor| actor.person_id), actor);
    let names = lorebay_core::moment_facts(
        auth.database.connection(),
        &lorebay_core::FactsReader::Audit { tenant_id: tenant },
        &[event.id],
    )
    .await?;
    assert_eq!(
        names
            .get(&event.id)
            .and_then(|names| names.get(&agent))
            .map(String::as_str),
        named.agent.as_ref().map(|agent| agent.name.as_str())
    );
    assert_eq!(
        names[&event.id].len(),
        [Some(agent), Some(sponsor), actor]
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>()
            .len()
    );
    Ok(())
}

#[tokio::test]
async fn agent_disconnect_answers_not_found_when_agent_in_other_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (creds_a, creds_b) = two_org_creds(&harness).await?;
        let err = response_json(
            auth_request(
                &creds_b.state,
                Method::POST,
                &format!(
                    "/namespaces/org-b/agents/{}/disconnect",
                    resolve_agent(&creds_a.parts, token(&creds_a.alice.agent)?)
                        .await?
                        .context("agent")?
                        .agent()?
                ),
                json!({}),
                Some(token(&creds_b.alice.cli)?),
            )
            .await?,
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(err["code"], "not_found.generic");

        let org_b_agents = response_json(
            auth_request(
                &creds_b.state,
                Method::GET,
                "/namespaces/org-b/agents",
                json!({}),
                Some(token(&creds_b.alice.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let items = org_b_agents["items"]
            .as_array()
            .context("missing agents array")?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "alice-org-b");

        let org_a_agents = response_json(
            auth_request(
                &creds_a.state,
                Method::GET,
                "/namespaces/org-a/agents",
                json!({}),
                Some(token(&creds_a.alice.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let items_a = org_a_agents["items"]
            .as_array()
            .context("missing agents array")?;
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
    join_agent_setup(
        &creds_a.state,
        token(&creds_a.alice.cli)?,
        (&cross_tokens, "alice-cross"),
    )
    .await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, "org-a", token(&creds_a.alice.cli)?).await?,
        ["alice-cross", "alice-org-a"]
    );
    assert_eq!(
        listed_agent_names(&creds_b.state, "org-b", token(&creds_b.alice.cli)?).await?,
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
    let tokens = exchange_auth_code(&creds_b.state, &bob_client, &bob_code).await?;
    join_agent_setup(
        &creds_a.state,
        token(&creds_a.bob.cli)?,
        (&tokens, "bob-cross"),
    )
    .await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, "org-a", token(&creds_a.bob.cli)?).await?,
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
    let tokens = response_json(exchange_task.await??, StatusCode::OK).await?;
    join_agent_setup(
        &creds_a.state,
        token(&creds_a.alice.cli)?,
        (&tokens, "alice-lock"),
    )
    .await?;
    assert_eq!(
        listed_agent_names(&creds_a.state, "org-a", token(&creds_a.alice.cli)?).await?,
        ["alice-cross", "alice-lock", "alice-org-a"]
    );
    assert_eq!(
        listed_agent_names(&creds_b.state, "org-b", token(&creds_b.alice.cli)?).await?,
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

async fn listed_agent_names(
    state: &AuthState,
    namespace: &str,
    bearer: &str,
) -> Result<Vec<String>> {
    let response = response_json(
        auth_request(
            state,
            Method::GET,
            &format!("/namespaces/{namespace}/agents"),
            json!({}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    response["items"]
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

#[tokio::test]
async fn deleted_account_username_stays_held() -> Result<()> {
    with_database(async |db| {
        let (issuer, guard) = identity_fixture::FakeIssuer::start().await?;
        let harness = AuthHarness::open_with(
            db,
            None,
            default_bases()?,
            Some(Arc::new(identity_fixture::FakeHostedStore::new(
                issuer.url.clone(),
            ))),
            None,
        )
        .await?;
        let (org_a, org_b, org_c) = (past_org_id(1), past_org_id(2), future_org_id(1));
        harness.create_org(org_a, "org-a").await?;
        harness.create_org(org_b, "org-b").await?;
        let (auth_a, parts_a) = harness.apply_org(org_a, "org-a", &["alice", "bob"]).await?;
        let _ = harness.apply_org(org_b, "org-b", &["alice"]).await?;
        harness.create_org(org_c, "org-c").await?;
        let (auth_c, _) = harness.apply_org(org_c, "org-c", &["alice"]).await?;
        let setup = setup_s1_state(
            &harness,
            (&auth_a, &auth_c),
            (org_a, org_b, org_c),
            &parts_a,
        )
        .await?;
        seed_s1_identity_and_departure(&harness, &auth_a, setup.alice, setup.alice_p).await?;

        seed_account_marks(db, &setup).await?;
        verify_s1_before_job(
            &harness,
            &auth_a,
            setup.alice,
            setup.bob,
            &setup.session_refresh,
        )
        .await?;
        run_s1_job_to_completion(db, &harness, &auth_a, &setup).await?;
        assert_account_marks_purged(db, &harness, setup.alice).await?;

        assert_slug_held(&harness.state, setup.bob, "alice").await?;
        assert_s1_post_deletion_api(&harness, &auth_a, &setup).await?;
        guard.finish().await?;
        Ok(())
    })
    .await
}

async fn seed_account_marks(db: &TestDatabase, setup: &S1Setup) -> Result<()> {
    let now = Utc::now().fixed_offset();
    let space = Uuid::now_v7();
    let object = Uuid::now_v7();
    let tx = db.database.begin_write().await?;
    for (table, record, time) in [
        ("seen_change", "change_id", "seen_at"),
        ("last_look", "object_id", "looked_at"),
    ] {
        let (extra, value) = if table == "seen_change" {
            ("event_time", now.into())
        } else {
            ("outermost_id", object.into())
        };
        let row = Query::insert()
            .into_table(Alias::new(table))
            .columns(
                [
                    "tenant_id",
                    "person_id",
                    "account_id",
                    "space_id",
                    record,
                    time,
                    extra,
                ]
                .map(Alias::new),
            )
            .values([
                setup.org_a.into(),
                setup.person_a.into(),
                setup.alice.into(),
                space.into(),
                object.into(),
                now.into(),
                value,
            ])?
            .to_owned();
        tx.execute(&row).await?;
    }
    seed_home_rows(&tx, setup).await?;
    seed_mute_row(&tx, setup).await?;
    seed_hidden_card(&tx, setup).await?;
    seed_connect_tool(&tx, setup).await?;
    db.database.commit_write(tx).await?;
    Ok(())
}

async fn seed_hidden_card(tx: &DatabaseTransaction, setup: &S1Setup) -> Result<()> {
    let columns = [
        "id",
        "tenant_id",
        "space_id",
        "person_id",
        "account_id",
        "hidden_at",
    ];
    let values: [sea_orm::Value; 6] = [
        Uuid::now_v7().into(),
        setup.org_a.into(),
        setup.alice_space_id.into(),
        setup.person_a.into(),
        setup.alice.into(),
        Utc::now().fixed_offset().into(),
    ];
    let row = Query::insert()
        .into_table(Alias::new("space_setup_card_hide"))
        .columns(columns.map(Alias::new))
        .values(values.map(Expr::val))?
        .to_owned();
    tx.execute(&row).await?;
    Ok(())
}

async fn seed_connect_tool(tx: &DatabaseTransaction, setup: &S1Setup) -> Result<()> {
    let now = Utc::now().fixed_offset();
    let columns = [
        "id",
        "tenant_id",
        "person_id",
        "account_id",
        "tool",
        "created_at",
        "updated_at",
    ];
    let values: [sea_orm::Value; 7] = [
        Uuid::now_v7().into(),
        setup.org_a.into(),
        setup.person_a.into(),
        setup.alice.into(),
        "codex".into(),
        now.into(),
        now.into(),
    ];
    let row = Query::insert()
        .into_table(Alias::new("space_connect_tool"))
        .columns(columns.map(Alias::new))
        .values(values.map(Expr::val))?
        .to_owned();
    tx.execute(&row).await?;
    Ok(())
}

async fn seed_mute_row(tx: &DatabaseTransaction, setup: &S1Setup) -> Result<()> {
    let now = Utc::now().fixed_offset();
    let columns = [
        "id",
        "tenant_id",
        "person_id",
        "account_id",
        "agent_id",
        "created_at",
    ];
    let values: [sea_orm::Value; 6] = [
        Uuid::now_v7().into(),
        setup.org_a.into(),
        setup.person_a.into(),
        setup.alice.into(),
        Uuid::now_v7().into(),
        now.into(),
    ];
    let row = Query::insert()
        .into_table(Alias::new("mute"))
        .columns(columns.map(Alias::new))
        .values(values.map(Expr::val))?
        .to_owned();
    tx.execute(&row).await?;
    Ok(())
}

async fn seed_home_rows(tx: &DatabaseTransaction, setup: &S1Setup) -> Result<()> {
    let now = Utc::now().fixed_offset();
    let (home, space) = (Uuid::now_v7(), setup.alice_space_id);
    let state = vec![
        ("id", home.into()),
        ("tenant_id", setup.org_a.into()),
        ("person_id", setup.person_a.into()),
        ("account_id", setup.alice.into()),
        ("revision", 1.into()),
        ("template", "balanced".into()),
        ("setup_line_hidden", false.into()),
        ("created_at", now.into()),
        ("updated_at", now.into()),
    ];
    let child = |columns: Vec<(&'static str, sea_orm::Value)>| {
        let mut row = vec![
            ("id", Uuid::now_v7().into()),
            ("tenant_id", setup.org_a.into()),
            ("home_id", home.into()),
        ];
        row.extend(columns);
        row
    };
    let widget = child(vec![
        ("place", 0.into()),
        ("kind", "feed".into()),
        ("size", "m".into()),
        ("filters", json!({}).into()),
        ("created_at", now.into()),
    ]);
    let pin = child(vec![
        ("place", 0.into()),
        ("object_kind", "goal".into()),
        ("object_id", home.into()),
        ("space_id", space.into()),
        ("outer_id", home.into()),
        ("created_at", now.into()),
    ]);
    let open = child(vec![("kind", "task".into()), ("opened_at", now.into())]);
    for (table, row) in [
        ("home_state", state),
        ("home_widget", widget),
        ("home_pin", pin),
        ("home_open", open),
    ] {
        let (columns, values): (Vec<_>, Vec<sea_orm::Value>) = row.into_iter().unzip();
        let insert = Query::insert()
            .into_table(Alias::new(table))
            .columns(columns.into_iter().map(Alias::new))
            .values(values.into_iter().map(Expr::val))?
            .to_owned();
        tx.execute(&insert).await?;
    }
    Ok(())
}

async fn assert_account_marks_purged(
    db: &TestDatabase,
    harness: &AuthHarness,
    account: Uuid,
) -> Result<()> {
    let registry = harness
        .parts
        .get::<lorebay_storage::ErasureRegistry>()
        .context("erasure registry")?;
    let jobs = lorebay_storage::jobs(
        harness.blobs.clone(),
        registry,
        lorebay_storage::Root::new("lorebay")?,
        harness.clock.clone(),
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let runner =
        lorebay_jobs::JobRunner::start(db.runner_settings(harness.parts.clone()), jobs).await?;
    let result = until(LONG_WAIT, || async {
        for table in ["seen_change", "last_look", "mute"] {
            let query = Query::select()
                .expr(Expr::val(1))
                .from(Alias::new(table))
                .and_where(Expr::col(Alias::new("account_id")).eq(account))
                .limit(1)
                .to_owned();
            if db.database.connection().query_one(&query).await?.is_some() {
                return Ok(None);
            }
        }
        // Only the deleted account has these rows, and a Home's children name no account.
        for table in [
            "home_state",
            "home_widget",
            "home_pin",
            "home_open",
            "space_setup_card_hide",
            "space_connect_tool",
        ] {
            let query = Query::select()
                .expr(Expr::val(1))
                .from(Alias::new(table))
                .limit(1)
                .to_owned();
            if db.database.connection().query_one(&query).await?.is_some() {
                return Ok(None);
            }
        }
        Ok(Some(()))
    })
    .await;
    runner.stop().await;
    result
}

async fn retain_previous_email(harness: &AuthHarness, account: Uuid) -> Result<Uuid> {
    let inbound = AccountInbound::new(harness.state.clone());
    for address in ["before@example.test", "after@example.test"] {
        inbound
            .change_account_email(account, address, Utc::now())
            .await?;
    }
    let changes = wait_for_events(harness.state.database.connection(), 1, |event| {
        event.kind == "account.email_changed"
            && event.account_id == Some(account)
            && event.metadata.get("had_previous_address") == Some(&json!(true))
    })
    .await?;
    let retained = [changes[0].id];
    assert_eq!(
        previous_account_addresses_in(harness.state.database.connection(), &retained)
            .await?
            .len(),
        1
    );
    Ok(retained[0])
}

#[tokio::test]
async fn delete_account_journals_erasure_before_saving_progress() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org_a = past_org_id(1);
        harness.create_org(org_a, "org-a").await?;
        harness.apply_users(org_a, "org-a", &["alice"]).await?;
        let alice_p = Uuid::parse_str(&harness.personal_tenant("alice").await?.id)?;
        let alice = harness.account_id_from_records(&alice_p.to_string())?;
        let retained = retain_previous_email(&harness, alice).await?;
        let replay = account_purge_functions(harness.state.library.events().clone())
            .into_iter()
            .find(|part| part.name() == "auth.previous_email")
            .context("account replay")?;
        let tx = db.database.begin_write().await?;
        replay.replay(&tx, &json!(alice)).await?;
        assert!(deleting_accounts_in(&tx, &[alice]).await?.contains(&alice));
        assert!(
            previous_account_addresses_in(&tx, &[retained])
                .await?
                .is_empty()
        );
        tx.rollback().await?;
        let person_a = person_id_in(&harness, org_a, "alice").await?;
        delete_account(&harness.state, alice).await?;
        harness.take_records();

        harness.blobs.set_fail_journal(true);
        let runner = harness.start_job(db).await?;
        until(LONG_WAIT, || async {
            Ok((harness.snapshot_records().len() == 2).then_some(()))
        })
        .await?;
        runner.stop().await;
        assert_commits(
            &harness.take_records(),
            &[
                vec![remove_person_record(org_a, person_a)],
                vec![delete_tenant_record(alice_p)],
            ],
        );
        assert_eq!(harness.blobs.journal_entries().len(), 1);

        harness.blobs.set_fail_journal(false);
        let runner = harness.start_job(db).await?;
        until(WAKE_WAIT, || async {
            Ok((harness.snapshot_records().len() == 4).then_some(()))
        })
        .await?;
        runner.stop().await;
        assert_commits(
            &harness.take_records(),
            &[vec![], vec![], vec![delete_account_record(alice)], vec![]],
        );
        assert_s3_journal_entries(&harness, alice_p, alice).await
    })
    .await
}

#[tokio::test]
async fn delete_account_refuses_every_credential_with_account_deleted() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org_a = past_org_id(1);
        harness.create_org(org_a, "org-a").await?;
        let creds = issue_org_creds(&harness, org_a, "org-a").await?;
        let session = create_browser_session(&creds.state, "alice").await?;
        let device_code = approved_device_code(&creds.state, token(&session)?, None).await?;
        let alice_p = harness.personal_tenant("alice").await?;
        let alice = harness.account_id_from_records(&alice_p.id)?;

        delete_account(&harness.state, alice).await?;

        assert_s5_auth_refusals(&creds, &session).await?;
        assert_s5_oauth_and_bob(&creds, &device_code).await?;
        assert_deleted_stale_cli_refused(&creds).await
    })
    .await
}

#[tokio::test]
async fn delete_account_purges_former_org_export_and_appearance() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (state, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let alice_p = Uuid::parse_str(&harness.personal_tenant("alice").await?.id)?;
        let alice = harness.account_id_from_records(&alice_p.to_string())?;
        let alice_person = person_id_in(&harness, org, "alice").await?;
        let bob_person = person_id_in(&harness, org, "bob").await?;
        let session = create_browser_session(&state, "alice").await?;
        assert_eq!(
            auth_request(
                &state,
                Method::PATCH,
                "/me/appearance",
                json!({"theme": "dark"}),
                Some(token(&session)?),
            )
            .await?
            .status(),
            StatusCode::OK
        );
        let (alice_key, bob_export, bob_key) =
            seed_exports(db, org, alice_person, bob_person).await?;
        harness.apply_users(org, "org-a", &["bob"]).await?;

        let connection = db.database.connection();
        let has_appearance = Cond::all().add(Expr::col(Alias::new("account_id")).eq(alice));
        assert_eq!(
            count_where(connection, "appearance", has_appearance.clone()).await?,
            1
        );

        delete_account(&state, alice).await?;
        let runner = harness.start_job(db).await?;
        let has_account = Cond::all().add(Expr::col(Alias::new("id")).eq(alice));
        until(LONG_WAIT, || async {
            Ok(
                (count_where(connection, "account", has_account.clone()).await? == 0
                    && count_where(connection, "appearance", has_appearance.clone()).await? == 0)
                    .then_some(()),
            )
        })
        .await?;
        runner.stop().await;

        let queued = Cond::all().add(Expr::col(Alias::new("location")).eq(alice_key));
        assert!(count_where(connection, "purge_rows", queued).await? > 0);
        let bob_queued = Cond::all().add(Expr::col(Alias::new("location")).eq(bob_key.clone()));
        assert_eq!(count_where(connection, "purge_rows", bob_queued).await?, 0);
        let survivor = Cond::all()
            .add(Expr::col(Alias::new("id")).eq(bob_export))
            .add(Expr::col(Alias::new("storage_key")).eq(bob_key))
            .add(Expr::col(Alias::new("revoked_at")).is_null());
        assert_eq!(count_where(connection, "export", survivor).await?, 1);
        Ok(())
    })
    .await
}

async fn seed_exports(
    db: &TestDatabase,
    org: Uuid,
    alice_person: Uuid,
    bob_person: Uuid,
) -> Result<(String, Uuid, String)> {
    let root = Root::new("lorebay")?;
    let scope = Scope {
        kind: ScopeKind::Tenant,
        id: org,
    };
    let alice_export = Uuid::now_v7();
    let bob_export = Uuid::now_v7();
    let alice_key = Location::new(&root, &scope, ObjectKind::Exports, alice_export)?
        .as_str()
        .to_owned();
    let bob_key = Location::new(&root, &scope, ObjectKind::Exports, bob_export)?
        .as_str()
        .to_owned();
    let now = Utc::now().fixed_offset();
    let later = now + TimeDelta::days(1);
    let tx = db.database.begin_write().await?;
    for (id, person, key) in [
        (alice_export, alice_person, &alice_key),
        (bob_export, bob_person, &bob_key),
    ] {
        let insert = Query::insert()
            .into_table(Alias::new("export"))
            .columns([
                Alias::new("id"),
                Alias::new("tenant_id"),
                Alias::new("started_by"),
                Alias::new("started_at"),
                Alias::new("ready_at"),
                Alias::new("expires_at"),
                Alias::new("size"),
                Alias::new("storage_key"),
                Alias::new("retain_until"),
                Alias::new("revocation_since"),
                Alias::new("record_erasure_since"),
            ])
            .values([
                id.into(),
                org.into(),
                person.into(),
                now.into(),
                now.into(),
                later.into(),
                16_i64.into(),
                key.clone().into(),
                later.into(),
                now.into(),
                now.into(),
            ])?
            .to_owned();
        tx.execute(&insert).await?;
    }
    tx.commit().await?;
    Ok((alice_key, bob_export, bob_key))
}

#[tokio::test]
async fn delete_account_stays_deleted_after_restore() -> Result<()> {
    with_database_fixture(None, async |db, postgres| {
        let original = database_account_harness(db, None).await?;
        let alice =
            create_password_account(original.store.as_ref(), "alice", "test-password").await?;
        let bob = create_password_account(original.store.as_ref(), "bob", "test-password").await?;
        let org = make_org(&original, "alice", "org-a").await?;
        original.state.org_tenant.set(org.tenant.id.clone())?;
        let session = create_browser_session(&original.state, "alice").await?;
        let caller = org_person_caller(&original.state, token(&session)?, "org-a").await?;
        add_org_person(
            &original.state,
            OrgPersonJoin::builder()
                .tenant_id(Uuid::parse_str(&org.tenant.id)?)
                .actor_account_id(alice)
                .target_account_id(bob)
                .username("bob")
                .name("Bob")
                .role(OrgRole::Admin)
                .caller(caller)
                .build(),
        )
        .await?;
        let alice_creds = issue_user_creds(&original.state, "alice", "restore-agent").await?;
        let bob_cli = cli_sign_in(&original.state, "bob").await?;
        with_database_fixture(Some((db, postgres)), async |copy, _| {
            delete_account(&original.state, alice).await?;
            let restored = database_account_harness(copy, Some(&original)).await?;
            let journal = original.blobs.as_ref();
            assert!(reapply_journal(&copy.database, journal, &restored.state.erasure).await? > 0);
            restored.state.org_tenant.set(org.tenant.id.clone())?;
            assert!(
                verify_token(&restored.parts, token(&bob_cli)?)
                    .await?
                    .is_some()
            );
            assert_deleted_credentials(
                &restored.parts,
                &alice_creds,
                &session,
                DeletionPhase::Started,
            )
            .await?;
            assert_failed_password_sign_in(&restored.state).await?;
            Ok(())
        })
        .await
    })
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeletionPhase {
    Started,
}

async fn database_account_harness(
    db: &TestDatabase,
    source: Option<&AuthHarness>,
) -> Result<AuthHarness> {
    let store = Arc::new(DatabaseAccounts::default());
    let mut harness = AuthHarness::open_with(
        db,
        source.map(|source| source.key_file.clone()),
        default_bases()?,
        Some(store.clone()),
        None,
    )
    .await?;
    harness.bind_database_accounts(&store).await?;
    Ok(harness)
}

async fn assert_failed_password_sign_in(state: &AuthState) -> Result<()> {
    let problem = password_sign_in(state, "alice", StatusCode::UNAUTHORIZED).await?;
    assert_eq!(problem["code"], "sign_in.failed");
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct S1Setup {
    alice: Uuid,
    alice_p: Uuid,
    bob: Uuid,
    org_a: Uuid,
    org_b: Uuid,
    org_c: Uuid,
    person_a: Uuid,
    person_b: Uuid,
    person_c: Uuid,
    alice_space_id: Uuid,
    alice_agent_id: String,
    alice_sign_in_id: String,
    alice_cli_token: String,
    alice_cli_refresh: String,
    alice_ended_cli_token: String,
    bob_cli_token: String,
    session_id: Uuid,
    session_refresh: String,
}

async fn setup_s1_state(
    harness: &AuthHarness,
    (auth_a, auth_c): (&AuthState, &AuthState),
    (org_a, org_b, org_c): (Uuid, Uuid, Uuid),
    parts: &Parts,
) -> Result<S1Setup> {
    let alice_p = Uuid::parse_str(&harness.personal_tenant("alice").await?.id)?;
    let bob_p = harness.personal_tenant("bob").await?.id;
    let alice = harness.account_id_from_records(&alice_p.to_string())?;
    let bob = harness.account_id_from_records(&bob_p)?;
    assert!(org_a < org_b && org_b < alice_p && alice_p < org_c);
    let alice_cli_a = cli_sign_in(auth_a, "alice").await?;
    let (_, alice_agent) = agent_sign_in(auth_a, token(&alice_cli_a)?, "s1-agent").await?;
    let alice_person = super::tokens::token_caller(auth_a, token(&alice_cli_a)?, "org-a").await?;
    let alice_space = read_space(
        &auth_a.library,
        &alice_person,
        &format!("agent-setup-{}", alice_person.person_id),
    )
    .await?;
    let (alice_ended_cli_token, bob_cli_token) =
        seed_s1_auxiliary_sign_ins(harness, auth_a, auth_c, &alice_cli_a).await?;
    let (session_id, session_refresh) = setup_s1_session(auth_a).await?;
    Ok(S1Setup::builder()
        .alice(alice)
        .alice_p(alice_p)
        .bob(bob)
        .org_a(org_a)
        .org_b(org_b)
        .org_c(org_c)
        .person_a(person_id_in(harness, org_a, "alice").await?)
        .person_b(person_id_in(harness, org_b, "alice").await?)
        .person_c(person_id_in(harness, org_c, "alice").await?)
        .alice_space_id(Uuid::parse_str(&alice_space.id)?)
        .alice_agent_id(
            resolve_agent(parts, token(&alice_agent)?)
                .await?
                .context("named org agent")?
                .agent()?
                .to_owned(),
        )
        .alice_sign_in_id(token_sid(&alice_agent)?.to_string())
        .alice_cli_token(token(&alice_cli_a)?)
        .alice_cli_refresh(refresh(&alice_cli_a)?)
        .alice_ended_cli_token(alice_ended_cli_token)
        .bob_cli_token(bob_cli_token)
        .session_id(session_id)
        .session_refresh(session_refresh)
        .build())
}

async fn seed_s1_auxiliary_sign_ins(
    harness: &AuthHarness,
    auth_a: &AuthState,
    auth_c: &AuthState,
    alice_cli_a: &Value,
) -> Result<(String, String)> {
    let _ = register_and_authorize(auth_a, token(alice_cli_a)?, "s1-pending").await?;
    let browser = create_browser_session(auth_a, "alice").await?;
    let _ = approved_device_code(auth_a, token(&browser)?, None).await?;
    let alice_ended_cli = sign_out_new_cli(auth_a, "alice").await?;
    let _ = cli_sign_in(auth_c, "alice").await?;
    let bob_cli = cli_sign_in(auth_a, "bob").await?;
    let bob_person = super::tokens::token_caller(auth_a, token(&bob_cli)?, "org-a").await?;
    // Bootstrap the first org admin; the users-file setup exposes no role input.
    super::named_agents::seed_org_admin(harness, &bob_person.person_id).await?;
    Ok((
        token(&alice_ended_cli)?.to_owned(),
        token(&bob_cli)?.to_owned(),
    ))
}

async fn seed_s1_identity_and_departure(
    harness: &AuthHarness,
    auth_a: &AuthState,
    alice: Uuid,
    alice_p: Uuid,
) -> Result<()> {
    harness
        .seed_identity(alice, TEST_ISSUER, TEST_SUBJECT, None)
        .await?;
    harness.store.set_fail_delete(true);
    let change = ProfileChange::builder()
        .name("Alice Renamed".to_owned())
        .build();
    change_profile(&harness.state, alice, change).await?;
    let mut personal = harness.with_personal_spaces(auth_a)?;
    personal.org_tenant = OrgTenant::default();
    personal.org_tenant.set(alice_p.to_string())?;
    let alice_browser = create_browser_session(&personal, "alice").await?;
    seed_departure(&personal, "alice", token(&alice_browser)?, "Personal dep").await?;
    Ok(())
}

async fn sign_out_new_cli(auth: &AuthState, username: &str) -> Result<Value> {
    let cli = cli_sign_in(auth, username).await?;
    let logout = auth_request(
        auth,
        Method::DELETE,
        "/sign-in",
        json!({}),
        Some(token(&cli)?),
    )
    .await?;
    anyhow::ensure!(logout.status() == StatusCode::OK);
    Ok(cli)
}

async fn setup_s1_session(auth_a: &AuthState) -> Result<(Uuid, String)> {
    let session = create_browser_session(auth_a, "alice").await?;
    let session_id = Uuid::parse_str(
        session["session"]["id"]
            .as_str()
            .context("missing session id")?,
    )?;
    let refreshed = response_json(
        auth_request(
            auth_a,
            Method::POST,
            "/me/sessions/refresh",
            json!({ "refresh_token": refresh(&session)? }),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok((session_id, refresh(&refreshed)?.to_owned()))
}

async fn verify_s1_before_job(
    harness: &AuthHarness,
    auth_a: &AuthState,
    alice: Uuid,
    bob: Uuid,
    session_refresh: &str,
) -> Result<()> {
    let Err(taken_err) = change_profile(
        &harness.state,
        bob,
        ProfileChange::builder()
            .username(TenantSlug::try_from("alice".to_owned())?)
            .build(),
    )
    .await
    else {
        anyhow::bail!("live username alice must be refused");
    };
    assert!(matches!(
        taken_err,
        ProfileError::Tenant(TenantError::SlugTaken { .. })
    ));
    harness.take_records();

    delete_account(&harness.state, alice).await?;
    assert_commits(
        &harness.take_records(),
        &[vec![delete_account_record(alice)]],
    );

    let err_body = response_json(
        auth_request(
            auth_a,
            Method::POST,
            "/me/sessions/refresh",
            json!({ "refresh_token": session_refresh }),
            None,
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(err_body["code"], "caller.account_deleted");

    delete_account(&harness.state, alice).await?;
    assert_commits(&harness.take_records(), &[vec![]]);

    let Err(profile_err) = change_profile(
        &harness.state,
        alice,
        ProfileChange::builder()
            .name("Alice Blocked".to_owned())
            .build(),
    )
    .await
    else {
        anyhow::bail!("change_profile after deletion start must be refused");
    };
    assert!(matches!(profile_err, ProfileError::AccountDeleted));
    assert!(harness.take_records().is_empty());
    Ok(())
}

async fn run_s1_job_to_completion(
    db: &TestDatabase,
    harness: &AuthHarness,
    auth_a: &AuthState,
    setup: &S1Setup,
) -> Result<()> {
    let runner = harness.start_job(db).await?;
    until(LONG_WAIT, || async {
        Ok(
            (harness.snapshot_records().len() == 6
                && harness.store.deleted_identities().len() == 1)
                .then_some(()),
        )
    })
    .await?;
    assert_commits(
        &harness.take_records(),
        &[
            org_departure_records(setup)?,
            vec![remove_person_record(setup.org_b, setup.person_b)],
            vec![remove_person_record(setup.org_c, setup.person_c)],
            vec![delete_tenant_record(setup.alice_p)],
            vec![],
            vec![delete_account_record(setup.alice)],
        ],
    );
    assert_s1_mid_state(harness, auth_a, setup).await?;

    runner.stop().await;
    harness.store.set_fail_delete(false);
    let runner = harness.start_job(db).await?;
    until(WAKE_WAIT, || async {
        Ok(
            (harness.snapshot_records().len() == 1
                && harness.store.deleted_identities().len() == 2)
                .then_some(()),
        )
    })
    .await?;
    runner.stop().await;
    assert_commits(&harness.take_records(), &[vec![]]);
    assert_eq!(
        harness.store.deleted_identities()[1],
        (
            false,
            OutsideIdentity::builder()
                .issuer(TEST_ISSUER)
                .subject(TEST_SUBJECT)
                .build()
        )
    );
    retained_org_history(auth_a, setup).await?;
    assert_s1_tombstones_and_privacy(harness, setup).await
}

fn org_departure_records(setup: &S1Setup) -> Result<Vec<OperationWriteRecord>> {
    let person = remove_person_record(setup.org_a, setup.person_a);
    let membership = |kind, id| {
        let mut record = person.clone();
        record.space_id = Some(setup.alice_space_id.to_string());
        record.refs[0].space_id = Some(setup.alice_space_id);
        record.refs[0].record = Some(RecordRef::builder().kind(kind).id(id).build());
        record
    };
    Ok(vec![
        membership("agent", Uuid::parse_str(&setup.alice_agent_id)?),
        membership("person", setup.person_a),
        person,
    ])
}

async fn assert_s1_revoked_access(auth_a: &AuthState, setup: &S1Setup) -> Result<()> {
    for cli_token in [&setup.alice_cli_token, &setup.alice_ended_cli_token] {
        let cli_err = response_json(
            auth_request(
                auth_a,
                Method::GET,
                "/namespaces/org-a/agents",
                json!({}),
                Some(cli_token),
            )
            .await?,
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(cli_err["code"], "auth.unauthorized");
    }
    Ok(())
}

async fn assert_s1_post_deletion_api(
    harness: &AuthHarness,
    auth_a: &AuthState,
    setup: &S1Setup,
) -> Result<()> {
    let tx = harness.state.database.connection().begin().await?;
    let gone = resolve_tenant(&tx, "alice").await;
    tx.commit().await?;
    assert!(matches!(gone, Err(TenantError::NotFound)));
    assert!(matches!(
        delete_account(&harness.state, setup.alice).await,
        Err(AccountDeletionError::NotFound)
    ));
    assert!(matches!(
        change_profile(
            &harness.state,
            setup.alice,
            ProfileChange::builder().name("After".to_owned()).build(),
        )
        .await,
        Err(ProfileError::NotFound)
    ));
    assert_s1_revoked_access(auth_a, setup).await?;
    let oauth = response_json(
        refresh_oauth_response(auth_a, "lorebay-cli", &setup.alice_cli_refresh).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(oauth["error"], "invalid_grant");
    assert!(oauth.get("code").is_none());
    let refresh_err = response_json(
        auth_request(
            auth_a,
            Method::POST,
            "/me/sessions/refresh",
            json!({ "refresh_token": setup.session_refresh }),
            None,
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(refresh_err["code"], "auth.unauthorized");
    assert_failed_password_sign_in(auth_a).await?;
    assert_deleted_reads(harness, setup, false).await
}

async fn assert_deleted_reads(harness: &AuthHarness, s: &S1Setup, mid: bool) -> Result<()> {
    let c = harness.state.database.connection();
    let del = deleting_accounts_in(c, &[s.alice]).await?;
    let read = |l| {
        AccountEmailRead::builder()
            .account_id(s.alice)
            .lookup(l)
            .build()
    };
    let reqs = [
        read(AccountEmailLookup::Status),
        read(AccountEmailLookup::VerifiedAddress),
    ];
    assert_eq!(
        account_email_states_in(c, &reqs).await?[&s.alice],
        AccountEmailState::Gone
    );
    if mid {
        assert!(del.contains(&s.alice));
    } else {
        assert!(del.is_empty());
        assert!(
            notification_accounts_in(c, s.org_a, &[s.person_a])
                .await?
                .is_empty()
        );
        assert!(
            notification_tenant_links_in(c, &[s.alice])
                .await?
                .is_empty()
        );
    }
    Ok(())
}

async fn retained_org_history(auth: &AuthState, setup: &S1Setup) -> Result<()> {
    let caller = super::tokens::token_caller(auth, &setup.bob_cli_token, "org-a").await?;
    let namespace = lorebay_core::read_namespace(&auth.library, &caller, "org-a").await?;
    assert!(namespace.permissions.iter().any(|p| p == "manage_agents"));
    let agent = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/agents/{}", setup.alice_agent_id),
            Value::Null,
            Some(&setup.bob_cli_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(agent["id"], setup.alice_agent_id);
    assert_eq!(agent["name"], "s1-agent");
    let mut departed = caller.clone();
    departed.person_id = setup.person_a.to_string();
    departed.agent = Some(lorebay_core::AgentIdentity {
        id: setup.alice_agent_id.clone(),
        name: "s1-agent".into(),
    });
    assert_removal_moment(
        auth,
        setup.org_a,
        &departed,
        Some(setup.person_a),
        "account_deleted",
    )
    .await?;
    assert_eq!(agent["sponsor"], setup.person_a.to_string());
    let connection = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/sign-ins/{}", setup.alice_sign_in_id),
            Value::Null,
            Some(&setup.bob_cli_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(connection["id"], setup.alice_sign_in_id);
    assert_eq!(connection["state"], "disconnected");
    assert!(connection["ending"]["at"].is_string());
    assert!(
        connection["agents"]
            .as_array()
            .context("retained carried agents")?
            .iter()
            .any(|row| row["id"] == setup.alice_agent_id)
    );
    Ok(())
}

async fn assert_s1_tombstones_and_privacy(harness: &AuthHarness, setup: &S1Setup) -> Result<()> {
    assert_tombstone(
        harness,
        Scope::builder()
            .kind(ScopeKind::Tenant)
            .id(setup.alice_p)
            .build(),
        PurgeClass::Hour,
    )
    .await?;
    assert_tombstone(
        harness,
        Scope::builder()
            .kind(ScopeKind::Account)
            .id(setup.alice)
            .build(),
        PurgeClass::Hour,
    )
    .await?;
    let rows = harness
        .count_account_rows(
            setup.alice,
            setup.session_id,
            setup.alice_p,
            (TEST_ISSUER, TEST_SUBJECT),
        )
        .await?;
    assert_eq!(rows, 0);
    let (auth_b, _) = harness.apply_org(setup.org_b, "org-b", &["bob"]).await?;
    let bob_b = cli_sign_in(&auth_b, "bob").await?;
    let bob_agent = seed_departure(&auth_b, "org-b", token(&bob_b)?, "Keep").await?;
    let (auth_c, _) = harness.apply_org(setup.org_c, "org-c", &["bob"]).await?;
    let bob_c = cli_sign_in(&auth_c, "bob").await?;
    seed_departure(&auth_c, "org-c", token(&bob_c)?, "Purge").await?;
    for _ in 0..2 {
        delete_org_tenant(&harness.state, None, &setup.org_c.to_string()).await?;
    }
    let ids = (TEST_ISSUER, TEST_SUBJECT);
    let org_rows = harness
        .count_account_rows(setup.alice, setup.session_id, setup.org_c, ids)
        .await?;
    assert_eq!(org_rows, 0, "org departure notice must be purged");
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let err = lorebay_core::list_spaces(&auth_b.library, &bob_agent, page, None)
        .await
        .err()
        .context("surviving")?;
    assert_eq!(err.code(), "agent.disconnected");
    Ok(())
}

async fn seed_departure(auth: &AuthState, slug: &str, bearer: &str, name: &str) -> Result<Caller> {
    let (_, tok) = agent_sign_in(auth, bearer, name).await?;
    let req = Request::builder().header("authorization", format!("Bearer {bearer}"));
    let (mut parts, ()) = req.extension(ListenerKind::Internal).body(())?.into_parts();
    let owner = VerifiedCaller::from_request_parts(&mut parts, auth)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
        .library_caller();
    let path = format!("/namespaces/{slug}/agents");
    let res = auth_request(auth, Method::GET, &path, Value::Null, Some(bearer)).await?;
    let list = response_json(res, StatusCode::OK).await?;
    let id = list["items"][0]["id"].as_str().context("id")?.to_owned();
    let sp = format!("agent-setup-{}", owner.person_id);
    lorebay_core::remove_agent(&auth.library, &owner, &sp, &id, true).await?;
    let agent = Some(lorebay_core::AgentIdentity {
        id,
        name: name.into(),
    });
    Ok(Caller {
        agent,
        agent_sign_in_id: Some(token_sid(&tok)?.to_string()),
        ..owner
    })
}

async fn assert_s1_mid_state(
    harness: &AuthHarness,
    auth_a: &AuthState,
    setup: &S1Setup,
) -> Result<()> {
    let tx = harness.state.database.connection().begin().await?;
    for (org, person_id) in [
        (setup.org_a, setup.person_a),
        (setup.org_b, setup.person_b),
        (setup.org_c, setup.person_c),
    ] {
        let person = person_by_id(&tx, &org.to_string(), &person_id.to_string())
            .await?
            .context("missing removed person")?;
        assert!(person.removed_at.is_some());
        assert!(person.left, "deleted account must record as left");
    }
    assert!(
        tenants_by_id(&tx, from_ref(&setup.alice_p.to_string()))
            .await?
            .is_empty()
    );
    tx.commit().await?;
    response_json(
        auth_request(
            auth_a,
            Method::GET,
            "/namespaces/org-a/agents",
            json!({}),
            Some(&setup.bob_cli_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    retained_org_history(auth_a, setup).await?;
    let calls = harness.store.deleted_identities();
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].0);
    assert_eq!(calls[0].1.issuer, TEST_ISSUER);
    assert_eq!(calls[0].1.subject, TEST_SUBJECT);
    assert_deleted_reads(harness, setup, true).await
}

async fn assert_s3_journal_entries(
    harness: &AuthHarness,
    personal_id: Uuid,
    account_id: Uuid,
) -> Result<()> {
    let p_tombstone = assert_tombstone(
        harness,
        Scope::builder()
            .kind(ScopeKind::Tenant)
            .id(personal_id)
            .build(),
        PurgeClass::Hour,
    )
    .await?;
    let a_tombstone = assert_tombstone(
        harness,
        Scope::builder()
            .kind(ScopeKind::Account)
            .id(account_id)
            .build(),
        PurgeClass::Hour,
    )
    .await?;
    let entries = harness.blobs.journal_entries();
    assert_eq!(entries.len(), 4);
    assert!(entries.windows(2).all(|pair| pair[0].name < pair[1].name));
    let start: Value = serde_json::from_slice(&entries[0].bytes)?;
    let first: Value = serde_json::from_slice(&entries[1].bytes)?;
    let second: Value = serde_json::from_slice(&entries[2].bytes)?;
    let third: Value = serde_json::from_slice(&entries[3].bytes)?;
    assert_eq!(start["tombstones"], json!([]));
    assert_eq!(
        start["parts"],
        json!({"auth.account_deletion": [account_id, start["id"]]})
    );
    assert_ne!(first["id"], second["id"]);
    assert_eq!(first["tombstones"][0]["id"], p_tombstone.to_string());
    assert_eq!(second["tombstones"], json!([]));
    assert_eq!(third["tombstones"][0]["id"], a_tombstone.to_string());
    assert_eq!(third["tombstones"][0]["scope_id"], json!(account_id));
    assert_eq!(third["parts"], start["parts"]);
    Ok(())
}

async fn assert_s5_auth_refusals(creds: &OrgCreds, session: &Value) -> Result<()> {
    assert_deleted_credentials(&creds.parts, &creds.alice, session, DeletionPhase::Started).await?;
    assert_auth_deleted(
        &creds.state,
        Method::GET,
        "/namespaces/org-a/agents",
        json!({}),
        Some(token(&creds.alice.cli)?),
    )
    .await?;
    let deleted = response_json(
        refresh_oauth_response(&creds.state, "lorebay-cli", refresh(&creds.alice.cli)?).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(deleted["error"], "invalid_grant");
    assert_eq!(deleted["error_description"], "This account was deleted.");
    assert_eq!(deleted["code"], "caller.account_deleted");
    assert_auth_deleted(
        &creds.state,
        Method::DELETE,
        "/sign-in",
        json!({}),
        Some(token(session)?),
    )
    .await?;
    assert_auth_deleted(
        &creds.state,
        Method::POST,
        "/me/sessions/refresh",
        json!({ "refresh_token": refresh(session)? }),
        None,
    )
    .await?;
    assert_s5_session_creation_refused(&creds.state).await
}

async fn assert_deleted_stale_cli_refused(creds: &OrgCreds) -> Result<()> {
    let tx = creds.state.database.begin_write().await?;
    let stale_at = (Utc::now() - TimeDelta::days(91)).fixed_offset();
    tx.execute(
        &Query::update()
            .table(Alias::new("person_sign_in"))
            .value(Alias::new("last_used_at"), Expr::value(stale_at))
            .to_owned(),
    )
    .await?;
    creds.state.database.commit_write(tx).await?;
    assert_auth_deleted(
        &creds.state,
        Method::GET,
        "/namespaces/org-a/people",
        json!({}),
        Some(token(&creds.alice.cli)?),
    )
    .await
}

async fn assert_s5_session_creation_refused(state: &AuthState) -> Result<()> {
    let session_err = password_sign_in(state, "alice", StatusCode::UNAUTHORIZED).await?;
    assert_eq!(session_err["code"], "caller.account_deleted");
    assert_eq!(session_err["detail"], "This account was deleted.");
    assert_eq!(session_err["exit_code"], 3);
    Ok(())
}

async fn assert_deleted_credentials(
    parts: &Parts,
    user: &UserCreds,
    session: &Value,
    phase: DeletionPhase,
) -> Result<()> {
    for bearer in [token(session)?, token(&user.cli)?] {
        let result = verify_token(parts, bearer).await;
        match phase {
            DeletionPhase::Started => assert!(matches!(
                result
                    .err()
                    .context("expected AccountDeleted refusal")?
                    .downcast_ref::<CallerError>(),
                Some(CallerError::AccountDeleted)
            )),
        }
    }
    let error = resolve_agent(parts, token(&user.agent)?)
        .await
        .err()
        .context("deleted account agent must fail caller resolution")?;
    assert!(
        matches!(
            (phase, error.downcast_ref::<CallerError>()),
            (DeletionPhase::Started, Some(CallerError::AccountDeleted))
        ),
        "unexpected agent refusal: {error:#}"
    );
    Ok(())
}

async fn assert_s5_oauth_and_bob(creds: &OrgCreds, device_code: &str) -> Result<()> {
    let agent_err = response_json(
        auth_request(
            &creds.state,
            Method::POST,
            "/oauth/token",
            json!({
                "grant_type": "refresh_token",
                "client_id": creds.alice.agent_client,
                "refresh_token": refresh(&creds.alice.agent)?
            }),
            None,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(agent_err["error"], "invalid_grant");
    assert_eq!(agent_err["error_description"], "This account was deleted.");
    assert_eq!(agent_err["code"], "caller.account_deleted");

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
    assert_eq!(device_err["error_description"], "This account was deleted.");
    assert_eq!(device_err["code"], "caller.account_deleted");

    response_json(
        auth_request(
            &creds.state,
            Method::GET,
            "/namespaces/org-a/agents",
            json!({}),
            Some(token(&creds.bob.cli)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn assert_auth_deleted(
    state: &AuthState,
    method: Method,
    path: &str,
    body: Value,
    bearer: Option<&str>,
) -> Result<()> {
    let response = auth_request(state, method, path, body, bearer).await?;
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    let problem = response_json(response, StatusCode::UNAUTHORIZED).await?;
    assert_eq!(problem["code"], "caller.account_deleted");
    assert_eq!(problem["title"], "Account deleted");
    assert_eq!(problem["detail"], "This account was deleted.");
    assert_eq!(problem["exit_code"], 3);
    Ok(())
}

pub(super) async fn issue_org_creds(
    harness: &AuthHarness,
    org_id: Uuid,
    slug: &str,
) -> Result<OrgCreds> {
    let (state, parts) = harness.apply_org(org_id, slug, &["alice", "bob"]).await?;
    let alice = issue_user_creds(&state, "alice", &format!("alice-{slug}")).await?;
    let bob = issue_user_creds(&state, "bob", &format!("bob-{slug}")).await?;
    Ok(OrgCreds {
        org_id,
        state,
        parts: Arc::new(parts),
        alice,
        bob,
    })
}

async fn issue_user_creds(state: &AuthState, login: &str, tool: &str) -> Result<UserCreds> {
    let cli = cli_sign_in(state, login).await?;
    let (agent_client, agent) = agent_sign_in(state, token(&cli)?, tool).await?;
    Ok(UserCreds {
        cli,
        agent_client,
        agent,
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

async fn setup_ended_org_cli(creds: &OrgCreds) -> Result<Value> {
    let ended_cli = sign_out_new_cli(&creds.state, "alice").await?;
    assert_cli_ended_http(
        &creds.state,
        "/namespaces/org-a/agents",
        token(&ended_cli)?,
        CliSignInEndReason::SignedOut,
    )
    .await?;
    assert_cli_ended(
        &creds.parts,
        token(&ended_cli)?,
        CliSignInEndReason::SignedOut,
    )
    .await?;
    Ok(ended_cli)
}

async fn assert_ended_org_cli_erased(creds: &OrgCreds, ended_cli: &Value) -> Result<()> {
    let access_after = response_json(
        auth_request(
            &creds.state,
            Method::GET,
            "/namespaces/org-a/agents",
            json!({}),
            Some(token(ended_cli)?),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(access_after["code"], "auth.unauthorized");
    let refresh_after = response_json(
        refresh_oauth_response(&creds.state, "lorebay-cli", refresh(ended_cli)?).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(refresh_after["error"], "invalid_grant");
    assert!(refresh_after.get("code").is_none());
    assert!(
        verify_token(&creds.parts, token(ended_cli)?)
            .await?
            .is_none()
    );
    Ok(())
}

async fn assert_org_a_users_ended(creds: &OrgCreds) -> Result<()> {
    for user in [&creds.alice, &creds.bob] {
        let cli_err = response_json(
            auth_request(
                &creds.state,
                Method::GET,
                "/namespaces/org-a/agents",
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
        refresh_oauth_response(&creds.state, "lorebay-cli", refresh(&creds.alice.cli)?).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(cli_refresh_err["error"], "invalid_grant");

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

pub(super) async fn assert_org_b_live(creds: &OrgCreds) -> Result<()> {
    for user in [&creds.alice, &creds.bob] {
        response_json(
            auth_request(
                &creds.state,
                Method::GET,
                "/namespaces/org-b/agents",
                json!({}),
                Some(token(&user.cli)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        response_json(
            refresh_oauth_response(&creds.state, "lorebay-cli", refresh(&user.cli)?).await?,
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

pub(super) async fn assert_slug_held(
    state: &AuthState,
    bob_account: Uuid,
    slug: &str,
) -> Result<()> {
    let Err(error) = change_profile(
        state,
        bob_account,
        ProfileChange::builder()
            .username(TenantSlug::try_from(slug.to_owned())?)
            .build(),
    )
    .await
    else {
        anyhow::bail!("a deleted namespace's slug must stay held");
    };
    assert!(matches!(
        error,
        ProfileError::Tenant(TenantError::SlugTaken { .. })
    ));
    Ok(())
}

async fn assert_one_day_tombstone(harness: &AuthHarness, org_id: Uuid) -> Result<Uuid> {
    assert_tombstone(
        harness,
        Scope::builder().kind(ScopeKind::Tenant).id(org_id).build(),
        PurgeClass::Day,
    )
    .await
}

pub(super) async fn assert_tombstone(
    harness: &AuthHarness,
    scope: Scope,
    class: PurgeClass,
) -> Result<Uuid> {
    let tombstones =
        covering_tombstones(harness.state.database.connection(), from_ref(&scope)).await?;
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].scope, scope);
    assert_eq!(tombstones[0].cause, ErasureCause::Deletion);
    assert_eq!(tombstones[0].class, class);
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

fn refresh(tokens: &Value) -> Result<&str> {
    tokens["refresh_token"]
        .as_str()
        .context("missing refresh_token")
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PeopleEntitlements {
    refusal: Option<Refusal>,
    line: Message,
    asks: Arc<Mutex<Vec<PeopleAsk>>>,
}

#[derive(Clone, Debug, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PeopleAsk {
    pub caller: Caller,
    pub person: String,
    pub role: RoleChange,
}

impl Entitlements for PeopleEntitlements {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            Ok(self
                .refusal(transaction, ask)
                .await?
                .map_or(Allowance::Allowed, Allowance::Refused))
        })
    }

    fn audit_enabled<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        _at: chrono::DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async { Ok(false) })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(&[WriteOperation::ChangePerson, WriteOperation::RemovePerson][..])
            .build()
    }

    fn limits<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        Box::pin(async move {
            Ok(Preview {
                lines: vec![self.line.clone()],
                refusal: self.refusal(connection, ask).await?,
            })
        })
    }

    fn check_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async { Ok(Allowance::Allowed) })
    }

    fn settle_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store_id: Uuid,
        _size: Option<u64>,
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _freed: &'a [FreedBytes],
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

impl PeopleEntitlements {
    pub(super) fn asks(&self) -> Vec<PeopleAsk> {
        let asks = self.asks.lock().unwrap_or_else(PoisonError::into_inner);
        asks.clone()
    }

    pub(super) fn new(refusal: Option<RefusalKind>) -> Self {
        Self {
            refusal: refusal.map(|kind| {
                Refusal::builder()
                    .kind(kind)
                    .code("test.people_refused")
                    .sentence(verbatim("People change refused by entitlements."))
                    .build()
            }),
            line: verbatim("The server records this departure."),
            asks: Arc::default(),
        }
    }

    async fn refusal<C: ConnectionTrait>(
        &self,
        connection: &C,
        ask: &WriteAsk<'_>,
    ) -> Result<Option<Refusal>> {
        if !matches!(
            ask.operation,
            WriteOperation::RemovePerson | WriteOperation::ChangePerson
        ) {
            return Ok(None);
        }
        let (person, role) = match ask.subject {
            Some(WriteSubject::Person(person)) if ask.operation == WriteOperation::RemovePerson => {
                (person, RoleChange::Unchanged)
            }
            Some(WriteSubject::PersonChange { person_id, role })
                if ask.operation == WriteOperation::ChangePerson =>
            {
                (person_id, role)
            }
            Some(
                WriteSubject::Account(_)
                | WriteSubject::AddPerson(_)
                | WriteSubject::ControlOperation { .. }
                | WriteSubject::Person(_)
                | WriteSubject::PersonChange { .. }
                | WriteSubject::SpaceRoleCap { .. }
                | WriteSubject::SpaceVisibility(_)
                | WriteSubject::Tenant(_),
            )
            | None => {
                anyhow::bail!("people write must name its person and delta")
            }
        };
        let caller = ask.caller.context("people caller")?;
        let stored = org_role_in(connection, &caller.tenant_id, person).await?;
        assert!(stored.active);
        if let RoleChange::Changed { before, .. } = role {
            assert_eq!(stored.role, Some(before));
        }
        self.asks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(PeopleAsk {
                caller: caller.clone(),
                person: person.to_owned(),
                role,
            });
        let refusal = if ask.operation == WriteOperation::RemovePerson
            && self.refusal.is_some()
            && !caller_has_unended_sign_in(connection, caller).await?
        {
            None
        } else {
            self.refusal.clone()
        };
        Ok(refusal)
    }
}

async fn caller_has_unended_sign_in(
    connection: &impl ConnectionTrait,
    caller: &Caller,
) -> Result<bool> {
    let session = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("person_sign_in"))
        .and_where(Expr::col(Alias::new("tenant_id")).eq(Uuid::parse_str(&caller.tenant_id)?))
        .and_where(Expr::col(Alias::new("account_id")).eq(Uuid::parse_str(
            caller.account_id.as_deref().context("removal account")?,
        )?))
        .and_where(Expr::col(Alias::new("ended_at")).is_null())
        .limit(1)
        .to_owned();
    Ok(connection.query_one(&session).await?.is_some())
}

async fn org_person_caller(state: &AuthState, bearer: &str, slug: &str) -> Result<Caller> {
    Ok(VerifiedCaller::Person(org_person_identity(state, bearer, slug).await?).library_caller())
}

pub(super) async fn org_person_identity(
    state: &AuthState,
    bearer: &str,
    slug: &str,
) -> Result<PersonCaller> {
    let (mut parts, ()) = Request::builder()
        .uri(format!("/namespaces/{slug}/people"))
        .extension(ListenerKind::Internal)
        .extension(TargetNamespace(slug.to_owned()))
        .extension(Extensions::default())
        .header("authorization", format!("Bearer {bearer}"))
        .body(())?
        .into_parts();
    Ok(VerifiedCaller::from_request_parts(&mut parts, state)
        .await
        .map_err(|error| anyhow::anyhow!("caller rejected: {error:?}"))?
        .person()?
        .clone())
}

async fn delete_account_with_key(state: &AuthState, token: &str, key: &str) -> Result<Response> {
    auth_request_with_headers(
        state,
        (Method::DELETE, "/me/account"),
        json!({"confirm": "alice"}),
        Some(token),
        &[("Idempotency-Key", key)],
    )
    .await
}

#[tokio::test]
async fn delete_account_route_takes_a_fresh_sign_in_and_starts_once() -> Result<()> {
    with_database(async |db| {
        let h = database_account_harness(db, None).await?;
        let mut state = h.state.clone();
        state.settings.fresh_sign_in_for = Duration::ZERO;
        create_password_account(h.store.as_ref(), "alice", "test-password").await?;
        let sess = create_browser_session(&state, "alice").await?;
        let tok = token(&sess)?;
        let key = Uuid::now_v7().to_string();

        let stale = delete_account_with_key(&state, tok, &key).await?;
        let stale_body = response_json(stale, StatusCode::FORBIDDEN).await?;
        assert_eq!(stale_body["code"], "session.fresh_sign_in_required");
        let challenge = stale_body["challenge"]
            .as_str()
            .context("fresh challenge")?;

        let fresh = auth_request_with_headers(
            &state,
            (Method::POST, "/me/sessions"),
            json!({
                "method": "password",
                "login": "alice",
                "password": "test-password",
                "fresh_challenge": challenge,
            }),
            None,
            &[(
                "Lorebay-Device",
                "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
            )],
        )
        .await?;
        let fresh_body = response_json(fresh, StatusCode::CREATED).await?;
        let fresh_tok = fresh_body["access_token"].as_str().context("fresh token")?;

        h.take_records();
        let deleted = delete_account_with_key(&state, fresh_tok, &key).await?;
        let started = response_json(deleted, StatusCode::OK).await?;
        assert_eq!(started["outcome"], "done");
        let records = h.take_records();
        assert_eq!(
            records
                .iter()
                .flatten()
                .filter(|record| record.event_kind == Some(ACCOUNT_DELETION_STARTED))
                .count(),
            1
        );

        let replay = delete_account_with_key(&state, fresh_tok, &key).await?;
        let replay_body = response_json(replay, StatusCode::UNAUTHORIZED).await?;
        assert_eq!(replay_body["code"], "caller.account_deleted");
        Ok(())
    })
    .await
}

async fn cli_deletion_harness(
    db: &TestDatabase,
    step_up: bool,
) -> Result<(AuthHarness, AuthState)> {
    let h = database_account_harness(db, None).await?;
    create_password_account(h.store.as_ref(), "alice", "test-password").await?;
    let org = make_org(&h, "alice", "org-a").await?;
    h.state.org_tenant.set(org.tenant.id)?;
    let state = if step_up {
        h.with_step_up(&h.state)?
    } else {
        h.state.clone()
    };
    Ok((h, state))
}

async fn empty_delete_account(state: &AuthState, bearer: &str) -> Result<Response> {
    let request = Request::builder()
        .method(Method::DELETE)
        .uri("/me/account")
        .extension(ListenerKind::Public)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
        .body(Body::empty())?;
    Ok(auth_router(state).oneshot(request).await?)
}

async fn fresh_alice_session(state: &AuthState, key: &str) -> Result<String> {
    let sess = create_browser_session(state, "alice").await?;
    let stale = delete_account_with_key(state, token(&sess)?, key).await?;
    let stale_body = response_json(stale, StatusCode::FORBIDDEN).await?;
    let challenge = stale_body["challenge"]
        .as_str()
        .context("fresh challenge")?;
    let fresh = auth_request_with_headers(
        state,
        (Method::POST, "/me/sessions"),
        json!({
            "method": "password",
            "login": "alice",
            "password": "test-password",
            "fresh_challenge": challenge,
        }),
        None,
        &[(
            "Lorebay-Device",
            "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
        )],
    )
    .await?;
    let fresh_body = response_json(fresh, StatusCode::CREATED).await?;
    Ok(fresh_body["access_token"]
        .as_str()
        .context("fresh token")?
        .to_owned())
}

#[tokio::test]
async fn cli_delete_account_hands_off_a_step_up_link() -> Result<()> {
    with_database(async |db| {
        let (_, state) = cli_deletion_harness(db, true).await?;
        let browser = create_browser_session(&state, "alice").await?;
        for name in [Some("work-laptop"), None] {
            let cli = cli_sign_in_named(&state, "alice", name).await?;
            let response = empty_delete_account(&state, token(&cli)?).await?;
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            let body = response_json(response, StatusCode::ACCEPTED).await?;
            assert_eq!(body["outcome"], "waiting");
            let link = body["short_link"].as_str().context("short_link")?;
            let prefix = format!("{}/u/", state.library.settings().web_base);
            let tok = link.strip_prefix(&prefix).context("step-up link prefix")?;
            let read = auth_json(
                &state,
                (Method::GET, &format!("/namespaces/org-a/links/{tok}")),
                Value::Null,
                Some(token(&browser)?),
                StatusCode::OK,
            )
            .await?;
            assert_eq!(read["kind"], "step_up_hand_off");
            assert_eq!(read["name"], json!(name));
        }
        let preview = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(token(&browser)?),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert!(preview["preview"].is_array());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn cli_delete_account_refused_where_step_up_page_is_not_served() -> Result<()> {
    with_database(async |db| {
        let (h, state) = cli_deletion_harness(db, false).await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let cli_tok = token(&cli)?;
        let problem = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(cli_tok),
            StatusCode::NOT_IMPLEMENTED,
        )
        .await?;
        assert_eq!(problem["code"], "server.feature_unsupported");
        assert_eq!(
            problem["detail"],
            "This Lorebay server doesn't serve the step-up page that deleting an account takes."
        );
        h.clock
            .set(h.clock.now() + state.settings.step + Duration::from_secs(1));
        assert_eq!(run_cleanup(&state).await?.hand_offs, 0);
        auth_json(
            &state,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(cli_tok),
            StatusCode::OK,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_delete_account_refused_person_only() -> Result<()> {
    with_database(async |db| {
        let (h, state) = cli_deletion_harness(db, true).await?;
        let browser = create_browser_session(&state, "alice").await?;
        let browser_tok = token(&browser)?;
        let (_, agent_toks) = agent_sign_in(&state, browser_tok, "Worker").await?;
        let problem = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(token(&agent_toks)?),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(problem["code"], "caller.person_only");
        h.clock
            .set(h.clock.now() + state.settings.step + Duration::from_secs(1));
        assert_eq!(run_cleanup(&state).await?.hand_offs, 0);
        let preview = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(browser_tok),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert!(preview["preview"].is_array());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn confirmed_deletion_refuses_the_cli_link_read() -> Result<()> {
    with_database(async |db| {
        let (h, mut state) = cli_deletion_harness(db, true).await?;
        state.settings.fresh_sign_in_for = Duration::ZERO;
        create_password_account(h.store.as_ref(), "bob", "test-password").await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let cli_tok = token(&cli)?;
        let handed = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(cli_tok),
            StatusCode::ACCEPTED,
        )
        .await?;
        let link_tok = handed["short_link"]
            .as_str()
            .and_then(|s| s.rsplit('/').next())
            .context("link_tok")?;
        let key = Uuid::now_v7().to_string();
        let fresh_tok = fresh_alice_session(&state, &key).await?;
        let started = delete_account_with_key(&state, &fresh_tok, &key).await?;
        assert_eq!(
            response_json(started, StatusCode::OK).await?["outcome"],
            "done"
        );
        let denied = auth_json(
            &state,
            (Method::GET, &format!("/namespaces/org-a/links/{link_tok}")),
            Value::Null,
            Some(cli_tok),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(denied["code"], "caller.account_deleted");
        assert_eq!(denied["detail"], "This account was deleted.");
        let bob = create_browser_session(&state, "bob").await?;
        let bob_personal = h.personal_tenant("bob").await?;
        auth_json(
            &state,
            (
                Method::GET,
                &format!("/namespaces/{}/links/{link_tok}", bob_personal.slug),
            ),
            Value::Null,
            Some(token(&bob)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn delete_account_preview_includes_org_agent_vendor() -> Result<()> {
    with_database(async |db| {
        let (h, state) = cli_deletion_harness(db, false).await?;
        let state = h.with_personal_step_up(&state)?;
        let cli = cli_sign_in(&state, "alice").await?;
        let browser = create_browser_session(&state, "alice").await?;
        let personal = h.personal_tenant("alice").await?;
        let personal_owner = org_person_caller(&state, token(&browser)?, &personal.slug).await?;
        let notes = create_space_as_owner(
            &state.library,
            &personal_owner,
            NewSpace::new("Private notes".into(), None)?,
        )
        .await?;
        let owner = super::tokens::token_caller(&state, token(&cli)?, "org-a").await?;
        let prompt = super::named_agents::team_prompt(&state, &cli).await?;
        let tool = super::named_agents::connection(&state, token(&cli)?, "Claude Code").await?;
        let agent_id =
            super::named_agents::seed_joined_agent(&state, &prompt, &tool, "Harbor").await?;
        let expected = org_agent_vendor(&state, &owner, &prompt.space.id, &agent_id).await?;
        let preview = auth_json(
            &state,
            (Method::DELETE, "/me/account"),
            json!({}),
            Some(token(&browser)?),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        let preview = preview["preview"].as_array().context("preview array")?;
        let personal = preview
            .iter()
            .find(|item| item["kind"] == "namespace")
            .context("personal namespace preview")?;
        assert_eq!(
            personal["space_names"],
            json!([{ "id": notes.id, "slug": notes.slug, "name": notes.name }])
        );
        let org = preview
            .iter()
            .find(|item| item["kind"] == "org")
            .context("org preview item")?;
        let agent = &org["agents"][0];
        assert_eq!(agent["id"], agent_id);
        assert_eq!(agent["vendor"], serde_json::to_value(&expected)?);
        let name = expected.as_ref().map_or("", |vendor| vendor.name.as_str());
        assert_eq!(agent["harness"], name);
        Ok(())
    })
    .await
}

async fn org_agent_vendor(
    state: &AuthState,
    owner: &Caller,
    space_id: &str,
    agent_id: &str,
) -> Result<Option<lorebay_core::KnowledgeProposalVendor>> {
    let roster = lorebay_core::list_space_members(
        &state.library,
        owner,
        space_id,
        PageOptions::new(None, None, PageSizes::default())?,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    let member = roster
        .items
        .into_iter()
        .flat_map(|row| row.agents)
        .find(|row| row.agent.id == agent_id)
        .context("space agent member")?;
    Ok(member.agent.vendor)
}
