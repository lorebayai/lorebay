use crate::entity::{
    space_goal_finding as finding, space_goal_plan as plan, space_goal_pursuit as pursuit,
    space_goal_round as round, space_goal_spend_report as spend, space_goal_terms as terms,
    space_goal_update as update,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{SelectStatement, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, DynIden, EntityTrait, QueryFilter,
    QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, unique_uuids};
use crate::entity::space_goal_period::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPeriodRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPeriodRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }
    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }
    pub async fn update_many(&self, ids: &[Uuid], changes: ActiveModel) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .set(changes)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
    pub async fn for_goals(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(ids.iter().copied()))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn for_goals_in_tenant(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::GoalId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::GoalId)
                    .order_by_asc(Column::Number)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}

impl<C: ConnectionTrait> GoalPeriodRepository<'_, C> {
    pub async fn due_for_agent(
        &self,
        tenant: Uuid,
        person: Uuid,
        agent: Uuid,
    ) -> Result<Vec<(Uuid, i64, DateTimeWithTimeZone, String)>, DbErr> {
        use crate::entity::{
            space_goal as goal, space_goal_period::Relation, space_goal_pursuit as pursuit,
        };
        use sea_orm::sea_query::{Alias, Expr, ExprTrait, IntoIden, Query};
        use sea_orm::{JoinType, QuerySelect, RelationTrait};
        let earlier = Alias::new("earlier_period");
        let open = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, earlier.clone())
            .and_where(
                Expr::col((earlier.clone(), Column::GoalId)).equals((Entity, Column::GoalId)),
            )
            .and_where(needs_update(earlier.clone().into_iden()))
            .and_where(Expr::col((earlier, Column::Number)).lt(Expr::col((Entity, Column::Number))))
            .to_owned();
        Entity::find()
            .select_only()
            .column(goal::Column::Id)
            .column(goal::Column::Number)
            .column(Column::DueAt)
            .column(Column::Zone)
            .join(JoinType::InnerJoin, Relation::SpaceGoal.def())
            .join_rev(JoinType::InnerJoin, pursuit::Relation::SpaceGoal.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(needs_update(Entity.into_iden()))
            .filter(
                Expr::col((Entity, Column::StartsAt))
                    .gte(Expr::col((goal::Entity, goal::Column::ActiveSince))),
            )
            .filter(Expr::exists(open).not())
            .filter(pursuit::Column::AgentId.eq(agent))
            .filter(pursuit::Column::SponsorPersonId.eq(person))
            .filter(pursuit::Column::EndedAt.is_null())
            .filter(goal::Column::State.eq("active"))
            .filter(goal::Column::SpaceId.in_subquery(super::reader_active_spaces(person)))
            .filter(
                goal::Column::SpaceId
                    .in_subquery(super::agent_active_spaces(tenant, person, agent)),
            )
            .order_by_asc(goal::Column::Number)
            .into_tuple()
            .all(self.connection)
            .await
    }
}

fn needs_update(period: DynIden) -> SimpleExpr {
    use crate::entity::{space_goal_pursuit as pursuit, space_goal_update as update};
    use sea_orm::sea_query::{Expr, ExprTrait, Query};
    let posted = Query::select()
        .expr(Expr::val(1))
        .from(update::Entity)
        .and_where(
            Expr::col((update::Entity, update::Column::GoalId))
                .equals((period.clone(), Column::GoalId)),
        )
        .and_where(
            Expr::col((update::Entity, update::Column::CreatedAt))
                .gte(Expr::col((period.clone(), Column::EndedAt))),
        )
        .to_owned();
    Expr::col((period.clone(), Column::Outcome))
        .is_null()
        .or(Expr::col((period.clone(), Column::Outcome))
            .eq("missing")
            .and(
                Expr::col((period, Column::EndedAt))
                    .gte(Expr::col((pursuit::Entity, pursuit::Column::StartedAt))),
            )
            .and(Expr::exists(posted).not()))
}

