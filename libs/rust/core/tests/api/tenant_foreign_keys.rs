use std::fmt::Debug;

use chrono::Utc;
use lorebay_core::{
    GoalHealthValue, NewGoalUpdate, PursuitTarget, get_goal, pursue_goal, read_space, set_goal,
};
use sea_orm::sea_query::{Expr, ExprTrait, IntoColumnRef, IntoTableRef, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, SqlErr, StatementBuilder};
use serde_json::json;
use uuid::Uuid;

use super::goals;
use super::helpers::{Fixture, SPACE, uid, with_postgres, with_sqlite};
use super::isolation::other_tenant;

#[derive(DeriveIden)]
enum AgentArrival {
    Acknowledged,
    AgentId,
    CreatedAt,
    Id,
    Kind,
    Route,
    Seq,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum Member {
    AccountId,
    ContextRevision,
    CreatedAt,
    Id,
    OwnRole,
    Role,
    SpaceId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceGoalPeriod {
    Id,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPursuit {
    Id,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalUpdate {
    AgentId,
    Answer,
    CreatedAt,
    Done,
    GoalId,
    Headline,
    Health,
    Id,
    PeriodId,
    PursuitId,
    SpaceId,
    SponsorPersonId,
    Table,
    TenantId,
    Verified,
}

#[tokio::test]
async fn tenant_keys_refuse_cross_tenant_links() {
    with_sqlite(async |fixture, _| verify_tenant_keys(fixture).await).await;
    with_postgres(verify_tenant_keys).await;
}

async fn verify_tenant_keys(fixture: &Fixture) {
    let (state_a, _) = goals::updates::setup(fixture, "daily").await;
    let update_a = goals::updates::send(
        &state_a,
        &fixture.agent,
        NewGoalUpdate {
            headline: Some("Update A".into()),
            health: Some(GoalHealthValue::OnTrack),
            ..NewGoalUpdate::default()
        },
    )
    .await
    .unwrap();

    let other = seed_other_tenant_goal(fixture, &state_a).await;

    let tenant_a = uid(&fixture.person.tenant_id);
    let tenant_b = uid(&other.tenant_id);
    let space_a = uid(&read_space(&state_a, &fixture.person, SPACE)
        .await
        .unwrap()
        .id);
    let goal_a = get_goal(&state_a, &fixture.person, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal
        .id;
    let person_a = uid(&fixture.person.person_id);
    let person_b = uid(&other.person_id);
    let agent_a = uid(fixture.agent.agent().unwrap());
    let pursuit_a = tenant_row_id(
        SpaceGoalPursuit::Table,
        SpaceGoalPursuit::Id,
        SpaceGoalPursuit::TenantId,
        tenant_a,
    );
    let period_b = tenant_row_id(
        SpaceGoalPeriod::Table,
        SpaceGoalPeriod::Id,
        SpaceGoalPeriod::TenantId,
        tenant_b,
    );

    verify_goal_update_period_probes(
        fixture,
        (tenant_a, space_a, goal_a, agent_a, person_a),
        pursuit_a,
        period_b,
        update_a.id,
    )
    .await;
    verify_member_probe(fixture, tenant_a, space_a, person_b).await;
    verify_arrival_probe(fixture).await;
}

async fn seed_other_tenant_goal(
    fixture: &Fixture,
    state: &lorebay_core::LibraryState,
) -> lorebay_core::Caller {
    let other = other_tenant(fixture).await;
    let other_agent = fixture.agent_named(&other, "Other Scout").await;
    let mut goal_b = goals::input();
    goal_b.cadence = Some("daily".into());
    state
        .run_write(async |w| set_goal(w, &other, SPACE, goal_b).await)
        .await
        .unwrap();
    state
        .run_write(async |w| {
            pursue_goal(
                w,
                &other_agent,
                PursuitTarget {
                    path_space: Some(SPACE),
                    goal_id: "G-1",
                },
            )
            .await
        })
        .await
        .unwrap();
    goals::updates::send(
        state,
        &other_agent,
        NewGoalUpdate {
            headline: Some("Update B".into()),
            health: Some(GoalHealthValue::OnTrack),
            ..NewGoalUpdate::default()
        },
    )
    .await
    .unwrap();
    other
}

async fn verify_goal_update_period_probes(
    fixture: &Fixture,
    (tenant_a, space_a, goal_a, agent_a, person_a): (Uuid, Uuid, Uuid, Uuid, Uuid),
    pursuit_a: SimpleExpr,
    period_b: SimpleExpr,
    update_a_id: Uuid,
) {
    let now = Utc::now().fixed_offset();
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceGoalUpdate::Table)
            .columns([
                SpaceGoalUpdate::Id,
                SpaceGoalUpdate::TenantId,
                SpaceGoalUpdate::SpaceId,
                SpaceGoalUpdate::GoalId,
                SpaceGoalUpdate::PursuitId,
                SpaceGoalUpdate::AgentId,
                SpaceGoalUpdate::SponsorPersonId,
                SpaceGoalUpdate::PeriodId,
                SpaceGoalUpdate::Headline,
                SpaceGoalUpdate::Health,
                SpaceGoalUpdate::Verified,
                SpaceGoalUpdate::Done,
                SpaceGoalUpdate::Answer,
                SpaceGoalUpdate::CreatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                tenant_a.into(),
                space_a.into(),
                goal_a.into(),
                pursuit_a,
                agent_a.into(),
                person_a.into(),
                period_b.clone(),
                "Cross-tenant period".into(),
                "on_track".into(),
                json!([]).into(),
                false.into(),
                json!({}).into(),
                now.into(),
            ]),
        "space_goal_update cross-tenant period_id insert",
    )
    .await;

    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceGoalUpdate::Table)
            .value(SpaceGoalUpdate::PeriodId, period_b)
            .and_where(Expr::col(SpaceGoalUpdate::Id).eq(update_a_id)),
        "space_goal_update cross-tenant period_id update",
    )
    .await;

    exec_fk_error(
        fixture,
        Query::delete()
            .from_table(SpaceGoalPeriod::Table)
            .and_where(Expr::col(SpaceGoalPeriod::TenantId).eq(tenant_a)),
        "space_goal_period raw delete refused by ON DELETE NO ACTION",
    )
    .await;
}

async fn verify_member_probe(fixture: &Fixture, tenant_a: Uuid, space_a: Uuid, person_b: Uuid) {
    let now = Utc::now().fixed_offset();
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(Member::Table)
            .columns([
                Member::Id,
                Member::TenantId,
                Member::SpaceId,
                Member::AccountId,
                Member::State,
                Member::Role,
                Member::OwnRole,
                Member::ContextRevision,
                Member::CreatedAt,
                Member::UpdatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                tenant_a.into(),
                space_a.into(),
                person_b.into(),
                "active".into(),
                "viewer".into(),
                "viewer".into(),
                Uuid::now_v7().into(),
                now.into(),
                now.into(),
            ]),
        "member cross-tenant person insert",
    )
    .await;
}

