use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, IntoTableRef, JoinType, LockBehavior, LockType, Order, Query,
    SelectStatement, UnionType,
};
use sea_orm::sea_query::{Func, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{SearchNameRepository, reader_spaces_within};
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::stored::stored_id;
use crate::entity::space_goal::{ActiveModel, Column, Entity, Model};
use crate::entity::space_goal_terms as terms;
use crate::entity::space_hold as hold;
use crate::entity::space_person_request as request;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPageQuery<'a> {
    pub spaces: &'a [Uuid],
    pub states: &'a [&'a str],
    pub owner: Option<Uuid>,
    pub pursuers: Option<&'a [Uuid]>,
    pub health: Option<&'a str>,
    pub standing: bool,
    /// Only goals waiting for their owner's confirmation.
    pub waiting: bool,
    pub deadline: bool,
    pub after: Option<(String, i64, Uuid)>,
    pub limit: u64,
    pub finished_since: DateTimeWithTimeZone,
}

impl<C: ConnectionTrait> GoalRepository<'_, C> {
    pub async fn agent_records(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<(Uuid, Uuid, DateTimeWithTimeZone)>, DbErr> {
        let at = Alias::new("at");
        let [mut union, rest @ ..] = record_sources(tenant, goals, through);
        for source in rest {
            union.union(UnionType::All, source);
        }
        let query = Query::select()
            .columns([Alias::new("goal_id"), Alias::new("agent_id")])
            .expr(Expr::col(at).max())
            .from_subquery(union, Alias::new("records"))
            .group_by_col(Alias::new("goal_id"))
            .group_by_col(Alias::new("agent_id"))
            .to_owned();
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| {
                Ok((
                    row.try_get_by_index(0)?,
                    row.try_get_by_index(1)?,
                    row.try_get_by_index(2)?,
                ))
            })
            .collect()
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        let row = row.insert(self.connection).await?;
        SearchNameRepository(self.connection).insert(&row).await?;
        Ok(row)
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        let row = row.update(self.connection).await?;
        SearchNameRepository(self.connection).rename(&row).await?;
        Ok(row)
    }

    /// Applies the same changes to several goals and raises each revision by one.
    pub async fn update_revisions(&self, ids: &[Uuid], changes: ActiveModel) -> Result<(), DbErr> {
        Entity::update_many()
            .set(changes)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .col_expr(Column::Revision, Expr::col(Column::Revision).add(1))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn lock_in_space(
        &self,
        space: Uuid,
        reference: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_in_space_with(space, reference, LockType::NoKeyUpdate)
            .await
    }

    pub async fn share_in_space(
        &self,
        space: Uuid,
        reference: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_in_space_with(space, reference, LockType::Share)
            .await
    }

    async fn lock_in_space_with(
        &self,
        space: Uuid,
        reference: &str,
        lock: LockType,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) =
            ItemRef::parse(KeyKind::Goal, reference).condition(Column::Number, Column::Id)
        else {
            return Ok(None);
        };
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(condition);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(lock);
        }
        query.one(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn lock_by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn try_lock(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked);
        }
        query.one(self.connection).await
    }

    pub async fn try_lock_by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let ids = super::unique_uuids(ids);
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked);
        }
        query.all(self.connection).await
    }

    pub async fn health_candidates(
        &self,
        now: DateTimeWithTimeZone,
        after: Option<(DateTimeWithTimeZone, Uuid)>,
    ) -> Result<Vec<Model>, DbErr> {
        let held = Query::select()
            .expr(Expr::val(1))
            .from(hold::Entity)
            .and_where(
                Expr::col((hold::Entity, hold::Column::TenantId))
                    .equals((Entity, Column::TenantId)),
            )
            .and_where(hold::Column::SpaceId.is_null().or(
                Expr::col((hold::Entity, hold::Column::SpaceId)).equals((Entity, Column::SpaceId)),
            ))
            .and_where(hold::Column::EndedAt.is_null())
            .to_owned();
        let mut query = Entity::find()
            .filter(Column::State.is_in(["active", "achieved", "dropped"]))
            .filter(Column::HealthDueAt.lte(now))
            .filter(Column::TenantId.in_subquery(super::tenant::live_tenant_ids()))
            .filter(Column::SpaceId.in_subquery(super::space::active_space_ids()))
            .filter(Expr::exists(held).not());
        if let Some((at, id)) = after {
            query = query.filter(
                Column::HealthDueAt
                    .gt(at)
                    .or(Column::HealthDueAt.eq(at).and(Column::Id.gt(id))),
            );
        }
        query
            .order_by_asc(Column::HealthDueAt)
            .order_by_asc(Column::Id)
            .limit(2)
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Id.eq(stored_id(id)))
            .one(self.connection)
            .await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn by_space_and_number(
        &self,
        space: Uuid,
        reference: &str,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) =
            ItemRef::parse(KeyKind::Goal, reference).condition(Column::Number, Column::Id)
        else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(condition)
            .one(self.connection)
            .await
    }

    pub async fn any_in_space(&self, space: Uuid) -> Result<bool, DbErr> {
        let goal = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::SpaceId.eq(space))
            .limit(1)
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?;
        Ok(goal.is_some())
    }

    pub async fn namespace_spaces(&self, tenant: Uuid, person: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::SpaceId)
            .distinct()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::OwnerPersonId.eq(person))
            .filter(Column::SpaceId.in_subquery(reader_spaces_within(person, self.token_space)))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Unlocked, for a caller that locks these goals with others in one pass.
    pub async fn owned_ids_in_spaces(
        &self,
        spaces: &[Uuid],
        people: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::OwnerPersonId.is_in(people.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn active_in_space(&self, space: Uuid) -> Result<Vec<(Uuid, i64, String)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Number, Column::Title])
            .filter(Column::SpaceId.eq(space))
            .filter(Column::State.eq("active"))
            .order_by_asc(Column::Number)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn owned_in_spaces(
        &self,
        spaces: &[Uuid],
        people: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = self.owned_in_spaces_query(spaces, people);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn owned_in_spaces_read(
        &self,
        spaces: &[Uuid],
        people: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        self.owned_in_spaces_query(spaces, people)
            .all(self.connection)
            .await
    }

    fn owned_in_spaces_query(&self, spaces: &[Uuid], people: &[Uuid]) -> Select<Entity> {
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::OwnerPersonId.is_in(people.iter().copied()))
            .order_by_asc(Column::Id)
    }

    pub async fn pass_owner(
        &self,
        ids: &[Uuid],
        (to, from): (Uuid, Uuid),
        cause: &str,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .col_expr(Column::OwnerPersonId, Expr::value(to))
            .col_expr(Column::PassedFromPersonId, Expr::value(from))
            .col_expr(Column::PassedCause, Expr::value(cause))
            .col_expr(Column::PassedAt, Expr::value(at))
            .col_expr(Column::UpdatedAt, Expr::value(at))
            .col_expr(Column::Revision, Expr::col(Column::Revision).add(1))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn page(&self, input: GoalPageQuery<'_>) -> Result<Vec<Model>, DbErr> {
        let sort = if input.deadline {
            deadline_order()
        } else {
            health_rank()
        };
        let number = Expr::col((Entity, Column::Number));
        let id = Expr::col((Entity, Column::Id));
        let mut query = people_query(input.owner, input.pursuers)
            .filter(Column::SpaceId.is_in(input.spaces.iter().copied()))
            .filter(Column::State.is_in(input.states.iter().copied()))
            .filter(
                Column::State
                    .is_not_in(["achieved", "dropped"])
                    .or(Column::FinishedAt.gte(input.finished_since)),
            );
        if let Some(health) = input.health {
            query = query.filter(health_filter(health));
        }
        if input.standing {
            query = query.filter(Column::Kind.eq("standing"));
        }
        if input.waiting {
            query = query.filter(waiting_confirmation());
        }
        if let Some((value, after_number, after_id)) = input.after {
            let value = if input.deadline {
                Expr::val(value)
            } else {
                Expr::val(
                    value
                        .parse::<i32>()
                        .map_err(|e| DbErr::Custom(e.to_string()))?,
                )
            };
            query = query.filter(
                Condition::any()
                    .add(sort.clone().gt(value.clone()))
                    .add(
                        sort.clone()
                            .eq(value.clone())
                            .and(number.clone().gt(after_number)),
                    )
                    .add(
                        sort.clone()
                            .eq(value)
                            .and(number.eq(after_number))
                            .and(id.gt(after_id)),
                    ),
            );
        }
        query
            .order_by(sort, Order::Asc)
            .order_by_asc(Column::Number)
            .order_by_asc(Column::Id)
            .limit(input.limit)
            .all(self.connection)
            .await
    }
}

