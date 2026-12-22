use std::collections::HashMap;

use anyhow::{Context, Result};
use lorebay_core::{
    NewTenant, Tenant, TenantDetails, TenantError, TenantKind, change_tenant, delete_tenant,
    tenant_slug_availability, tenants_by_slug, tenants_without_creator,
};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::default_org_directory;
use lorebay_storage::{ErasureRegistry, purge_functions};
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait};
use tokio::time::timeout;
use tracing::instrument::WithSubscriber;
use uuid::Uuid;

use crate::STARTUP_TIMEOUT;
use crate::helpers::{
    Fixture, WriteBoundary, seed_library, seed_tenants, start_then_stop,
    wait_for_database_lock_waiters,
};

#[tokio::test]
async fn first_start_creates_the_org_with_a_generated_id() {
    let mut fixture = Fixture::new().await;
    fixture.config.org.name = Some("Acme".into());
    fixture.config.org.slug = Some("acme".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let orgs = read_orgs(&fixture).await.unwrap();
    assert_eq!(orgs.len(), 1);
    let org = &orgs[0];
    assert_eq!(Uuid::parse_str(&org.id).unwrap().get_version_num(), 7);
    assert_eq!(org.name, "Acme");
    assert_eq!(org.slug, "acme");
    assert_eq!(org.creator_person_id, None);
    assert!(org.created_at > 0);
    start_then_stop(fixture.config.clone()).await.unwrap();
    let restarted = read_orgs(&fixture).await.unwrap();
    assert_eq!(restarted.len(), 1);
    assert_eq!(restarted[0].id, org.id);
    assert_eq!(restarted[0].created_at, org.created_at);
    fixture.close().await;
}

#[tokio::test]
async fn restart_with_new_org_slug_releases_prior_slug() {
    let mut fixture = Fixture::new().await;
    fixture.config.org.name = Some("Acme".into());
    fixture.config.org.slug = Some("acme".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let original = read_orgs(&fixture).await.unwrap().remove(0);
    fixture.config.org.name = Some("Acme HQ".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let renamed = read_orgs(&fixture).await.unwrap();
    assert_eq!(renamed.len(), 1);
    assert_eq!(renamed[0].id, original.id);
    assert_eq!(renamed[0].name, "Acme HQ");
    assert_eq!(renamed[0].slug, "acme");
    assert_eq!(renamed[0].created_at, original.created_at);
    fixture.config.org.slug = Some("acme-hq".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let database = connect(&fixture).await.unwrap();
    let transaction = database.begin().await.unwrap();
    let slugs = ["acme".to_owned(), "acme-hq".to_owned()];
    let tenants = tenants_by_slug(&transaction, &slugs).await.unwrap();
    assert_eq!(tenants.len(), 1);
    assert!(!tenants.contains_key("acme"));
    for tenant in tenants.values() {
        assert_eq!(tenant.id, original.id);
        assert_eq!(tenant.name, "Acme HQ");
        assert_eq!(tenant.slug, "acme-hq");
        assert_eq!(tenant.creator_person_id, None);
        assert_eq!(tenant.created_at, original.created_at);
    }
    let availability = tenant_slug_availability(
        &transaction,
        &slugs[0].clone().try_into().unwrap(),
        TenantKind::Org,
    )
    .await
    .unwrap();
    assert!(availability.available);
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
    delete_org(&fixture, &original.id).await.unwrap();
    assert!(read_orgs(&fixture).await.unwrap().is_empty());
    let error = start_then_stop(fixture.config.clone()).await.unwrap_err();
    assert_slug_conflict(&error);
    assert!(read_orgs(&fixture).await.unwrap().is_empty());
    fixture.close().await;
}

#[tokio::test]
async fn start_refuses_an_org_slug_another_namespace_holds() {
    let mut fixture = Fixture::new().await;
    let input = tenant("Acme personal", "acme", Some(Uuid::now_v7().to_string())).unwrap();
    let original_id = input.id.clone();
    seed_tenants(&fixture, vec![input]).await.unwrap();
    fixture.config.org.slug = Some("acme".into());
    let error = start_then_stop(fixture.config.clone()).await.unwrap_err();
    assert_slug_conflict(&error);
    assert!(read_orgs(&fixture).await.unwrap().is_empty());
    let database = connect(&fixture).await.unwrap();
    let transaction = database.begin().await.unwrap();
    let tenants = tenants_by_slug(&transaction, &["acme".into()])
        .await
        .unwrap();
    assert_eq!(tenants["acme"].id, original_id);
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
    assert_reserved_personal_conflict(&mut fixture, &original_id)
        .await
        .unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn start_refuses_two_tenants_without_a_creator() {
    let fixture = Fixture::new().await;
    let first = tenant("First", "first-org", None).unwrap();
    let second = tenant("Second", "second-org", None).unwrap();
    let mut ids = [first.id.clone(), second.id.clone()];
    ids.sort();
    seed_tenants(&fixture, vec![second, first]).await.unwrap();
    let error = start_then_stop(fixture.config.clone()).await.unwrap_err();
    let message = format!("{error:#}");
    for id in &ids {
        assert!(message.contains(id), "{message}");
    }
    let orgs = read_orgs(&fixture).await.unwrap();
    assert_eq!(orgs.len(), 2);
    assert_eq!(
        orgs.iter().map(|org| &org.id).collect::<Vec<_>>(),
        ids.iter().collect::<Vec<_>>()
    );
    fixture.close().await;
}

#[tokio::test]
async fn directory_off_creates_no_org() {
    let mut fixture = Fixture::new().await;
    fixture.config.org.bootstrap = false;
    start_then_stop(fixture.config.clone()).await.unwrap();
    assert!(read_orgs(&fixture).await.unwrap().is_empty());
    let database = connect(&fixture).await.unwrap();
    let transaction = database.begin().await.unwrap();
    assert!(
        tenants_by_slug(&transaction, &["team".into()])
            .await
            .unwrap()
            .is_empty()
    );
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn first_start_without_org_keys_makes_the_default_org() {
    let fixture = Fixture::new().await;
    assert_eq!(fixture.config.users_file, None);
    assert_eq!(fixture.config.org.name, None);
    assert_eq!(fixture.config.org.slug, None);
    start_then_stop(fixture.config.clone()).await.unwrap();
    let orgs = read_orgs(&fixture).await.unwrap();
    assert_eq!(orgs.len(), 1);
    assert_eq!(orgs[0].name, "Team");
    assert_eq!(orgs[0].slug, "team");
    assert_eq!(orgs[0].creator_person_id, None);
    fixture.close().await;
}

async fn connect(fixture: &Fixture) -> Result<DatabaseConnection> {
    Ok(DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?
    .connect_for_migrations()
    .await?)
}

async fn read_orgs(fixture: &Fixture) -> Result<Vec<Tenant>> {
    let database = connect(fixture).await?;
    let transaction = database.begin().await?;
    let tenants = tenants_without_creator(&transaction).await?;
    transaction.commit().await?;
    database.close().await?;
    Ok(tenants)
}

fn tenant(name: &str, slug: &str, creator: Option<String>) -> Result<NewTenant> {
    Ok(NewTenant::builder()
        .kind(TenantKind::Org)
        .creator_account_id(None)
        .id(Uuid::now_v7().to_string())
        .details(TenantDetails::new(
            name.into(),
            slug.to_owned().try_into()?,
        )?)
        .creator_person_id(creator)
        .build())
}

fn assert_slug_conflict(error: &anyhow::Error) {
    assert!(format!("{error:#}").contains("org.slug"), "{error:#}");
    assert!(
        matches!(
            error.downcast_ref::<TenantError>(),
            Some(TenantError::SlugTaken { .. })
        ),
        "{error:#}"
    );
}

async fn assert_reserved_personal_conflict(fixture: &mut Fixture, other_id: &str) -> Result<()> {
    fixture.config.org.slug = Some("team".into());
    start_then_stop(fixture.config.clone()).await?;
    let orgs = read_orgs(fixture).await?;
    assert_eq!(orgs.len(), 1);
    let org_id = &orgs[0].id;
    rename_namespace(fixture, other_id).await?;
    let slugs = [
        "acme".to_owned(),
        "acme-personal".to_owned(),
        "team".to_owned(),
    ];
    let before = read_current_slugs(fixture, &slugs).await?;
    assert!(!before.contains_key("acme"));
    assert_eq!(before["acme-personal"].id, other_id);
    let database = connect(fixture).await?;
    let tx = database.begin().await?;
    assert!(
        !tenant_slug_availability(&tx, &"acme".to_owned().try_into()?, TenantKind::Org)
            .await?
            .available
    );
    tx.commit().await?;
    database.close().await?;
    assert_eq!(before["team"].id, *org_id);
    fixture.config.org.slug = Some("acme".into());
    let error = start_then_stop(fixture.config.clone()).await.unwrap_err();
    assert_slug_conflict(&error);
    let after = read_current_slugs(fixture, &slugs).await?;
    assert_eq!(after.len(), before.len());
    for (slug, original) in before {
        let actual = &after[&slug];
        assert_eq!(actual.id, original.id);
        assert_eq!(actual.name, original.name);
        assert_eq!(actual.slug, original.slug);
        assert_eq!(actual.creator_person_id, original.creator_person_id);
        assert_eq!(actual.created_at, original.created_at);
    }
    let orgs = read_orgs(fixture).await?;
    assert_eq!(orgs.len(), 1);
    assert_eq!(orgs[0].id, *org_id);
    Ok(())
}

async fn rename_namespace(fixture: &Fixture, id: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?;
    let database = Database::connect(&options).await?;
    let library = seed_library(fixture, &database).await?;
    let details = TenantDetails::new(
        "Acme personal".into(),
        "acme-personal".to_owned().try_into()?,
    )?;
    let result = library
        .run_write(async |write| {
            change_tenant(write, None, id, details, TenantKind::Personal).await
        })
        .await;
    database.connection().clone().close().await?;
    result?;
    Ok(())
}

async fn read_current_slugs(
    fixture: &Fixture,
    slugs: &[String],
) -> Result<HashMap<String, Tenant>> {
    let database = connect(fixture).await?;
    let transaction = database.begin().await?;
    let tenants = tenants_by_slug(&transaction, slugs).await?;
    transaction.commit().await?;
    database.close().await?;
    Ok(tenants)
}

#[tokio::test]
async fn overlapping_first_starts_create_one_org() {
    for slugs in [["first-org", "second-org"], ["same-org", "same-org"]] {
        assert_overlapping_starts(slugs).await;
    }
}

async fn assert_overlapping_starts(slugs: [&str; 2]) {
    let fixture = Fixture::new().await;
    if fixture.postgres.is_none() {
        assert_sqlite_bootstraps(&fixture, slugs).await.unwrap();
        fixture.close().await;
        return;
    }
    let control = connect(&fixture).await.unwrap();
    let observer = connect(&fixture).await.unwrap();
    let gate = {
        let transaction = control.begin().await.unwrap();
        for slug in slugs {
            let hash = Func::cust(Alias::new("hashtextextended"))
                .args([Expr::val(slug), Expr::val(0_i64)]);
            transaction
                .execute(
                    &Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(hash))
                        .to_owned(),
                )
                .await
                .unwrap();
        }
        transaction
    };
    let starting = slugs.map(|slug| {
        let mut config = fixture.config.clone();
        config.org.slug = Some(slug.to_owned());
        config.data_directory = fixture.directory.path().join(Uuid::now_v7().to_string());
        config.storage.key_file = Some(fixture.directory.path().join("keys"));
        tokio::spawn(start_then_stop(config))
    });
    wait_for_database_lock_waiters(&observer, 2, |_| true)
        .await
        .unwrap();
    for task in &starting {
        assert!(!task.is_finished());
    }
    gate.rollback().await.unwrap();
    for task in starting {
        timeout(STARTUP_TIMEOUT, task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    observer.close().await.unwrap();
    control.close().await.unwrap();
    let orgs = read_orgs(&fixture).await.unwrap();
    fixture.close().await;
    assert_eq!(orgs.len(), 1);
    assert_eq!(Uuid::parse_str(&orgs[0].id).unwrap().get_version_num(), 7);
    assert_eq!(orgs[0].creator_person_id, None);
    assert!(slugs.contains(&orgs[0].slug.as_str()));
}

async fn assert_sqlite_bootstraps(fixture: &Fixture, slugs: [&str; 2]) -> Result<()> {
    let mut config = fixture.config.clone();
    config.org.bootstrap = false;
    start_then_stop(config).await?;
    let options = DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?;
    let mut actors = Vec::new();
    for slug in slugs {
        let database = Database::connect(&options).await?;
        let library = seed_library(fixture, &database).await?;
        let mut org = fixture.config.org.clone();
        org.slug = Some(slug.to_owned());
        actors.push((database, library, default_org_directory(&org)));
    }
    let databases: Vec<_> = actors
        .iter()
        .map(|(database, _, _)| database.clone())
        .collect();
    let holder = Database::connect(&options).await?;
    let gate = holder.begin_write().await?;
    let boundary = WriteBoundary::default();
    let starting: Vec<_> = actors
        .into_iter()
        .map(|(database, library, directory)| {
            tokio::spawn(
                async move { directory.bootstrap(&library, &database).await }
                    .with_subscriber(boundary.dispatch()),
            )
        })
        .collect();
    boundary.wait(2).await?;
    for task in &starting {
        assert!(!task.is_finished());
    }
    holder.commit_write(gate).await?;
    let mut ids = Vec::new();
    for task in starting {
        ids.push(task.await??.context("missing bootstrap org")?);
    }
    assert_eq!(ids[0], ids[1]);
    let orgs = read_orgs(fixture).await?;
    assert_eq!(orgs.len(), 1);
    assert_eq!(orgs[0].id, ids[0]);
    assert_eq!(orgs[0].creator_person_id, None);
    assert!(slugs.contains(&orgs[0].slug.as_str()));
    for database in databases {
        database.connection().clone().close().await?;
    }
    holder.connection().clone().close().await?;
    Ok(())
}

#[tokio::test]
async fn bootstrap_forwards_changed_and_empty_records_and_rolls_back_refusal() {
    use crate::helpers::{Records, recording_library};
    use lorebay_core::{WriteOperation, WriteScope, create_tenant};
    let mut fixture = Fixture::new().await;
    seed_tenants(&fixture, Vec::new()).await.unwrap();
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = Database::connect(&options).await.unwrap();
    let records = Records::default();
    let library = recording_library(&fixture, &database, records.clone())
        .await
        .unwrap();
    let mut id = None;
    for (name, expected) in [
        ("Acme", Some(WriteOperation::CreateTenant)),
        ("Acme", None),
        ("Renamed", Some(WriteOperation::ChangeTenant)),
    ] {
        fixture.config.org.name = Some(name.into());
        let actual = default_org_directory(&fixture.config.org)
            .bootstrap(&library, &database)
            .await
            .unwrap()
            .unwrap();
        if let Some(id) = &id {
            assert_eq!(id, &actual);
        }
        id = Some(actual.clone());
        let committed = records.lock().unwrap().last().unwrap().clone();
        assert_eq!(committed.len(), usize::from(expected.is_some()));
        if let Some(operation) = expected {
            assert_eq!(committed[0].operation, operation);
            assert_eq!(committed[0].scope, WriteScope::Tenant(actual.clone()));
            assert!(committed[0].caller.is_none());
            assert!(committed[0].space_id.is_none());
            assert_eq!(
                committed[0].refs[0].record.as_ref().unwrap().id.to_string(),
                actual
            );
        }
    }
    let other = tenant("Other", "occupied", Some(Uuid::now_v7().to_string())).unwrap();
    library
        .run_write(async |write| create_tenant(write, None, other).await)
        .await
        .unwrap();
    let count = records.lock().unwrap().len();
    fixture.config.org.slug = Some("occupied".into());
    let error = default_org_directory(&fixture.config.org)
        .bootstrap(&library, &database)
        .await
        .unwrap_err();
    assert_slug_conflict(&error);
    assert_eq!(records.lock().unwrap().len(), count);
    let orgs = read_orgs(&fixture).await.unwrap();
    assert_eq!(orgs[0].id, id.unwrap());
    assert_eq!(orgs[0].name, "Renamed");
    assert_eq!(orgs[0].slug, "team");
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn delete_org(fixture: &Fixture, id: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?;
    let database = Database::connect(&options).await?;
    let library = seed_library(fixture, &database).await?;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
    library
        .run_write(async |write| delete_tenant(write, None, id, TenantKind::Org, &registry).await)
        .await?;
    database.connection().clone().close().await?;
    Ok(())
}
