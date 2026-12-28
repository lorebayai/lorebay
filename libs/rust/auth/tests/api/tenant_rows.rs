use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{AuthState, OrgTenant, delete_account};
use lorebay_core::{TaskTitle, create_task};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{ErasureRegistry, PurgeClass, Root, Scope, ScopeKind, jobs as storage_jobs};
use lorebay_types::{Clock, Parts};
use sea_orm::sea_query::{Alias, Cond, Expr, ExprTrait};
use serde_json::Value;
use uuid::Uuid;

use super::account_deletion::assert_tombstone;
use super::helpers::{
    AuthHarness, TestDatabase, agent_sign_in, cli_sign_in, count_where, past_org_id, resolve_agent,
    token, until, with_database,
};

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
async fn expired_personal_agent_token_stays_unauthorized_while_account_deletion_runs() -> Result<()>
{
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (_, parts, _, agent) = personal_agent(&harness).await?;
        let alice = account_of(&harness, "alice").await?;
        delete_account(&harness.state, alice).await?;
        // Without its journal the job stops after erasing the namespace, the account still there.
        harness.blobs.set_fail_journal(true);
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
