use anyhow::{Context, Result};
use lorebay_core::{
    NewTenant, Tenant, TenantDetails, TenantError, TenantKind, tenants_by_slug,
    tenants_without_creator,
};
use lorebay_database::DatabaseOptions;
use sea_orm::{DatabaseConnection, TransactionTrait};
use uuid::Uuid;

use crate::helpers::{Fixture, seed_tenants, start_then_stop};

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