impl<C: ConnectionTrait> GoalPeriodRepository<'_, C> {
    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if !ids.is_empty() {
            Entity::delete_many()
                .filter(Column::Id.is_in(ids.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn last_close(&self, goals: &[Uuid]) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
        use sea_orm::QuerySelect;
        use sea_orm::sea_query::{Expr, ExprTrait};
        if goals.is_empty() {
            return Ok(None);
        }
        Entity::find()
            .select_only()
            .expr(Expr::col(Column::EndedAt).max())
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::Outcome.is_in(["closed", "missing", "ended"]))
            .into_tuple::<Option<DateTimeWithTimeZone>>()
            .one(self.connection)
            .await
            .map(Option::flatten)
    }

    pub async fn latest_record_time(
        &self,
        tenant: Uuid,
        goal: Uuid,
    ) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
        use sea_orm::sea_query::{Alias, Expr, Func, Query, UnionType};
        let mut times = goal_record_times(tenant, goal);
        let Some(mut union) = times.pop() else {
            return Ok(None);
        };
        for query in times {
            union.union(UnionType::All, query);
        }
        let query = Query::select()
            .expr(Func::max(Expr::col(Alias::new("at"))))
            .from_subquery(union, Alias::new("record_times"))
            .to_owned();
        self.connection
            .query_one(&query)
            .await?
            .map(|r| r.try_get_by_index(0))
            .transpose()
            .map(Option::flatten)
    }
}

fn goal_record_times(tenant: Uuid, goal: Uuid) -> Vec<SelectStatement> {
    let scope = (tenant, goal);
    let mut queries = vec![
        record_time::<round::Entity>(
            scope,
            (
                round::Column::TenantId,
                round::Column::GoalId,
                round::Column::CreatedAt,
            ),
        ),
        record_time::<plan::Entity>(
            scope,
            (
                plan::Column::TenantId,
                plan::Column::GoalId,
                plan::Column::CreatedAt,
            ),
        ),
        record_time::<finding::Entity>(
            scope,
            (
                finding::Column::TenantId,
                finding::Column::GoalId,
                finding::Column::CreatedAt,
            ),
        ),
        record_time::<terms::Entity>(
            scope,
            (
                terms::Column::TenantId,
                terms::Column::GoalId,
                terms::Column::MadeAt,
            ),
        ),
        record_time::<update::Entity>(
            scope,
            (
                update::Column::TenantId,
                update::Column::GoalId,
                update::Column::CreatedAt,
            ),
        ),
        record_time::<spend::Entity>(
            scope,
            (
                spend::Column::TenantId,
                spend::Column::GoalId,
                spend::Column::CreatedAt,
            ),
        ),
    ];
    for time in [pursuit::Column::StartedAt, pursuit::Column::EndedAt] {
        queries.push(record_time::<pursuit::Entity>(
            scope,
            (pursuit::Column::TenantId, pursuit::Column::GoalId, time),
        ));
    }
    queries.extend(task_record_times(tenant, goal));
    queries
}

fn record_time<E: EntityTrait>(
    (tenant, goal): (Uuid, Uuid),
    (tenant_col, goal_col, time): (E::Column, E::Column, E::Column),
) -> SelectStatement {
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    Query::select()
        .expr_as(Expr::col(time).max(), Alias::new("at"))
        .from(E::default())
        .and_where(tenant_col.eq(tenant))
        .and_where(goal_col.eq(goal))
        .to_owned()
}

fn task_record_times(tenant: Uuid, goal: Uuid) -> Vec<SelectStatement> {
    use crate::entity::{
        space_person_request as request, space_task as task, space_task_result as result,
    };
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    let mut queries = Vec::new();
    let tasks = Query::select()
        .column(task::Column::Id)
        .from(task::Entity)
        .and_where(task::Column::TenantId.eq(tenant))
        .and_where(task::Column::GoalId.eq(goal))
        .to_owned();
    for time in [request::Column::CreatedAt, request::Column::DecidedAt] {
        queries.push(
            Query::select()
                .expr_as(Expr::col(time).max(), Alias::new("at"))
                .from(request::Entity)
                .and_where(request::Column::TenantId.eq(tenant))
                .and_where(
                    request::Column::GoalId
                        .eq(goal)
                        .or(request::Column::FromTaskId.in_subquery(tasks.clone())),
                )
                .to_owned(),
        );
    }
    for time in [
        result::Column::CreatedAt,
        result::Column::ReviewChangedAt,
        result::Column::UsedAt,
    ] {
        queries.push(
            Query::select()
                .expr_as(Expr::col(time).max(), Alias::new("at"))
                .from(result::Entity)
                .and_where(result::Column::TenantId.eq(tenant))
                .and_where(result::Column::TaskId.in_subquery(tasks.clone()))
                .to_owned(),
        );
    }
    queries
}
