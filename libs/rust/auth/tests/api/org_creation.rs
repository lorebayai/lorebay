use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use lorebay_auth::{AuthState, CreatedOrg, NewOrg, create_org_in_write};
use lorebay_core::{
    CREATOR_ACCOUNT_ID, NewSpace, OrgRole, Position, TENANT_KIND, TenantDetails, head_position,
    read_events, read_space, tenants_by_id,
};
use lorebay_database::begin_read;
use sea_orm::sea_query::{Alias, Asterisk, ColumnDef, Expr, ExprTrait, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::json;
use uuid::Uuid;

use super::helpers::{AuthHarness, TestDatabase, with_database};
use super::named_agents::CreateRoleObserver;

const HOST_ROWS: &str = "test_host_rows";
const HOST_FAILURE: &str = "host write failed";

#[tokio::test]
async fn create_org_rolls_back_first_space_and_host_rows_when_host_write_fails() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, creator) = setup(db).await?;
        create_host_table(&auth).await?;
        let before = head_position(auth.database.connection()).await?;
        let tx = auth.database.begin_write().await?;
        let input = org(creator)?;
        let outcome = auth
            .library
            .run_write_in_transaction(&tx, async |write| create_org_in_write(write, input).await)
            .await?;
        let created = &outcome.value;
        assert!(created.space.is_some());
        assert_eq!(
            fail_host_write(&tx, created).await.unwrap_err().to_string(),
            HOST_FAILURE
        );
        tx.rollback().await?;
        let read = begin_read(auth.database.connection()).await?;
        assert!(
            tenants_by_id(&read, from_ref(&created.tenant.id))
                .await?
                .is_empty()
        );
        assert_eq!(host_row_count(&read).await?, 0);
        read.commit().await?;
        let caller = outcome.records[0]
            .caller
            .as_ref()
            .context("missing creator")?;
        assert!(read_space(&auth.library, caller, "team").await.is_err());
        assert_eq!(head_position(auth.database.connection()).await?, before);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_org_names_creating_account_and_kind_in_write_ask_and_event() -> Result<()> {
    with_database(async |db| {
        let (harness, state, creator) = setup(db).await?;
        let role = Arc::new(Mutex::new(None));
        let observer = CreateRoleObserver::builder()
            .role(role.clone())
            .creator(creator)
            .build();
        let auth = harness.with_entitlements(&state, Arc::new(observer))?;
        let input = org(creator)?;
        let tx = auth.database.begin_write().await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&tx, async |write| create_org_in_write(write, input).await)
            .await?;
        auth.library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        assert_eq!(*role.lock().unwrap(), Some(Some(OrgRole::Admin)));
        let created = &outcome.value;
        assert_eq!(harness.people_in(&created.tenant.id).await?.len(), 1);
        let events = read_events(auth.database.connection(), Position::START, 1000).await?;
        let event = events
            .iter()
            .find(|event| {
                event.kind == "tenant.created"
                    && event.tenant_id.map(|id| id.to_string()) == Some(created.tenant.id.clone())
            })
            .context("missing creation event")?;
        assert_eq!(event.metadata[CREATOR_ACCOUNT_ID], json!(creator));
        assert_eq!(event.metadata[TENANT_KIND], "org");
        assert_eq!(event.schema_version, 1);
        assert_eq!(
            event.actor.as_ref().unwrap().person_id.to_string(),
            created.person.id
        );
        Ok(())
    })
    .await
}

async fn setup(db: &TestDatabase) -> Result<(AuthHarness, AuthState, Uuid)> {
    let harness = AuthHarness::new(db).await?;
    let seed = Uuid::now_v7();
    harness.create_org(seed, "seed").await?;
    let (auth, _) = harness.apply_org(seed, "seed", &["alice"]).await?;
    let personal = harness.personal_tenant("alice").await?;
    let creator = harness.account_id_from_records(&personal.id)?;
    Ok((harness, auth, creator))
}

fn org(creator: Uuid) -> Result<NewOrg> {
    Ok(NewOrg::builder()
        .creator(creator)
        .details(TenantDetails::new(
            "New org".into(),
            "new-org".to_owned().try_into()?,
        )?)
        .first_space(Some(NewSpace::new("Team".into(), Some("team".into()))?))
        .build())
}

async fn create_host_table(auth: &AuthState) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    tx.execute(
        &Table::create()
            .table(Alias::new(HOST_ROWS))
            .col(ColumnDef::new(Alias::new("id")).uuid().primary_key())
            .to_owned(),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(())
}

async fn fail_host_write(tx: &DatabaseTransaction, created: &CreatedOrg) -> Result<()> {
    tx.execute(
        &Query::insert()
            .into_table(Alias::new(HOST_ROWS))
            .columns([Alias::new("id")])
            .values_panic([Uuid::parse_str(&created.tenant.id)?.into()])
            .values_panic([Uuid::parse_str(&created.person.id)?.into()])
            .to_owned(),
    )
    .await?;
    anyhow::bail!(HOST_FAILURE)
}

async fn host_row_count(tx: &DatabaseTransaction) -> Result<i64> {
    let query = Query::select()
        .expr_as(Expr::col(Asterisk).count(), Alias::new("total"))
        .from(Alias::new(HOST_ROWS))
        .to_owned();
    Ok(tx
        .query_one(&query)
        .await?
        .context("missing count")?
        .try_get("", "total")?)
}