/// The open Achievement request of the goal in the outer query.
fn waiting_confirmation() -> Expr {
    Expr::exists(open_achievement()).or(Column::ConfirmationState.eq("waiting"))
}

fn open_achievement() -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::GoalId)).equals((Entity, Column::Id)),
        )
        .and_where(Expr::col((request::Entity, request::Column::Kind)).is_in([
            "achievement",
            "goal_proposal",
            "blocked_goal",
            "ownership",
            "goal_change",
        ]))
        .and_where(Expr::col((request::Entity, request::Column::Status)).eq("pending"))
        .to_owned()
}

fn people_query(owner: Option<Uuid>, pursuers: Option<&[Uuid]>) -> sea_orm::Select<Entity> {
    let mut query = page_query();
    if let Some(owner) = owner {
        query = query.filter(Column::OwnerPersonId.eq(owner));
    }
    if let Some(agents) = pursuers {
        query = query.filter(Column::Id.in_subquery(super::goal_pursuit::current_goals(agents)));
    }
    query
}

pub(crate) const GOAL_RANKS: [(&str, i32); 5] = [
    ("off_track", 0),
    ("blocked_goal", 1),
    ("at_risk", 2),
    ("update_missing", 3),
    ("proposed", 5),
];
pub(crate) const NO_HEALTH_RANK: i32 = 4;
pub(crate) const FINISHED_RANK: i32 = 6;

