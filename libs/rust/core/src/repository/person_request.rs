use sea_orm::Select;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_database::cursor_timestamp;
use lorebay_types::{KeysetPosition, SortKey};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Asterisk, CaseStatement, Expr, ExprTrait, Func, IntoColumnRef, LockBehavior, LockType,
    Order, Query, SelectStatement, SimpleExpr, UnionType, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    Iterable, JoinType, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Set, UpdateMany,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::DepartureSpaces;
use super::knowledge::folded_condition;
use super::member::{active_writer_ids, readable_spaces_subquery, reader_spaces_within};
use super::request_hold::{
    PickDeadlines, RequestHoldRepository, effective_request_status, effective_waits_on,
    expired_holds, held_not_me_by, held_not_me_requests, held_void_scope,
};
use super::space::addressable_space;
use super::task_snapshot::not_superseded_not_me;
use crate::StoredReason;
use crate::domain::key::ItemRef;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_person_request::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    event, space_agent_approval, space_hold as hold, space_knowledge as entry,
    space_knowledge_proposal as proposal, space_request_attachment_span as span, space_task,
};
use crate::events::REQUEST_WITHDRAWN;
use crate::search_text::folded_text;

/// Which party's open requests outside any space to read.
#[derive(Clone, Copy, Debug)]
pub(crate) enum OutsideParty {
    Agent(Uuid),
    Person(Uuid),
    WaitsOn(Uuid),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestListRequest<'a> {
    pub space: &'a str,
    pub now: DateTime<Utc>,
    pub status: Option<&'a str>,
    pub keyword: Option<&'a str>,
    pub after: Option<PersonRequestAfter>,
    pub limit: u64,
    pub reopened_gates: &'a BTreeMap<Uuid, Option<Uuid>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestAfter {
    pub created_at: i64,
    pub number: i64,
}

/// An open block and the cadence that bounds its pause in update reminders.
#[derive(sea_orm::FromQueryResult)]
pub(crate) struct OpenGoalBlock {
    pub goal_id: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub cadence: String,
    pub acknowledged_for: Option<DateTimeWithTimeZone>,
}