async fn verify_arrival_probe(fixture: &Fixture) {
    let now = Utc::now().fixed_offset();
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(AgentArrival::Table)
            .columns([
                AgentArrival::Id,
                AgentArrival::TenantId,
                AgentArrival::Seq,
                AgentArrival::AgentId,
                AgentArrival::Kind,
                AgentArrival::Route,
                AgentArrival::Acknowledged,
                AgentArrival::CreatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                Uuid::now_v7().into(),
                9007_i64.into(),
                Uuid::now_v7().into(),
                "answer".into(),
                "agent".into(),
                false.into(),
                now.into(),
            ]),
        "arrival insert nonexistent tenant_id",
    )
    .await;
}

fn tenant_row_id<T, C1, C2>(table: T, id_col: C1, tenant_col: C2, tenant_id: Uuid) -> SimpleExpr
where
    T: IntoTableRef,
    C1: IntoColumnRef,
    C2: IntoColumnRef,
{
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(id_col)
                .from(table)
                .and_where(Expr::col(tenant_col).eq(tenant_id))
                .to_owned()
                .into(),
        ),
    )
}

async fn exec_fk_error<S: StatementBuilder>(fixture: &Fixture, statement: &S, label: &str) {
    assert_fk_error(fixture.database.execute(statement).await, label);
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