pub(crate) fn goal_rank(state: &str, health: Option<&str>) -> i32 {
    if state == "proposed" {
        return 5;
    }
    if matches!(state, "achieved" | "dropped") {
        return FINISHED_RANK;
    }
    GOAL_RANKS
        .iter()
        .find(|(value, _)| Some(*value) == health)
        .map_or(NO_HEALTH_RANK, |(_, rank)| *rank)
}

fn health_rank() -> Expr {
    let mut case = Expr::case(
        Expr::col((Entity, Column::State)).is_in(["achieved", "dropped"]),
        FINISHED_RANK,
    );
    case = case.case(Expr::col((Entity, Column::State)).eq("proposed"), 5);
    for (value, rank) in GOAL_RANKS {
        case = case.case(Expr::col((Entity, Column::Health)).eq(value), rank);
    }
    case.finally(NO_HEALTH_RANK).into()
}

fn page_query() -> sea_orm::Select<Entity> {
    let mut query = Entity::find();
    QuerySelect::query(&mut query).join(
        JoinType::InnerJoin,
        terms::Entity,
        Expr::col((terms::Entity, terms::Column::GoalId))
            .eq(Expr::col((Entity, Column::Id)))
            .and(
                Expr::col((terms::Entity, terms::Column::Version))
                    .eq(Expr::col((Entity, Column::TermsVersion))),
            ),
    );
    query
}

fn health_filter(health: &str) -> Expr {
    if health == "proposed" {
        Column::State.eq("proposed")
    } else {
        Column::Health.eq(health)
    }
}

fn record_source<C: ColumnTrait>(
    table: impl IntoTableRef,
    (goal, agent, time, tenant): (C, C, C, C),
    (tenant_id, goals): (Uuid, &[Uuid]),
    through: Option<DateTimeWithTimeZone>,
) -> SelectStatement {
    let mut query = Query::select();
    query
        .columns([goal, agent])
        .expr_as(Expr::col(time).max(), Alias::new("at"))
        .from(table)
        .and_where(tenant.eq(tenant_id))
        .and_where(goal.is_in(goals.iter().copied()))
        .and_where(agent.is_not_null())
        .group_by_col(goal)
        .group_by_col(agent);
    if let Some(at) = through {
        query.and_where(time.lte(at));
    }
    query
}