impl<C: ConnectionTrait> PersonRequestRepository<'_, C> {
    async fn picks(
        &self,
        scope: &sea_orm::Select<Entity>,
        now: DateTime<Utc>,
    ) -> Result<PickDeadlines, DbErr> {
        RequestHoldRepository::builder()
            .connection(self.connection)
            .build()
            .deadlines(scope.clone(), now)
            .await
    }

    async fn picks_with_gates(
        &self,
        scope: &sea_orm::Select<Entity>,
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<PickDeadlines, DbErr> {
        Ok(self
            .picks(scope, now)
            .await?
            .with_reopened_gates(reopened_gates.clone()))
    }

    async fn status(
        &self,
        scope: &sea_orm::Select<Entity>,
        now: DateTime<Utc>,
    ) -> Result<SimpleExpr, DbErr> {
        let picks = self.picks(scope, now).await?;
        Ok(effective_request_status(now, &picks))
    }

    async fn status_with_gates(
        &self,
        scope: &sea_orm::Select<Entity>,
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<SimpleExpr, DbErr> {
        let picks = self.picks_with_gates(scope, now, reopened_gates).await?;
        Ok(effective_request_status(now, &picks))
    }

    pub async fn effective_holding(
        &self,
        task_ids: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = self.holding_query(task_ids);
        let status = self.status_with_gates(&query, now, reopened_gates).await?;
        query
            .filter(status.eq("pending"))
            .all(self.connection)
            .await
    }

    pub async fn effective_holding_parties(
        &self,
        task_ids: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = self.holding_query(task_ids);
        let picks = self.picks_with_gates(&query, now, reopened_gates).await?;
        let recipient = effective_waits_on(now, &picks);
        query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .filter(Column::RequesterAgentId.is_not_null())
            .filter(Expr::expr(recipient.clone()).is_not_null())
            .select_only()
            .column(Column::FromTaskId)
            .column(Column::RequesterAgentId)
            .expr_as(recipient, "waits_on")
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn effective_open_for_tasks(
        &self,
        task_ids: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = Entity::find()
            .filter(Column::FromTaskId.is_in(task_ids.iter().copied().collect::<BTreeSet<_>>()))
            .filter(Column::Kind.is_in(["question", "approval"]))
            .filter(held_void_scope())
            .order_by_desc(Column::Blocking)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id);
        let status = self.status_with_gates(&query, now, reopened_gates).await?;
        query
            .filter(status.eq("pending"))
            .all(self.connection)
            .await
    }

    pub async fn effective_open_for_tasks_with_waits_on(
        &self,
        task_ids: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = Entity::find()
            .join(
                JoinType::InnerJoin,
                Entity::belongs_to(space_task::Entity)
                    .from(Column::FromTaskId)
                    .to(space_task::Column::Id)
                    .into(),
            )
            .filter(Column::FromTaskId.is_in(task_ids.iter().copied().collect::<BTreeSet<_>>()))
            .filter(Column::Kind.is_in(["question", "approval"]))
            .filter(held_void_scope())
            .filter(not_superseded_not_me())
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id);
        let picks = self.picks_with_gates(&query, now, reopened_gates).await?;
        let waits_on = effective_waits_on(now, &picks);
        query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .select_only()
            .columns(Column::iter().filter(|c| !matches!(c, Column::WaitsOn)))
            .expr_as(waits_on, Column::WaitsOn)
            .all(self.connection)
            .await
    }

    pub async fn open_blocks(
        &self,
        goals: &[Uuid],
        now: DateTime<Utc>,
    ) -> Result<Vec<OpenGoalBlock>, DbErr> {
        use crate::entity::{space_goal as goal, space_goal_terms as terms};
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let query = Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::Kind.eq("blocked_goal"));
        let status = self.status(&query, now).await?;
        query
            .filter(status.eq("pending"))
            .join(
                sea_orm::JoinType::InnerJoin,
                Entity::belongs_to(goal::Entity)
                    .from(Column::GoalId)
                    .to(goal::Column::Id)
                    .into(),
            )
            .join(
                sea_orm::JoinType::InnerJoin,
                Entity::belongs_to(terms::Entity)
                    .from(Column::GoalId)
                    .to(terms::Column::GoalId)
                    .on_condition(|_, _| {
                        Expr::col((terms::Entity, terms::Column::Version))
                            .equals((goal::Entity, goal::Column::TermsVersion))
                            .into()
                    })
                    .into(),
            )
            .select_only()
            .column(Column::GoalId)
            .column(Column::CreatedAt)
            .column(Column::AcknowledgedFor)
            .column_as(terms::Column::Cadence, "cadence")
            .into_model::<OpenGoalBlock>()
            .all(self.connection)
            .await
    }

    pub async fn open_blocks_at(
        &self,
        goals: &[Uuid],
        at: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::Kind.eq("blocked_goal"))
            .filter(Column::CreatedAt.lte(at))
            .filter(Column::DecidedAt.is_null().or(Column::DecidedAt.gt(at)))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn withdrawn_waiter(&self, block: &Model) -> Result<Option<Uuid>, DbErr> {
        let mut query = event::Entity::find()
            .filter(event::Column::TenantId.eq(block.tenant_id))
            .filter(event::Column::Kind.eq(REQUEST_WITHDRAWN.name))
            .filter(event::Column::OccurredAt.gte(block.created_at))
            .order_by_desc(event::Column::Seq);
        if let Some(space) = block.space_id {
            query = query.filter(event::Column::SpaceId.eq(space));
        }
        let target = block.id.to_string();
        for row in query.all(self.connection).await? {
            let record_id = row
                .refs
                .get("record")
                .and_then(|record| record.get("id"))
                .and_then(Value::as_str);
            if record_id == Some(target.as_str()) {
                return Ok(row
                    .metadata
                    .get("waits_on_before")
                    .and_then(Value::as_str)
                    .and_then(|id| Uuid::parse_str(id).ok()));
            }
        }
        Ok(None)
    }

    pub async fn open_for_goals(
        &self,
        goals: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let query = Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(
                Condition::any()
                    .add(Column::FromTaskId.is_null())
                    .add(
                        Condition::all()
                            .add(Column::Kind.eq("approval"))
                            .add(Column::Gate.is_not_null()),
                    )
                    .add(
                        Condition::all()
                            .add(Column::Kind.is_in(["question", "approval"]))
                            .add(Column::Values.is_not_null()),
                    ),
            )
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id);
        let picks = self.picks_with_gates(&query, now, reopened_gates).await?;
        let waits_on = effective_waits_on(now, &picks);
        query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .select_only()
            .columns(Column::iter().filter(|c| !matches!(c, Column::WaitsOn)))
            .expr_as(waits_on, Column::WaitsOn)
            .all(self.connection)
            .await
    }

    pub async fn open_on_goal(
        &self,
        goal: Uuid,
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::FromTaskId.is_null())
            .order_by_asc(Column::Number);
        let status = self.status_with_gates(&query, now, reopened_gates).await?;
        query
            .filter(status.eq("pending"))
            .all(self.connection)
            .await
    }

    pub async fn open_goal_owner_requests(
        &self,
        goal: Uuid,
        now: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Status.eq("pending"))
            .filter(
                Condition::any()
                    .add(
                        Condition::all()
                            .add(Column::Kind.is_in(["achievement", "goal_change"]))
                            .add(Column::FromTaskId.is_null()),
                    )
                    .add(
                        Condition::all()
                            .add(Column::Kind.eq("approval"))
                            .add(Column::Gate.is_not_null()),
                    ),
            )
            .order_by_asc(Column::Number);
        let status = self.status(&query, now).await?;
        query
            .filter(status.eq("pending"))
            .all(self.connection)
            .await
    }

    pub async fn goal_request_history_through(
        &self,
        (tenant, goal): (Uuid, Uuid),
        through: Option<DateTimeWithTimeZone>,
        now: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Kind.is_in(["blocked_goal", "ownership"]))
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)));
        let status = self.status(&query, now).await?;
        query
            .select_only()
            .columns(Column::iter().filter(|c| !matches!(c, Column::Status)))
            .expr_as(status, Column::Status)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn decision_for_goal(
        &self,
        goal: Uuid,
        person: Uuid,
        kinds: &[&str],
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Kind.is_in(kinds.iter().copied()))
            .filter(Column::WaitsOn.eq(person).or(Column::DecidedBy.eq(person)))
            .order_by_desc(Expr::col(Column::Status).eq("pending"))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn waiting_on_goal(
        &self,
        goal: Uuid,
        person: Uuid,
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::FromTaskId.is_null())
            .order_by_asc(Column::Number);
        self.effectively_waiting(query, person, now, reopened_gates)
            .await?
            .all(self.connection)
            .await
    }

    pub async fn open_questions_for_goal(
        &self,
        goal_id: Uuid,
        now: DateTime<Utc>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let task_ids = Query::select()
            .column(space_task::Column::Id)
            .from(space_task::Entity)
            .and_where(space_task::Column::GoalId.eq(goal_id))
            .and_where(space_task::Column::State.is_in(["planned", "working", "waiting"]))
            .to_owned();
        let query = requests_on_goals(task_ids, &[goal_id]).filter(Column::Kind.eq("question"));
        let status = self.status(&query, now).await?;
        query
            .filter(status.eq("pending"))
            .limit(limit)
            .all(self.connection)
            .await
    }
    pub async fn on_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let tasks = goal_task_ids(tenant, goals);
        requests_on_goals(tasks, goals).all(self.connection).await
    }

    pub async fn open_questions_on_goals(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
        now: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        let tasks = goal_task_ids(tenant, goals);
        let query = requests_on_goals(tasks, goals).filter(Column::Kind.eq("question"));
        let status = self.status(&query, now).await?;
        query
            .filter(status.eq("pending"))
            .all(self.connection)
            .await
    }

    pub async fn open_questions_on_goals_at(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
        at: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        let tasks = goal_task_ids(tenant, goals);
        requests_on_goals(tasks, goals)
            .filter(Column::Kind.eq("question"))
            .filter(Column::CreatedAt.lte(at))
            .filter(Column::DecidedAt.is_null().or(Column::DecidedAt.gt(at)))
            .all(self.connection)
            .await
    }

    pub async fn typical_question_waits(
        &self,
        (tenant, spaces): (Uuid, &[Uuid]),
        (since, through): (DateTime<Utc>, Option<DateTime<Utc>>),
        samples: i64,
    ) -> Result<BTreeMap<Uuid, f64>, DbErr> {
        let wait = Alias::new("wait");
        let mut waits =
            resolved_wait_query(self.connection.get_database_backend(), since, wait.clone());
        if let Some(through) = through {
            waits.and_where(Expr::col(Column::DecidedAt).lte(through));
        }
        waits
            .column(Column::SpaceId)
            .and_where(Column::TenantId.eq(tenant))
            .and_where(Column::SpaceId.is_in(spaces.iter().copied()))
            .and_where(Column::Kind.eq("question"))
            .and_where(Column::HostKind.is_null());
        let query = median_wait(waits, samples, Some(Column::SpaceId));
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
            .collect()
    }

    fn holding_query(&self, task_ids: &[Uuid]) -> sea_orm::Select<Entity> {
        Entity::find()
            .filter(Column::FromTaskId.is_in(task_ids.iter().copied().collect::<BTreeSet<_>>()))
            .filter(Column::Kind.is_in(["question", "approval"]))
            .filter(held_void_scope())
            .filter(Column::Blocking.eq(true))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
    }

    pub async fn open_result_for_task(&self, task_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::FromTaskId.eq(task_id))
            .filter(Column::Kind.eq("result"))
            .filter(Column::Status.eq("pending"))
            .one(self.connection)
            .await
    }

    pub async fn lock_open_result_for_task(&self, task_id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::FromTaskId.eq(task_id))
            .filter(Column::Kind.eq("result"))
            .filter(Column::Status.eq("pending"));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn gate_approvals_to_stale(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        gate_approvals(goal)
            .filter(held_void_scope())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn approved_gate_approvals(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        gate_approvals(goal)
            .filter(Column::Status.eq("resolved"))
            .filter(Column::ResolutionDecision.eq("approve_request"))
            .order_by_desc(Column::DecidedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn goal_changes_to_stale(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Kind.eq("goal_change"))
            .filter(held_void_scope())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn goal_proposals(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Column::Kind.is_in(["goal_proposal", "goal_change"]))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await
    }

    /// The goal's open or last answered Achievement request, locked.
    pub async fn lock_latest_achievement(&self, goal_id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = latest_achievements(Column::GoalId.eq(goal_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    /// Each goal's open or last answered Achievement request.
    pub async fn latest_achievements_for_goals(
        &self,
        goal_ids: &[Uuid],
    ) -> Result<BTreeMap<Uuid, Model>, DbErr> {
        let mut latest = BTreeMap::new();
        for chunk in goal_ids.chunks(500) {
            let rows = latest_achievements(Column::GoalId.is_in(chunk.iter().copied()))
                .all(self.connection)
                .await?;
            for row in rows {
                if let Some(goal_id) = row.goal_id {
                    latest.entry(goal_id).or_insert(row);
                }
            }
        }
        Ok(latest)
    }

    pub async fn latest_result_for_task_version(
        &self,
        task_id: Uuid,
        version: i64,
    ) -> Result<Option<Model>, DbErr> {
        latest_result_for_task_version(task_id, version)
            .one(self.connection)
            .await
    }

    pub async fn lock_latest_result_for_task_version(
        &self,
        task_id: Uuid,
        version: i64,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = latest_result_for_task_version(task_id, version);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn open_results_for_tasks(&self, task_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<_> = task_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut rows = Vec::new();
        for chunk in ids.chunks(500) {
            rows.extend(
                Entity::find()
                    .filter(Column::FromTaskId.is_in(chunk.iter().copied()))
                    .filter(Column::Kind.eq("result"))
                    .filter(Column::Status.eq("pending"))
                    .order_by_asc(Column::CreatedAt)
                    .order_by_asc(Column::Id)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    /// Subquery of distinct task IDs whose pending result request currently waits on `person_id`.
    pub(crate) async fn pending_result_tasks_query(
        &self,
        (tenant_id, space_id): (Uuid, Uuid),
        person_id: Uuid,
        task_filter: Option<Uuid>,
        now: DateTime<Utc>,
    ) -> Result<SelectStatement, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::FromTaskId.is_not_null())
            .filter(Column::Kind.eq("result"))
            .filter(Column::Status.eq("pending"));
        if let Some(task_id) = task_filter {
            query = query.filter(Column::FromTaskId.eq(task_id));
        }
        let picks = self.picks(&query, now).await?;
        let mut select = query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .filter(effective_waits_on(now, &picks).eq(person_id))
            .select_only()
            .column(Column::FromTaskId)
            .distinct();
        Ok(QuerySelect::query(&mut select).to_owned())
    }

    pub async fn result_ids_for_task(&self, task_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::FromTaskId.eq(task_id))
            .filter(Column::Kind.eq("result"))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        let ids: Vec<_> = ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for chunk in ids.chunks(500) {
            Entity::delete_many()
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn clear_task_references(&self, tenant_id: Uuid, task_id: Uuid) -> Result<(), DbErr> {
        self.close_batch(task_id).await?;
        Entity::update_many()
            .col_expr(Column::FromTaskId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::FromTaskDeleted, Expr::value(true))
            .col_expr(Column::Blocking, Expr::value(false))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FromTaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn close_batch(&self, task_id: Uuid) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::OpenTaskId, Expr::value(Option::<Uuid>::None))
            .filter(Column::OpenTaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn latest_offer_for_task(
        &self,
        tenant_id: Uuid,
        task_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FromTaskId.eq(task_id))
            .filter(Column::TakeOptionId.is_not_null())
            .filter(Column::Number.is_not_null())
            .order_by_desc(Column::Number)
            .one(self.connection)
            .await
    }

    pub async fn offers_with_due_holds(
        &self,
        scope: (Uuid, Uuid, Uuid),
        now: DateTime<Utc>,
    ) -> Result<Vec<Model>, DbErr> {
        let picks = PickDeadlines::default();
        taken_offer_candidates(scope)
            .filter(
                Column::Status
                    .eq("pending")
                    .and(Column::Id.in_subquery(expired_holds(now, &picks, "pick")))
                    .or(recorded_taken()
                        .and(Column::Id.in_subquery(expired_holds(now, &picks, "not_me")))),
            )
            .all(self.connection)
            .await
    }

    pub fn taken_offer_tasks(
        &self,
        scope: (Uuid, Uuid, Uuid),
        (accepted, voided): (&[i64], &[i64]),
    ) -> SelectStatement {
        let backend = self.connection.get_database_backend();
        let mut taken = recorded_taken();
        if !voided.is_empty() {
            taken = taken.and(Column::Number.not_in_subquery(offer_numbers(backend, voided)));
        }
        if !accepted.is_empty() {
            taken = taken.or(Column::Number.in_subquery(offer_numbers(backend, accepted)));
        }
        taken_offer_candidates(scope)
            .filter(taken)
            .select_only()
            .column(Column::FromTaskId)
            .into_query()
    }

    pub async fn end_taken_offer(&self, id: Uuid, now: DateTimeWithTimeZone) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::TakeEndedAt, Expr::value(now))
            .filter(Column::Id.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn end_taken_offers(
        &self,
        (tenant, person): (Uuid, Uuid),
        spaces: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::TakeEndedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::WaitsOn.eq(person))
            .filter(Column::Status.eq("resolved"))
            .filter(Expr::col(Column::ResolutionOptionId).equals(Column::TakeOptionId))
            .filter(Column::TakeEndedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_blocking(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(Column::Blocking, Expr::value(false))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn pending_task(
        &self,
        task: Uuid,
        version: i64,
        include_host_kinds: bool,
    ) -> Result<Vec<Model>, DbErr> {
        self.pending_tasks(from_ref(&task), version, include_host_kinds)
            .await
    }

    pub async fn pending_tasks(
        &self,
        tasks: &[Uuid],
        version: i64,
        include_host_kinds: bool,
    ) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::FromTaskId.is_in(tasks.iter().copied()))
            .filter(Column::Kind.is_in(["question", "approval"]))
            .filter(held_void_scope())
            .filter(Column::TargetVersion.lt(version))
            .order_by_asc(Column::Id);
        if !include_host_kinds {
            query = query.filter(Column::HostKind.is_null());
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }
    /// The task's resolved Blocking requests a held Not me can reopen, locked.
    pub async fn reopenable_blocking(&self, task: Uuid) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::FromTaskId.eq(task))
            .filter(Column::Blocking.eq(true))
            .filter(Column::Status.eq("resolved"))
            .filter(held_void_scope())
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn for_tasks(&self, tenant: Uuid, tasks: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::FromTaskId.is_in(tasks.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.iter().copied().collect::<BTreeSet<_>>();
        Entity::find()
            .filter(Column::Id.is_in(ids))
            .all(self.connection)
            .await
    }

    pub async fn namespace_key(
        &self,
        (tenant, person): (&str, &str),
        agent: Option<Uuid>,
        number: i64,
        archive_receipts: bool,
    ) -> Result<Vec<Model>, DbErr> {
        if stored_id(person).is_none() {
            return Ok(Vec::new());
        }
        let mut readable = Condition::any().add(
            Column::SpaceId.in_subquery(readable_spaces_subquery(person, agent, self.token_space)),
        );
        if let Some(agent) = agent.filter(|_| archive_receipts) {
            readable = readable.add(
                Condition::all()
                    .add(Column::RequesterAgentId.eq(agent))
                    .add(Column::RequestedBy.eq(stored_id(person)))
                    .add(Column::Operation.eq("archive_space"))
                    .add(Column::ResolutionDecision.eq("approve_request"))
                    .add(Column::SpaceId.in_subquery(readable_spaces_subquery(
                        person,
                        None,
                        self.token_space,
                    ))),
            );
        }
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Number.eq(number))
            .filter(readable)
            .limit(2)
            .all(self.connection)
            .await
    }

    pub async fn waiting_for_agent(
        &self,
        (tenant, reader): (Uuid, Uuid),
        (agent, sponsor): (Uuid, Uuid),
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.in_subquery(reader_spaces_within(reader, self.token_space)))
            .filter(Column::RequesterAgentId.eq(agent));
        self.effectively_waiting(query, sponsor, now, reopened_gates)
            .await?
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
    pub async fn insert_many(&self, mut models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        for model in &mut models {
            model.text_folded = Set(folded_request_text(model));
        }
        Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
    /// Stores `model`; a request that stops waiting on whoever opened it is unopened again.
    pub async fn update(&self, mut model: ActiveModel) -> Result<Model, DbErr> {
        if model.prompt.is_set()
            || model.why.is_set()
            || model.meanwhile.is_set()
            || model.if_no_answer_text.is_set()
            || model.host_words.is_set()
            || model.options.is_set()
            || model.values.is_set()
        {
            model.text_folded = Set(folded_request_text(&model));
        }
        let opener = model.opened_by.try_as_ref().copied().flatten();
        let waiter = model.waits_on.try_as_ref();
        if opener.is_some() && waiter.is_some_and(|waiter| *waiter != opener) {
            model.opened_by = Set(None);
            model.opened_at = Set(None);
            model.opening_id = Set(None);
        }
        model.update(self.connection).await
    }
    pub async fn locked(&self, space: &str, item: ItemRef<'_>) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(condition);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn locked_in_tenant(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn read_in_tenant(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }
    pub async fn pending_for_departure(
        &self,
        tasks: &[Uuid],
        members: &[Uuid],
        agents: &[Uuid],
        spaces: DepartureSpaces<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() && members.is_empty() && agents.is_empty() {
            return Ok(Vec::new());
        }
        let joins = Query::select()
            .column(space_agent_approval::Column::RequestId)
            .from(space_agent_approval::Entity)
            .and_where(
                Expr::col(space_agent_approval::Column::MemberId).is_in(members.iter().copied()),
            )
            .cond_where(
                Condition::any()
                    .add(Expr::col((Entity, Column::SpaceId)).is_not_null())
                    .add(
                        Condition::all()
                            .add(space_agent_approval::Column::State.eq("pending"))
                            .add(space_agent_approval::Column::Origin.eq("host")),
                    ),
            )
            .to_owned();
        let done_tasks = Query::select()
            .column(space_task::Column::Id)
            .from(space_task::Entity)
            .and_where(space_task::Column::State.eq("done"))
            .to_owned();
        Entity::find()
            .filter(held_void_scope())
            .filter(addressable_space((Entity, Column::SpaceId)))
            .filter(
                Condition::any()
                    .add(Column::FromTaskId.is_in(tasks.iter().copied()))
                    .add(Column::Id.in_subquery(joins))
                    .add(
                        Condition::all()
                            .add(Column::Kind.eq("question"))
                            .add(Column::HostKind.is_null())
                            .add(Column::FromTaskId.in_subquery(done_tasks))
                            .add(Column::RequesterAgentId.is_in(agents.iter().copied()))
                            .add(Column::SpaceId.is_not_null())
                            .add(spaces.filter(Column::TenantId, Column::SpaceId)),
                    )
                    .add(
                        Condition::all()
                            // A goal's confirmation outlasts the agent whose finding asked for it.
                            .add(Column::Kind.is_not_in([
                                "achievement",
                                "goal_proposal",
                                "agent_join",
                            ]))
                            .add(Column::FromTaskId.is_null())
                            .add(Column::RequesterAgentId.is_in(agents.iter().copied()))
                            .add(Column::SpaceId.is_not_null())
                            .add(spaces.filter(Column::TenantId, Column::SpaceId)),
                    ),
            )
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// The open requests a party has outside any space, with those a held Not me may reopen.
    pub async fn open_outside_spaces(
        &self,
        tenant: Uuid,
        party: OutsideParty,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_null())
            .filter(held_void_scope())
            .order_by_asc(Column::Id);
        query = match party {
            OutsideParty::Agent(agent) => query.filter(Column::RequesterAgentId.eq(agent)),
            OutsideParty::Person(person) => query.filter(Column::RequestedBy.eq(person)),
            OutsideParty::WaitsOn(person) => query
                .filter(Column::WaitsOn.eq(person))
                .filter(Column::HostKind.is_not_null()),
        };
        query.all(self.connection).await
    }

    pub async fn pending_for_archive(
        &self,
        space: Uuid,
        members: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let attached = Query::select()
            .column(space_agent_approval::Column::RequestId)
            .from(space_agent_approval::Entity)
            .and_where(space_agent_approval::Column::MemberId.is_in(members.iter().copied()))
            .and_where(space_agent_approval::Column::State.eq("pending"))
            .to_owned();
        Entity::find()
            .filter(held_void_scope())
            .filter(
                Column::SpaceId.eq(space).or(Column::SpaceId
                    .is_null()
                    .and(Column::Id.in_subquery(attached))),
            )
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// Each ID still pending at `now`, with the person it then waits on.
    pub async fn pending_ids_at(
        &self,
        ids: &[Uuid],
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<Vec<(Uuid, Option<Uuid>)>, DbErr> {
        let query = Entity::find().filter(Column::Id.is_in(ids.iter().copied()));
        let picks = self.picks_with_gates(&query, now, reopened_gates).await?;
        query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .select_only()
            .column(Column::Id)
            .expr_as(effective_waits_on(now, &picks), "waits_on")
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn withdraw(
        &self,
        ids: &[Uuid],
        actor: Option<Uuid>,
        at: i64,
        (cause, reason): (&str, Option<&StoredReason>),
    ) -> Result<(), DbErr> {
        let (words, code, values) = reason.map(StoredReason::columns).unwrap_or_default();
        let reason = [Expr::value(words), Expr::value(code), Expr::value(values)];
        Self::withdraw_query(actor, at, cause, reason)?
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn withdraw_with_reasons(
        &self,
        reasons: &BTreeMap<&StoredReason, Vec<Uuid>>,
        actor: Option<Uuid>,
        at: i64,
        cause: &str,
    ) -> Result<(), DbErr> {
        if reasons.is_empty() {
            return Ok(());
        }
        for batch in super::reason_batches(reasons) {
            let values = [
                super::grouped_reason(Column::Id, Column::Reason, &batch, |reason| {
                    reason.columns().0.into()
                }),
                super::grouped_reason(Column::Id, Column::ReasonCode, &batch, |reason| {
                    reason.columns().1.into()
                }),
                super::grouped_reason(Column::Id, Column::ReasonValues, &batch, |reason| {
                    reason.columns().2.into()
                }),
            ];
            Self::withdraw_query(actor, at, cause, values)?
                .filter(Column::Id.is_in(batch.values().flatten().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    fn withdraw_query(
        actor: Option<Uuid>,
        at: i64,
        cause: &str,
        [reason, code, values]: [Expr; 3],
    ) -> Result<UpdateMany<Entity>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::Status, Expr::value("withdrawn"))
            .col_expr(Column::Cause, Expr::value(cause))
            .col_expr(Column::Reason, reason)
            .col_expr(Column::ReasonCode, code)
            .col_expr(Column::ReasonValues, values)
            .col_expr(Column::OpenTaskId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::WaitsOn, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::OpenedBy, Expr::value(Option::<Uuid>::None))
            .col_expr(
                Column::OpenedAt,
                Expr::value(Option::<DateTimeWithTimeZone>::None),
            )
            .col_expr(Column::OpeningId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::DecidedBy, Expr::value(actor))
            .col_expr(Column::DecidedAt, Expr::value(stored_time(at)?))
            .filter(Column::Status.eq("pending")))
    }

    pub async fn locked_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.lock_ids_with(ids, LockType::NoKeyUpdate).await
    }

    pub async fn pending_words_removed_notice_ids(
        &self,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::RequesterAgentId.eq(agent_id))
            .filter(Column::WordsRemovedNoticePending.eq(true))
            .order_by_asc(Column::Id)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn clear_words_removed_notice_pending(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
    ) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(Column::WordsRemovedNoticePending, Expr::value(false))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn try_lock_reminder(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn share_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        self.lock_ids_with(ids, LockType::KeyShare).await?;
        Ok(())
    }

    async fn lock_ids_with(&self, ids: &[Uuid], lock: LockType) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(lock);
        }
        query.all(self.connection).await
    }

    pub async fn set_waiters(&self, changes: &[(Uuid, Option<Uuid>)]) -> Result<(), DbErr> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut value = CaseStatement::new();
        for (id, waiter) in changes {
            value = value.case(Expr::col(Column::Id).eq(*id), *waiter);
        }
        Entity::update_many()
            .col_expr(
                Column::AcknowledgedFor,
                Expr::value(Option::<DateTimeWithTimeZone>::None),
            )
            .col_expr(
                Column::AcknowledgedDecisionId,
                Expr::value(Option::<Uuid>::None),
            )
            .col_expr(
                Column::WaitsOn,
                value.finally(Expr::col(Column::WaitsOn)).into(),
            )
            .filter(Column::Id.is_in(changes.iter().map(|(id, _)| *id)))
            .filter(Column::Status.eq("pending"))
            .exec(self.connection)
            .await?;
        // As in `update`; a join can pass its lead and keep its waiter.
        Entity::update_many()
            .col_expr(Column::OpenedBy, Expr::value(Option::<Uuid>::None))
            .col_expr(
                Column::OpenedAt,
                Expr::value(Option::<DateTimeWithTimeZone>::None),
            )
            .col_expr(Column::OpeningId, Expr::value(Option::<Uuid>::None))
            .filter(Column::Id.is_in(changes.iter().map(|(id, _)| *id)))
            .filter(Column::Status.eq("pending"))
            .filter(
                Column::WaitsOn
                    .is_null()
                    .or(Expr::col(Column::WaitsOn).ne(Expr::col(Column::OpenedBy))),
            )
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn read(&self, space: &str, item: ItemRef<'_>) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(condition)
            .one(self.connection)
            .await
    }
    pub async fn open_task(&self, task: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::OpenTaskId.eq(task))
            .one(self.connection)
            .await
    }
    pub async fn pending_agent_approvals(
        &self,
        tenant: &str,
        person: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Status.eq("pending"))
            .filter(addressable_space((Entity, Column::SpaceId)))
            .filter(Column::Id.in_subquery(pending_approvals(person)))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn pending_waiting_on(
        &self,
        spaces: &[Uuid],
        person: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        self.waiting_on_query(spaces)
            .filter(
                Condition::any()
                    .add(Column::WaitsOn.eq(person))
                    .add(Column::Id.in_subquery(pending_approvals(person))),
            )
            .filter(Column::Status.eq("pending"))
            .all(self.connection)
            .await
    }

    fn waiting_on_query(&self, spaces: &[Uuid]) -> sea_orm::Select<Entity> {
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .order_by_asc(Column::Id)
    }

    /// Narrows to what waits on the person at `now`, the rows their own due Not me reopens included.
    async fn effectively_waiting(
        &self,
        query: sea_orm::Select<Entity>,
        person: Uuid,
        now: DateTime<Utc>,
        reopened_gates: &BTreeMap<Uuid, Option<Uuid>>,
    ) -> Result<sea_orm::Select<Entity>, DbErr> {
        let query = query.filter(
            Condition::any()
                .add(Column::WaitsOn.eq(person))
                .add(Column::Id.in_subquery(pending_approvals(person)))
                .add(Column::Id.in_subquery(held_not_me_by(Some(person))))
                .add(
                    Condition::all()
                        .add(Column::Gate.is_not_null())
                        .add(Column::Id.in_subquery(held_not_me_requests())),
                ),
        );
        let picks = self.picks_with_gates(&query, now, reopened_gates).await?;
        Ok(query
            .filter(effective_request_status(now, &picks).eq("pending"))
            .filter(
                Condition::any()
                    .add(Expr::expr(effective_waits_on(now, &picks)).eq(person))
                    .add(Column::Id.in_subquery(pending_approvals(person))),
            ))
    }

    pub async fn resolved_for_agents_page(
        &self,
        (tenant, reader): (Uuid, Uuid),
        after: Option<&KeysetPosition>,
        limit: u64,
    ) -> Result<(Vec<Model>, Option<KeysetPosition>), DbErr> {
        if limit == 0 {
            return Ok((Vec::new(), None));
        }
        let visible = reader_spaces_within(reader, self.token_space);
        let mut query = resolved_agent_requests_query(tenant).filter(
            Condition::any()
                .add(
                    Column::SpaceId
                        .is_null()
                        .and(Expr::val(self.token_space.is_none())),
                )
                .add(Column::SpaceId.in_subquery(visible)),
        );
        if let Some(after) = after {
            let SortKey::Time(at) = after.sort_key else {
                return Err(DbErr::Custom(
                    "Invalid resolved agent request cursor sort key".into(),
                ));
            };
            let after_at = cursor_timestamp(at).ok_or_else(|| {
                DbErr::Custom("Resolved agent request cursor time is out of range".into())
            })?;
            let columns = Expr::tuple([Expr::col(Column::DecidedAt), Expr::col(Column::Id)]);
            let values = Expr::tuple([Expr::val(after_at.fixed_offset()), Expr::val(after.id)]);
            query = query.filter(columns.lt(values));
        }
        let fetch_limit = limit.saturating_add(1);
        let mut rows = query
            .order_by_desc(Column::DecidedAt)
            .order_by_desc(Column::Id)
            .limit(fetch_limit)
            .all(self.connection)
            .await?;
        let page_limit = usize::try_from(limit).unwrap_or(usize::MAX);
        let has_more = rows.len() > page_limit;
        rows.truncate(page_limit);
        let next = if has_more {
            rows.last().and_then(|row| {
                row.decided_at.map(|at| KeysetPosition {
                    sort_key: SortKey::Time(at.with_timezone(&Utc).into()),
                    id: row.id,
                })
            })
        } else {
            None
        };
        Ok((rows, next))
    }

    pub async fn private_resolved_agent_spaces_count(
        &self,
        tenant: Uuid,
        findable: &HashSet<Uuid>,
    ) -> Result<u64, DbErr> {
        let count: i64 = resolved_agent_requests_query(tenant)
            .filter(Column::SpaceId.is_not_null())
            .filter(Column::SpaceId.is_not_in(findable.iter().copied()))
            .select_only()
            .expr(Func::count_distinct(Expr::col(Column::SpaceId)))
            .into_tuple()
            .one(self.connection)
            .await?
            .unwrap_or(0);
        Ok(u64::try_from(Ord::max(count, 0)).unwrap_or(0))
    }
    pub async fn list(&self, request: PersonRequestListRequest<'_>) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::SpaceId.eq(stored_id(request.space)));
        if let Some(after) = request.after {
            query = query.filter(
                Condition::any()
                    .add(Column::CreatedAt.lt(stored_time(after.created_at)?))
                    .add(
                        Condition::all()
                            .add(Column::CreatedAt.eq(stored_time(after.created_at)?))
                            .add(Column::Number.lt(after.number)),
                    ),
            );
        }
        if let Some(keyword) = request.keyword {
            query = query.filter(request_keyword_condition(
                self.connection.get_database_backend(),
                keyword,
            ));
        }
        if let Some(status) = request.status {
            query = query.clone().filter(
                self.status_with_gates(&query, request.now, request.reopened_gates)
                    .await?
                    .eq(status),
            );
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Number)
            .limit(request.limit)
            .all(self.connection)
            .await
    }

    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .select_only()
            .column(Column::SpaceId)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_not_null())
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    pub async fn reminder_candidates(
        &self,
        after: Option<Uuid>,
        (cutoff, now): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::Status.eq("pending"))
            .filter(Column::RemindedAt.is_null())
            .filter(Column::WaitsOn.is_not_null())
            .filter(
                Condition::any().add(Column::AcknowledgedFor.lte(now)).add(
                    Condition::all()
                        .add(Column::AcknowledgedFor.is_null())
                        .add(Column::CreatedAt.lte(cutoff))
                        // Opened by the person it waits on, so it owes them no reminder.
                        .add(
                            Column::OpenedBy
                                .is_null()
                                .or(Expr::col(Column::OpenedBy).ne(Expr::col(Column::WaitsOn))),
                        ),
                ),
            )
            .filter(Column::TenantId.in_subquery(super::tenant::live_tenant_ids()))
            .filter(
                Column::SpaceId
                    .is_null()
                    .or(Column::SpaceId.in_subquery(super::space::active_space_ids())),
            )
            .filter(Expr::exists(active_request_hold()).not())
            .order_by_asc(Column::Id);
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query.limit(2).all(self.connection).await
    }

    pub async fn typical_wait_ms(
        &self,
        row: &Model,
        since: DateTime<Utc>,
        min_samples: i64,
    ) -> Result<Option<f64>, DbErr> {
        let wait = Alias::new("wait");
        let waits = resolved_waits(
            self.connection.get_database_backend(),
            row,
            since,
            wait.clone(),
        );
        let query = median_wait(waits, min_samples, None);
        let Some(found) = self.connection.query_one(&query).await? else {
            return Ok(None);
        };
        found.try_get_by_index(0)
    }
}

fn median_wait(
    waits: SelectStatement,
    min_samples: i64,
    partition: Option<Column>,
) -> SelectStatement {
    let wait = Alias::new("wait");
    let rank = Alias::new("rank");
    let count = Alias::new("count");
    let mut window = partition.map_or_else(WindowStatement::default, WindowStatement::partition_by);
    let count_window = window.clone();
    let mut ranked = Query::select();
    ranked
        .column(wait.clone())
        .expr_window_as(
            Func::cust(Alias::new("row_number")),
            window.order_by(wait.clone(), Order::Asc).take(),
            rank.clone(),
        )
        .expr_window_as(Expr::col(Asterisk).count(), count_window, count.clone())
        .from_subquery(waits, Alias::new("waits"));
    let mut query = Query::select();
    if let Some(column) = partition {
        ranked.column(column);
        query.column(column).group_by_col(column);
    }
    query
        .expr_as(Expr::col(wait).avg(), Alias::new("median"))
        .from_subquery(ranked, Alias::new("ranked"))
        .and_where(Expr::col(count.clone()).gte(min_samples))
        .and_where(
            Expr::col(rank.clone())
                .eq(Expr::col(count.clone()).add(1).div(2))
                .or(Expr::col(rank).eq(Expr::col(count).add(2).div(2))),
        )
        .to_owned()
}

fn taken_offer_candidates((tenant, space, reader): (Uuid, Uuid, Uuid)) -> sea_orm::Select<Entity> {
    use space_task::Column as TaskColumn;

    let latest = Query::select()
        .expr(Expr::col(Column::Number).max())
        .from(Entity)
        .and_where(Column::TenantId.eq(tenant))
        .and_where(Column::SpaceId.eq(space))
        .and_where(Column::FromTaskId.is_not_null())
        .and_where(Column::TakeOptionId.is_not_null())
        .group_by_col(Column::FromTaskId)
        .to_owned();
    let planned = Query::select()
        .expr(Expr::val(1))
        .from(space_task::Entity)
        .and_where(TaskColumn::TenantId.eq(tenant))
        .and_where(TaskColumn::SpaceId.eq(space))
        .and_where(
            Expr::col((space_task::Entity, TaskColumn::Id)).equals((Entity, Column::FromTaskId)),
        )
        .and_where(TaskColumn::State.eq("planned"))
        .and_where(
            Expr::col((Entity, Column::CreatedAt))
                .gte(Expr::col((space_task::Entity, TaskColumn::StateChangedAt))),
        )
        .to_owned();
    Entity::find()
        .filter(Column::TenantId.eq(tenant))
        .filter(Column::SpaceId.eq(space))
        .filter(Column::TakeOptionId.is_not_null())
        .filter(Column::TakeEndedAt.is_null())
        .filter(Column::WaitsOn.ne(reader))
        .filter(Column::WaitsOn.in_subquery(active_writer_ids(tenant, space)))
        .filter(Column::Number.in_subquery(latest))
        .filter(Expr::exists(planned))
}

fn recorded_taken() -> Expr {
    Column::Status
        .eq("resolved")
        .and(Expr::col(Column::ResolutionOptionId).equals(Column::TakeOptionId))
}

fn offer_numbers(backend: DbBackend, numbers: &[i64]) -> SelectStatement {
    let function = if backend == DbBackend::Postgres {
        "jsonb_array_elements_text"
    } else {
        "json_each"
    };
    let rows = Alias::new("offer_numbers");
    // Share one bind across the list and its counts even when many held answers fall due.
    Query::select()
        .expr(Expr::col((rows.clone(), Alias::new("value"))).cast_as(Alias::new("bigint")))
        .from_function(
            Func::cust(Alias::new(function)).arg(Expr::val(serde_json::json!(numbers))),
            rows,
        )
        .to_owned()
}

fn latest_achievements(goals: SimpleExpr) -> sea_orm::Select<Entity> {
    Entity::find()
        .filter(goals)
        .filter(Column::Kind.eq("achievement"))
        .filter(Column::Status.is_in(["pending", "resolved"]))
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
}

fn resolved_agent_requests_query(tenant: Uuid) -> sea_orm::Select<Entity> {
    Entity::find()
        .filter(Column::TenantId.eq(tenant))
        .filter(addressable_space((Entity, Column::SpaceId)))
        .filter(Column::Status.eq("resolved"))
        .filter(
            Condition::any().add(Column::Kind.eq("agent_join")).add(
                Condition::all()
                    .add(Column::Kind.eq("approval"))
                    .add(Column::HostTargetKind.eq("agent")),
            ),
        )
}

fn resolved_waits(
    backend: DbBackend,
    row: &Model,
    since: DateTime<Utc>,
    wait_alias: Alias,
) -> SelectStatement {
    let mut query = resolved_wait_query(backend, since, wait_alias);
    if let Some(space_id) = row.space_id {
        query.and_where(Expr::col(Column::SpaceId).eq(space_id));
    } else {
        query
            .and_where(Expr::col(Column::TenantId).eq(row.tenant_id))
            .and_where(Expr::col(Column::SpaceId).is_null());
    }
    apply_kind_bucket(&mut query, row);
    query
}

fn resolved_wait_query(
    backend: DbBackend,
    since: DateTime<Utc>,
    wait_alias: Alias,
) -> SelectStatement {
    let raw_wait = if backend == DbBackend::Postgres {
        Expr::expr(Func::cust(Alias::new("date_part")).args([
            Expr::val("epoch"),
            Expr::col(Column::DecidedAt).sub(Expr::col(Column::CreatedAt)),
        ]))
        .mul(1000)
    } else {
        Expr::expr(Func::cust(Alias::new("julianday")).arg(Expr::col(Column::DecidedAt)))
            .sub(Func::cust(Alias::new("julianday")).arg(Expr::col(Column::CreatedAt)))
            .mul(86_400_000)
    };
    let clamp_fn = if backend == DbBackend::Postgres {
        "GREATEST"
    } else {
        "MAX"
    };
    let wait = Func::cust(Alias::new(clamp_fn)).args([raw_wait, Expr::val(0.0_f64)]);
    let mut query = Query::select();
    query
        .expr_as(wait, wait_alias)
        .from(Entity)
        .and_where(Expr::col(Column::Status).eq("resolved"))
        .and_where(Expr::col(Column::DecidedAt).is_not_null())
        .and_where(Expr::col(Column::DecidedAt).gte(since));
    query
}

fn apply_kind_bucket(query: &mut SelectStatement, row: &Model) {
    if let Some(host_kind) = row.host_kind.as_deref() {
        query.and_where(Expr::col(Column::HostKind).eq(host_kind));
    } else if matches!(row.kind.as_str(), "approval" | "agent_join") {
        query
            .and_where(Expr::col(Column::HostKind).is_null())
            .and_where(Expr::col(Column::Kind).is_in(["approval", "agent_join"]));
    } else {
        query
            .and_where(Expr::col(Column::HostKind).is_null())
            .and_where(Expr::col(Column::Kind).eq(row.kind.as_str()));
    }
}

fn pending_approvals(person: Uuid) -> SelectStatement {
    Query::select()
        .column(space_agent_approval::Column::RequestId)
        .from(space_agent_approval::Entity)
        .and_where(space_agent_approval::Column::PersonId.eq(person))
        .and_where(space_agent_approval::Column::State.eq("pending"))
        .to_owned()
}

fn active_request_hold() -> SelectStatement {
    let hold_space = Expr::col((hold::Entity, hold::Column::SpaceId));
    let attached = Query::select()
        .expr(Expr::val(1))
        .from(span::Entity)
        .and_where(Expr::col((span::Entity, span::Column::RequestId)).equals((Entity, Column::Id)))
        .and_where(span::Column::DetachedAt.is_null())
        .and_where(
            hold_space.clone().is_null().or(hold_space
                .clone()
                .equals((span::Entity, span::Column::SpaceId))),
        )
        .to_owned();
    Query::select()
        .expr(Expr::val(1))
        .from(hold::Entity)
        .and_where(
            Expr::col((hold::Entity, hold::Column::TenantId)).equals((Entity, Column::TenantId)),
        )
        .and_where(hold::Column::EndedAt.is_null())
        .and_where(
            Expr::col((Entity, Column::SpaceId))
                .is_not_null()
                .and(
                    hold_space
                        .clone()
                        .is_null()
                        .or(hold_space.equals((Entity, Column::SpaceId))),
                )
                .or(Expr::col((Entity, Column::SpaceId))
                    .is_null()
                    .and(Expr::exists(attached))),
        )
        .to_owned()
}

pub(crate) fn folded_request_text(model: &ActiveModel) -> String {
    let mut fields = Vec::new();
    let host_words = model.host_words.try_as_ref().and_then(Option::as_ref);
    let options = model.options.try_as_ref().and_then(Option::as_ref);
    let values = model.values.try_as_ref().and_then(Option::as_ref);
    match model.kind.try_as_ref().map(String::as_str) {
        Some("question" | "blocked_goal") => {
            fields.extend(
                [
                    &model.prompt,
                    &model.why,
                    &model.meanwhile,
                    &model.if_no_answer_text,
                ]
                .into_iter()
                .filter_map(|field| field.try_as_ref().and_then(Option::as_deref))
                .map(str::to_owned),
            );
            for key in ["prompt", "why", "meanwhile", "if_no_answer_text"] {
                push_coded_values(&mut fields, host_words.and_then(|w| w.get(key)));
            }
            for option in options.and_then(Value::as_array).into_iter().flatten() {
                if let Some(label) = option["label"].as_str() {
                    fields.push(label.to_owned());
                }
                push_coded_object_values(&mut fields, option, "label_values");
            }
        }
        Some("approval") => {
            fields.extend(
                [&model.prompt, &model.meanwhile]
                    .into_iter()
                    .filter_map(|field| field.try_as_ref().and_then(Option::as_deref))
                    .map(str::to_owned),
            );
            for key in ["prompt", "meanwhile"] {
                push_coded_values(&mut fields, host_words.and_then(|w| w.get(key)));
            }
            push_approval_value_text(&mut fields, values);
        }
        Some("result") => {
            fields.extend(model.prompt.try_as_ref().and_then(Option::as_ref).cloned());
        }
        Some("achievement") => fields.extend(achievement_text(values)),
        Some("goal_proposal" | "goal_change") => fields.extend(goal_proposal_text(values)),
        _ => {}
    }
    folded_text(fields.iter().map(|field| Some(field.as_str())))
}

fn push_approval_value_text(fields: &mut Vec<String>, values: Option<&Value>) {
    for value in values
        .and_then(|value| {
            value
                .as_array()
                .or_else(|| value.get("values").and_then(Value::as_array))
        })
        .into_iter()
        .flatten()
    {
        for key in ["name", "value"] {
            if let Some(text) = value[key].as_str() {
                fields.push(text.to_owned());
            }
        }
        for key in ["name_values", "value_values"] {
            push_coded_object_values(fields, value, key);
        }
    }
}

fn push_coded_values(fields: &mut Vec<String>, entry: Option<&Value>) {
    if let Some(entry) = entry {
        push_coded_object_values(fields, entry, "values");
    }
}

fn push_coded_object_values(fields: &mut Vec<String>, object: &Value, key: &str) {
    if let Some(map) = object.get(key).and_then(Value::as_object) {
        for value in map.values() {
            if let Some(text) = value.as_str() {
                fields.push(text.to_owned());
            }
        }
    }
}

fn achievement_text(values: Option<&Value>) -> Vec<String> {
    let mut fields = Vec::new();
    for check in values
        .and_then(|value| value["checks"].as_array())
        .into_iter()
        .flatten()
    {
        let wording = check["wording"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| {
                part["inferred"]
                    .as_str()
                    .or_else(|| part["quoted"].as_str())
            })
            .collect::<String>();
        fields.push(wording);
        fields.extend(
            check["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    fields
}

fn request_keyword_condition(backend: DbBackend, keyword: &str) -> Condition {
    let matching = Query::select()
        .expr(Expr::val(1))
        .from(proposal::Entity)
        .left_join(
            entry::Entity,
            Expr::col((proposal::Entity, proposal::Column::KnowledgeId))
                .equals((entry::Entity, entry::Column::Id)),
        )
        .and_where(
            Expr::col((proposal::Entity, proposal::Column::RequestId)).equals((Entity, Column::Id)),
        )
        .cond_where(folded_condition(
            backend,
            keyword,
            [
                (proposal::Entity, proposal::Column::TextFolded).into_column_ref(),
                (entry::Entity, entry::Column::NameFolded).into_column_ref(),
            ],
        ))
        .to_owned();
    Condition::any()
        .add(folded_condition(
            backend,
            keyword,
            [(Entity, Column::TextFolded).into_column_ref()],
        ))
        .add(Expr::exists(matching))
}

fn goal_proposal_text(values: Option<&Value>) -> Vec<String> {
    values
        .and_then(|v| v.get("lines"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn goal_task_ids(tenant: Uuid, goals: &[Uuid]) -> SelectStatement {
    Query::select()
        .column(space_task::Column::Id)
        .from(space_task::Entity)
        .and_where(space_task::Column::TenantId.eq(tenant))
        .and_where(space_task::Column::GoalId.is_in(super::unique_uuids(goals)))
        .to_owned()
}

fn requests_on_goals(tasks: SelectStatement, goals: &[Uuid]) -> sea_orm::Select<Entity> {
    let mut requests = Query::select()
        .column(Column::Id)
        .from(Entity)
        .and_where(Column::FromTaskId.in_subquery(tasks))
        .to_owned();
    requests.union(
        UnionType::Distinct,
        Query::select()
            .column(Column::Id)
            .from(Entity)
            .and_where(Column::FromTaskId.is_null())
            .and_where(Column::GoalId.is_in(super::unique_uuids(goals)))
            .to_owned(),
    );

    Entity::find()
        .filter(Column::Id.in_subquery(requests))
        .order_by_asc(Column::CreatedAt)
        .order_by_asc(Column::Id)
}

fn latest_result_for_task_version(task_id: Uuid, version: i64) -> sea_orm::Select<Entity> {
    Entity::find()
        .filter(Column::FromTaskId.eq(task_id))
        .filter(Column::Kind.eq("result"))
        .filter(Column::TargetVersion.eq(version))
        .order_by_desc(Column::CreatedAt)
        .order_by_desc(Column::Id)
}

impl<C: ConnectionTrait> PersonRequestRepository<'_, C> {
    pub async fn outline_for_goal(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        use crate::entity::space_task as task;
        use sea_orm::sea_query::Query;
        let tasks = Query::select()
            .column(task::Column::Id)
            .from(task::Entity)
            .and_where(task::Column::GoalId.eq(goal))
            .to_owned();
        Entity::find()
            .filter(
                Column::GoalId
                    .eq(goal)
                    .or(Column::FromTaskId.in_subquery(tasks)),
            )
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}

fn gate_approvals(goal: Uuid) -> Select<Entity> {
    Entity::find()
        .filter(Column::GoalId.eq(goal))
        .filter(Column::Kind.eq("approval"))
        .filter(Column::Gate.is_not_null())
}
