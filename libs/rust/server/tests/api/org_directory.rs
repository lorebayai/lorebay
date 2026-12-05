use anyhow::{Context, Result};
use lorebay_core::{
    NewTenant, Tenant, TenantDetails, tenant_slug_availability, tenants_by_slug,
    tenants_without_creator,
};
use lorebay_database::DatabaseOptions;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait};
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
async fn restart_with_a_new_org_slug_renames_and_retains_the_old() {
    let mut fixture = Fixture::new().await;
    fixture.config.org.name = Some("Acme".into());
    fixture.config.org.slug = Some("acme".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let original = read_orgs(&fixture).await.unwrap().remove(0);
    fixture.config.org.name = Some("Acme HQ".into());
    fixture.config.org.slug = Some("acme-hq".into());
    start_then_stop(fixture.config.clone()).await.unwrap();
    let database = connect(&fixture).await.unwrap();
    let transaction = database.begin().await.unwrap();
    let slugs = ["acme".to_owned(), "acme-hq".to_owned()];
    let tenants = tenants_by_slug(&transaction, &slugs).await.unwrap();
    assert_eq!(tenants.len(), 2);
    for tenant in tenants.values() {
        assert_eq!(tenant.id, original.id);
        assert_eq!(tenant.name, "Acme HQ");
        assert_eq!(tenant.slug, "acme-hq");
        assert_eq!(tenant.creator_person_id, None);
        assert_eq!(tenant.created_at, original.created_at);
    }
    let availability =
        tenant_slug_availability(&transaction, &slugs[0].clone().try_into().unwrap())
            .await
            .unwrap();
    assert!(!availability.available);
    let row = transaction
        .query_one(
            Query::select()
                .column(Alias::new("retained_at"))
                .from(Alias::new("space_tenant_slug"))
                .and_where(Expr::col(Alias::new("slug")).eq(slugs[0].clone())),
        )
        .await
        .unwrap()
        .unwrap();
    let retained_at: Option<DateTimeWithTimeZone> = row.try_get_by_index(0).unwrap();
    assert!(retained_at.is_some());
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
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
    assert!(format!("{error:#}").contains("org.slug"), "{error:#}");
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
        .id(Uuid::now_v7().to_string())
        .details(TenantDetails::new(
            name.into(),
            slug.to_owned().try_into()?,
        )?)
        .creator_person_id(creator)
        .build())
}