fn record_sources(
    tenant: Uuid,
    goals: &[Uuid],
    through: Option<DateTimeWithTimeZone>,
) -> [SelectStatement; 11] {
    use crate::entity::{
        space_goal_finding as finding, space_goal_plan as plan, space_goal_round as round,
        space_goal_spend_report as spend, space_goal_update as update,
    };
    let scope = (tenant, goals);
    use finding::Column as F;
    use plan::Column as P;
    use round::Column as R;
    use spend::Column as S;
    use update::Column as U;
    let [
        checkpoints,
        requests,
        results,
        registrations,
        files,
        children,
    ] = task_record_sources(scope, through);
    [
        record_source(
            round::Entity,
            (R::GoalId, R::AgentId, R::CreatedAt, R::TenantId),
            scope,
            through,
        ),
        record_source(
            plan::Entity,
            (P::GoalId, P::AgentId, P::CreatedAt, P::TenantId),
            scope,
            through,
        ),
        record_source(
            finding::Entity,
            (F::GoalId, F::AgentId, F::CreatedAt, F::TenantId),
            scope,
            through,
        ),
        record_source(
            update::Entity,
            (U::GoalId, U::AgentId, U::CreatedAt, U::TenantId),
            scope,
            through,
        ),
        record_source(
            spend::Entity,
            (S::GoalId, S::AgentId, S::CreatedAt, S::TenantId),
            scope,
            through,
        ),
        checkpoints,
        requests,
        results,
        registrations,
        files,
        children,
    ]
}

fn deadline_order() -> SimpleExpr {
    Func::coalesce([
        Expr::col((terms::Entity, terms::Column::Deadline)),
        Expr::val("9999-12-31"),
    ])
    .into()
}

fn task_record_sources(
    scope: (Uuid, &[Uuid]),
    through: Option<DateTimeWithTimeZone>,
) -> [SelectStatement; 6] {
    use crate::entity::{
        space_agent_file_version as file, space_checkpoint as checkpoint,
        space_person_request as request, space_task as task, space_task_result as result,
    };
    use checkpoint::Column as C;
    use file::Column as F;
    use request::Column as Q;
    use result::Column as R;
    use task::Column as T;
    [
        task_record_source(
            checkpoint::Entity,
            (C::TaskId, C::AgentId, C::CreatedAt, C::TenantId),
            scope,
            through,
        ),
        task_record_source(
            request::Entity,
            (
                Q::FromTaskId,
                Q::RequesterAgentId,
                Q::CreatedAt,
                Q::TenantId,
            ),
            scope,
            through,
        ),
        task_record_source(
            result::Entity,
            (R::TaskId, R::AgentId, R::CreatedAt, R::TenantId),
            scope,
            through,
        ),
        task_record_source(
            file::Entity,
            (F::TaskId, F::AgentId, F::CreatedAt, F::TenantId),
            scope,
            through,
        ),
        task_record_source(
            file::Entity,
            (F::TaskId, F::AgentId, F::CompletedAt, F::TenantId),
            scope,
            through,
        ),
        record_source(
            task::Entity,
            (T::GoalId, T::PlannerAgentId, T::CreatedAt, T::TenantId),
            scope,
            through,
        ),
    ]
}

fn task_record_source<C: ColumnTrait>(
    table: impl IntoTableRef,
    (task_id, agent, time, tenant): (C, C, C, C),
    (tenant_id, goals): (Uuid, &[Uuid]),
    through: Option<DateTimeWithTimeZone>,
) -> SelectStatement {
    use crate::entity::space_task as task;
    use task::Column as T;
    let mut query = Query::select();
    query
        .column((task::Entity, T::GoalId))
        .column(agent.as_column_ref())
        .expr_as(Expr::col(time.as_column_ref()).max(), Alias::new("at"))
        .from(task::Entity)
        .join(
            JoinType::InnerJoin,
            table,
            Expr::col(task_id.as_column_ref())
                .equals((task::Entity, T::Id))
                .and(Expr::col(tenant.as_column_ref()).eq(tenant_id)),
        )
        .and_where(Expr::col((task::Entity, T::TenantId)).eq(tenant_id))
        .and_where(Expr::col((task::Entity, T::GoalId)).is_in(goals.iter().copied()))
        .and_where(Expr::col(agent.as_column_ref()).is_not_null())
        .and_where(Expr::col(time.as_column_ref()).is_not_null())
        .group_by_col((task::Entity, T::GoalId))
        .group_by_col(agent.as_column_ref());
    if let Some(at) = through {
        query.and_where(Expr::col(time.as_column_ref()).lte(at));
    }
    query
}
