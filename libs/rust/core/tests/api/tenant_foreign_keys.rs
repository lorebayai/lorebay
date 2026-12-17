use std::env;
use std::fmt::Debug;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::read_space;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, SqlErr};
use uuid::Uuid;

use super::helpers::{Fixture, SPACE, with_postgres, with_sqlite};
use super::isolation::other_tenant;

#[derive(DeriveIden)]
enum AgentDepartureNotice {
    ActorName,
    AgentId,
    AgentName,
    Cause,
    OccurredAt,
    SpaceId,
    SpaceName,
    SponsorName,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum Space {
    About,
    AgentOk,
    AgentRole,
    CreatedAt,
    Id,
    JoinCode,
    Name,
    NextAgentFileNumber,
    NextKnowledgeNumber,
    NextPersonRequestNumber,
    NextTaskNumber,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceSlug {
    CreatedAt,
    RetainedAt,
    Slug,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

struct Tenants {
    now: DateTime<FixedOffset>,
    space_a: Uuid,
    space_b: Uuid,
    tenant_a: Uuid,
    tenant_b: Uuid,
}

#[tokio::test]
async fn space_composite_foreign_keys_refuse_cross_tenant_links() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| verify_composite_foreign_keys(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(verify_composite_foreign_keys).await;
    }
}

async fn verify_composite_foreign_keys(fixture: &Fixture) {
    fixture.space().await;
    let other = other_tenant(fixture).await;
    let space_a = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap()
        .id;
    let space_b = read_space(&fixture.state, &other, SPACE).await.unwrap().id;
    let ctx = Tenants {
        now: Utc::now().fixed_offset(),
        space_a: space_a.parse().unwrap(),
        space_b: space_b.parse().unwrap(),
        tenant_a: fixture.person.tenant_id.parse().unwrap(),
        tenant_b: other.tenant_id.parse().unwrap(),
    };

    verify_space_tenant_fk(fixture, &ctx).await;
    verify_space_slug(fixture, &ctx).await;
    verify_agent_departure_notice(fixture, &ctx).await;
}

async fn verify_space_tenant_fk(fixture: &Fixture, ctx: &Tenants) {
    let missing = Uuid::now_v7();
    let result = fixture
        .database
        .execute(
            Query::insert()
                .into_table(Space::Table)
                .columns([
                    Space::Id,
                    Space::TenantId,
                    Space::Name,
                    Space::About,
                    Space::JoinCode,
                    Space::AgentOk,
                    Space::AgentRole,
                    Space::NextTaskNumber,
                    Space::NextKnowledgeNumber,
                    Space::NextAgentFileNumber,
                    Space::NextPersonRequestNumber,
                    Space::CreatedAt,
                    Space::UpdatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    missing.into(),
                    "Orphan".into(),
                    Option::<String>::None.into(),
                    "join-code".into(),
                    true.into(),
                    "contributor".into(),
                    1_i64.into(),
                    1_i64.into(),
                    1_i64.into(),
                    1_i64.into(),
                    ctx.now.into(),
                    ctx.now.into(),
                ]),
        )
        .await;
    assert_fk_error(result, "space nonexistent tenant insert");
}

async fn verify_space_slug(fixture: &Fixture, ctx: &Tenants) {
    assert_fk_error(
        insert_space_slug(fixture, ctx.tenant_a, "cross-slug", ctx.space_b, ctx.now).await,
        "space_slug cross-tenant space_id insert",
    );
    insert_space_slug(fixture, ctx.tenant_a, "valid-slug", ctx.space_a, ctx.now)
        .await
        .unwrap();
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(SpaceSlug::Table)
                    .value(SpaceSlug::SpaceId, ctx.space_b)
                    .and_where(Expr::col(SpaceSlug::TenantId).eq(ctx.tenant_a))
                    .and_where(Expr::col(SpaceSlug::Slug).eq("valid-slug")),
            )
            .await,
        "space_slug cross-tenant space_id update",
    );
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(SpaceSlug::Table)
                    .value(SpaceSlug::TenantId, ctx.tenant_b)
                    .and_where(Expr::col(SpaceSlug::TenantId).eq(ctx.tenant_a))
                    .and_where(Expr::col(SpaceSlug::Slug).eq("valid-slug")),
            )
            .await,
        "space_slug cross-tenant tenant_id update",
    );
}

async fn verify_agent_departure_notice(fixture: &Fixture, ctx: &Tenants) {
    let cross_agent = Uuid::now_v7();
    assert_fk_error(
        insert_departure_notice(fixture, cross_agent, ctx.tenant_a, ctx.space_b, ctx.now).await,
        "agent_departure_notice cross-tenant space_id insert",
    );
    let valid_agent = Uuid::now_v7();
    insert_departure_notice(fixture, valid_agent, ctx.tenant_a, ctx.space_a, ctx.now)
        .await
        .unwrap();
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(AgentDepartureNotice::Table)
                    .value(AgentDepartureNotice::SpaceId, ctx.space_b)
                    .and_where(Expr::col(AgentDepartureNotice::AgentId).eq(valid_agent)),
            )
            .await,
        "agent_departure_notice cross-tenant space_id update",
    );
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(AgentDepartureNotice::Table)
                    .value(AgentDepartureNotice::TenantId, ctx.tenant_b)
                    .and_where(Expr::col(AgentDepartureNotice::AgentId).eq(valid_agent)),
            )
            .await,
        "agent_departure_notice cross-tenant tenant_id update",
    );
}

async fn insert_space_slug(
    fixture: &Fixture,
    tenant_id: Uuid,
    slug: &str,
    space_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<sea_orm::ExecResult, DbErr> {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceSlug::Table)
                .columns([
                    SpaceSlug::TenantId,
                    SpaceSlug::Slug,
                    SpaceSlug::SpaceId,
                    SpaceSlug::RetainedAt,
                    SpaceSlug::CreatedAt,
                    SpaceSlug::UpdatedAt,
                ])
                .values_panic([
                    tenant_id.into(),
                    slug.into(),
                    space_id.into(),
                    Option::<DateTime<FixedOffset>>::None.into(),
                    now.into(),
                    now.into(),
                ]),
        )
        .await
}

async fn insert_departure_notice(
    fixture: &Fixture,
    agent_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<sea_orm::ExecResult, DbErr> {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(AgentDepartureNotice::Table)
                .columns([
                    AgentDepartureNotice::AgentId,
                    AgentDepartureNotice::TenantId,
                    AgentDepartureNotice::SpaceId,
                    AgentDepartureNotice::SpaceName,
                    AgentDepartureNotice::AgentName,
                    AgentDepartureNotice::SponsorName,
                    AgentDepartureNotice::Cause,
                    AgentDepartureNotice::ActorName,
                    AgentDepartureNotice::OccurredAt,
                ])
                .values_panic([
                    agent_id.into(),
                    tenant_id.into(),
                    space_id.into(),
                    "Team".into(),
                    "Scout".into(),
                    "Alice".into(),
                    "agent_removed".into(),
                    Option::<String>::None.into(),
                    now.into(),
                ]),
        )
        .await
}

fn assert_fk_error<T: Debug>(result: Result<T, DbErr>, label: &str) {
    assert!(
        matches!(
            &result,
            Err(error) if matches!(
                error.sql_err(),
                Some(SqlErr::ForeignKeyConstraintViolation(_))
            )
        ),
        "{label}: expected foreign key violation, got {result:?}"
    );
}
