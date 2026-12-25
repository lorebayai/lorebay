use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{
    AccountPersonState, AuthState, OrgTenant, ProfileChange, TenantDeletionError, VerifiedCaller,
    account_people_in, change_profile, delete_account, delete_org_tenant, deleting_accounts_in,
    notification_tenant_links_in,
};
use lorebay_core::{
    Caller, NewSpace, TaskTitle, TenantError, create_space_as_owner, create_task,
    get_space_join_prompt, read_task,
};
use lorebay_database::begin_read;
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Root, Scope, ScopeKind,
    erase, jobs as storage_jobs, journal_entry,
};
use lorebay_types::{Clock, Parts};
use sea_orm::sea_query::{Alias, Cond, Expr, ExprTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use super::account_deletion::{
    OrgCreds, assert_org_b_live, assert_slug_held, assert_tombstone, issue_org_creds,
    org_person_identity,
};
use super::helpers::{
    AuthHarness, TestDatabase, agent_sign_in, approved_device_code, auth_json, cli_sign_in,
    count_where, create_browser_session, past_org_id, register_and_authorize, resolve_agent, token,
    until, with_database,
};
use super::org_deletion::{caller, seed_content, setup};
use super::tokens::refresh_oauth_response;

const PURGE_WAIT: Duration = Duration::from_secs(30);

#[tokio::test]
async fn deleted_personal_namespace_rows_removed_within_the_hour() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let namespace = personal_task(&harness).await?;
        let alice = harness.account_id_from_records(&namespace.to_string())?;
        assert_eq!(namespace_rows(db, namespace).await?, 4);
        delete_account(&harness.state, alice).await?;

        let purge = run_purge(&harness, db).await?;
        let account_job = harness.start_job(db).await?;
        until(PURGE_WAIT, || async {
            Ok((namespace_rows(db, namespace).await? == 0).then_some(()))
        })
        .await?;
        account_job.stop().await;
        purge.stop().await;

        let scope = Scope::builder().kind(ScopeKind::Tenant).id(namespace);
        assert_tombstone(&harness, scope.build(), PurgeClass::Hour).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn deleted_org_slug_stays_taken_once_rows_removed() -> Result<()> {
    with_database(async |db| {
        let (harness, state, _, org) = setup(db, &["alice", "bob", "carol"]).await?;
        let cli = cli_sign_in(&state, "alice").await?;
        let owner = caller(&state, token(&cli)?).await?;
        seed_content(&harness, &state, &owner, &cli).await?;
        let neighbor = neighbor_org(&harness).await?;
        let empty = NewSpace::new("Empty".into(), None)?;
        create_space_as_owner(&state.library, &owner, empty).await?;
        let bob = account_of(&harness, "bob").await?;
        delete_org_tenant(&state, None, &org.to_string()).await?;
        assert_slug_held(&harness.state, bob, "org-a").await?;

        let purge = run_purge(&harness, db).await?;
        until_org_gone(&harness.state, org).await?;
        purge.stop().await;
        assert_slug_held(&harness.state, bob, "org-a").await?;
        assert_neighbor_intact(&neighbor).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn restored_org_rows_removed_with_sign_ins() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let browser = org_sign_ins(&harness, org).await?;
        let neighbor = neighbor_org(&harness).await?;
        erase_org_scope(&harness, org).await?;

        let purge = run_purge(&harness, db).await?;
        until(PURGE_WAIT, || async {
            Ok((namespace_rows(db, org).await? == 0).then_some(()))
        })
        .await?;
        refresh_session(&harness.state, &browser).await?;
        purge.stop().await;
        assert_neighbor_intact(&neighbor).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn former_member_account_works_once_org_rows_removed() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (a, b) = (past_org_id(1), past_org_id(2));
        harness.create_org(a, "org-a").await?;
        harness.apply_org(a, "org-a", &["alice"]).await?;
        harness.create_org(b, "org-b").await?;
        let (state_b, _) = harness.apply_org(b, "org-b", &["alice"]).await?;
        let alice = account_of(&harness, "alice").await?;
        delete_org_tenant(&harness.state, None, &a.to_string()).await?;
        let purge = run_purge(&harness, db).await?;
        until_org_gone(&harness.state, a).await?;

        assert_purged_link_listed(&harness.state, alice, a).await?;
        let listed = listed_namespaces(&state_b).await?;
        assert!(listed.contains(&"org-b".into()) && !listed.contains(&"org-a".into()));
        let account_job = harness.start_job(db).await?;
        rename_reaches(&harness, alice, b).await?;
        delete_account_to_the_end(&harness, alice).await?;
        account_job.stop().await;
        purge.stop().await;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn expired_personal_agent_token_stays_unauthorized_while_account_deletion_runs() -> Result<()>
{
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (_, parts, _, agent) = personal_agent(&harness).await?;
        let alice = account_of(&harness, "alice").await?;
        // Without its journal the job stops after erasing the namespace, the account still there.
        harness.blobs.set_fail_journal(true);
        delete_account(&harness.state, alice).await?;
        harness.take_records();
        let account_job = harness.start_job(db).await?;
        until(PURGE_WAIT, || async {
            // The person leaving the org, then the namespace.
            Ok((harness.snapshot_records().len() == 2).then_some(()))
        })
        .await?;
        account_job.stop().await;
        harness
            .clock
            .set(harness.clock.now() + Duration::from_secs(17 * 60));
        assert!(resolve_agent(&parts, token(&agent)?).await?.is_none());
        Ok(())
    })
    .await
}

async fn run_purge(harness: &AuthHarness, db: &TestDatabase) -> Result<RunningJobs> {
    let registry = harness
        .parts
        .get::<ErasureRegistry>()
        .context("missing ErasureRegistry")?;
    let jobs = storage_jobs(
        harness.blobs.clone(),
        registry,
        Root::new("lorebay")?,
        harness.clock.clone(),
        (
            &StorageSettings::default(),
            lorebay_storage::DeletionLate::default(),
        ),
    );
    Ok(JobRunner::start(db.runner_settings(harness.parts.clone()), jobs).await?)
}

/// A repeated deletion answers not found only once the org's tenant row is gone.
async fn until_org_gone(state: &AuthState, org: Uuid) -> Result<()> {
    until(PURGE_WAIT, || async {
        match delete_org_tenant(state, None, &org.to_string()).await {
            Ok(()) => Ok(None),
            Err(TenantDeletionError::Tenant(TenantError::NotFound)) => Ok(Some(())),
            Err(error) => Err(error.into()),
        }
    })
    .await
}

async fn account_of(harness: &AuthHarness, username: &str) -> Result<Uuid> {
    harness.account_id_from_records(&harness.personal_tenant(username).await?.id)
}

/// A tool alice connects in her Personal namespace, after joining an org.
async fn personal_agent(harness: &AuthHarness) -> Result<(AuthState, Parts, String, Value)> {
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (org_state, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let namespace = harness.personal_tenant("alice").await?.id;
    let mut personal = harness.with_personal_spaces(&org_state)?;
    personal.org_tenant = OrgTenant::default();
    personal.org_tenant.set(namespace.clone())?;
    let cli = cli_sign_in(&personal, "alice").await?;
    let (_, agent) = agent_sign_in(&personal, token(&cli)?, "Scribe").await?;
    Ok((personal, parts, namespace, agent))
}

/// A task in a space of alice's Personal namespace.
async fn personal_task(harness: &AuthHarness) -> Result<Uuid> {
    let (personal, parts, namespace, agent) = personal_agent(harness).await?;
    let agent = resolve_agent(&parts, token(&agent)?)
        .await?
        .context("named agent")?;
    let space = format!("agent-setup-{}", agent.person_id);
    let title = TaskTitle::try_from("Personal task".to_owned())?;
    personal
        .library
        .run_write(async |write| create_task(write, &agent, &space, title).await)
        .await?;
    Ok(namespace.parse()?)
}

async fn namespace_rows(db: &TestDatabase, namespace: Uuid) -> Result<i64> {
    let mut total = 0;
    for (table, column) in [
        ("space", "tenant_id"),
        ("space_task", "tenant_id"),
        ("space_person", "tenant_id"),
        ("space_tenant", "id"),
    ] {
        let tenant = Cond::all().add(Expr::col(Alias::new(column)).eq(namespace));
        total += count_where(db.database.connection(), table, tenant).await?;
    }
    Ok(total)
}

/// Signs alice and bob in to the org with every kind of pending grant, and returns alice's browser.
async fn org_sign_ins(harness: &AuthHarness, org: Uuid) -> Result<Value> {
    let (state, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
    let cli = cli_sign_in(&state, "alice").await?;
    let (client, agent) = agent_sign_in(&state, token(&cli)?, "Scribe").await?;
    let refresh = agent["refresh_token"].as_str().context("refresh token")?;
    let refreshed = refresh_oauth_response(&state, &client, refresh).await?;
    assert_eq!(refreshed.status(), StatusCode::OK);
    register_and_authorize(&state, token(&cli)?, "Pending").await?;
    let bob = cli_sign_in(&state, "bob").await?;
    let refresh = bob["refresh_token"].as_str().context("refresh token")?;
    let refreshed = refresh_oauth_response(&state, "lorebay-cli", refresh).await?;
    assert_eq!(refreshed.status(), StatusCode::OK);
    let browser = create_browser_session(&state, "alice").await?;
    approved_device_code(&state, token(&browser)?, None).await?;
    refresh_session(&state, &browser).await
}

/// A second live org with a space, a task, and alice's and bob's CLI and agent sign-ins.
async fn neighbor_org(harness: &AuthHarness) -> Result<(OrgCreds, Caller, String)> {
    let org = past_org_id(2);
    harness.create_org(org, "org-b").await?;
    let creds = issue_org_creds(harness, org, "org-b").await?;
    let library = &creds.state.library;
    let person = org_person_identity(&creds.state, token(&creds.alice.cli)?, "org-b").await?;
    let owner = VerifiedCaller::Person(person).library_caller();
    create_space_as_owner(library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(library, &owner, "team").await?;
    let join = format!("/namespaces/org-b/spaces/{}/join", prompt.space.id);
    let body = json!({"name": "alice-org-b", "code": prompt.join_code});
    let bearer = Some(token(&creds.alice.agent)?);
    auth_json(
        &creds.state,
        (Method::POST, &join),
        body,
        bearer,
        StatusCode::OK,
    )
    .await?;
    let agent = resolve_agent(&creds.parts, token(&creds.alice.agent)?)
        .await?
        .context("named agent")?;
    let title = TaskTitle::try_from("Neighbor task".to_owned())?;
    let task = library
        .run_write(async |write| create_task(write, &agent, "team", title).await)
        .await?;
    Ok((creds, owner, task.key))
}

async fn assert_neighbor_intact((creds, owner, task): &(OrgCreds, Caller, String)) -> Result<()> {
    read_task(&creds.state.library, owner, "team", task, None).await?;
    assert_org_b_live(creds).await
}

async fn refresh_session(state: &AuthState, session: &Value) -> Result<Value> {
    let body = json!({"refresh_token": session["refresh_token"]});
    let target = (Method::POST, "/me/sessions/refresh");
    auth_json(state, target, body, None, StatusCode::OK).await
}

/// Leaves what a journal replay leaves on a restored backup: a tombstone beside the live rows.
async fn erase_org_scope(harness: &AuthHarness, org: Uuid) -> Result<()> {
    let scope = Scope::builder().kind(ScopeKind::Tenant).id(org).build();
    let erasure = Erasure::builder()
        .scope(scope)
        .tenant_id(Some(org))
        .space_id(None)
        .cause(ErasureCause::Deletion)
        .class(PurgeClass::Day)
        .build();
    let database = &harness.state.database;
    let tx = database.begin_write().await?;
    let registry = &harness.state.erasure;
    let record = erase(&tx, registry, &[erasure], &ErasureParts::new()).await?;
    database.commit_write(tx).await?;
    journal_entry(
        database,
        harness.blobs.as_ref(),
        StorageSettings::default().storage_timeout,
        &record,
    )
    .await?;
    Ok(())
}

async fn assert_purged_link_listed(state: &AuthState, account: Uuid, org: Uuid) -> Result<()> {
    let tx = begin_read(state.database.connection()).await?;
    let links = account_people_in(&tx, account).await?;
    let link = links.iter().find(|link| link.tenant_id == org);
    let link = link.context("the purged org's link stays")?;
    assert_eq!(link.state, AccountPersonState::TenantDeleting);
    assert_eq!(links.len(), 3);
    Ok(())
}

async fn listed_namespaces(state: &AuthState) -> Result<Vec<String>> {
    let session = create_browser_session(state, "alice").await?;
    let target = (Method::GET, "/namespaces");
    let bearer = Some(token(&session)?);
    let page = auth_json(state, target, Value::Null, bearer, StatusCode::OK).await?;
    let items = page["items"].as_array().context("namespaces")?;
    Ok(items
        .iter()
        .filter_map(|item| item["slug"].as_str().map(str::to_owned))
        .collect())
}

async fn rename_reaches(harness: &AuthHarness, account: Uuid, org: Uuid) -> Result<()> {
    let change = ProfileChange::builder().name("Alice Renamed".to_owned());
    change_profile(&harness.state, account, change.build()).await?;
    until(PURGE_WAIT, || async {
        let people = harness.people_in(&org.to_string()).await?;
        let renamed = people.iter().any(|person| person.name == "Alice Renamed");
        Ok(renamed.then_some(()))
    })
    .await
}

async fn delete_account_to_the_end(harness: &AuthHarness, account: Uuid) -> Result<()> {
    delete_account(&harness.state, account).await?;
    let database = harness.state.database.connection();
    until(PURGE_WAIT, || async {
        let deleting = deleting_accounts_in(database, &[account]).await?;
        Ok(deleting.is_empty().then_some(()))
    })
    .await?;
    let links = notification_tenant_links_in(database, &[account]).await?;
    assert!(links.is_empty());
    Ok(())
}
