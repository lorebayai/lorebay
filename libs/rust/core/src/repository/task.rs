use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZeroU32;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Asterisk, CaseStatement, Expr, ExprTrait, Func, IntoColumnRef, IntoCondition,
    LockBehavior, LockType, Order, Query, SelectStatement, SimpleExpr, UnionType, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    FromQueryResult, Iterable, JoinType, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
    RelationTrait, Select, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::knowledge::folded_condition;
use super::member::{readable_spaces_subquery, reader_spaces_within};
use super::request_hold::{
    PickDeadlines, effective_request_status, effective_waits_on, held_void_scope,
};
use super::space::addressable_space;
use super::task_snapshot::{SnapshotTimes, holding_from, not_superseded_not_me};
use super::{
    DepartureSpaces, NameKind, RESULT_BATCH, SearchNameRepository, TaskBlockerRepository,
    TaskGoalHistoryRepository, TaskKnowledgeRepository,
};
use crate::StoredReason;
use crate::domain::id::decode_task_id;
use crate::domain::key::{KeyKind, parse_key};
use crate::domain::stored::{stored_id, stored_time};
use crate::domain::{
    GroupPosition, GroupQuery, LapseCursor, TaskGroup, TaskReviewState, TaskState,
    WebGroupPosition, WebGroupQuery, WebTaskGroup,
};
use crate::entity::space_checkpoint as checkpoint;
use crate::entity::space_person_request as request;
use crate::entity::space_task::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::space_task_blocker as blocker;
use crate::entity::{space, space_hold as hold};
use crate::entity::{
    space_task_result as task_result, space_task_result_decision as task_result_decision,
    space_task_result_open_note as task_result_open_note,
    space_task_verified_item as task_verified_item,
};
use crate::search_text::folded_text;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskAfter {
    pub last_activity_at: DateTimeWithTimeZone,
    pub id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskQuery<'a> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub tenant_id: &'a str,
    pub person_id: &'a str,
    pub agent_id: Option<Uuid>,
    #[builder(default = None)]
    pub holder: Option<Uuid>,
    /// Also lists these tasks while their result stays returned or declined.
    #[builder(default = &[])]
    pub sent_back: &'a [Uuid],
}

/// The tasks of one space with a new checkpoint or finished result that isn't a Session's own.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewsTasks<'a> {
    pub space_id: Uuid,
    pub since: DateTimeWithTimeZone,
    pub agent_id: Uuid,
    /// The tasks the Session holds.
    pub held: &'a [Uuid],
    /// Matches the tasks that share a goal or a parent with a held one, where one has either.
    pub linked: Option<Condition>,
    pub linked_only: bool,
    pub limit: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
    #[builder(default = None)]
    pub snapshot: Option<TaskSnapshot>,
}

#[derive(Clone, Debug)]
pub(crate) struct TaskSnapshot {
    pub db_now: DateTime<Utc>,
    pub lease: Duration,
    picks: PickDeadlines,
    times: SnapshotTimes,
}

impl TaskSnapshot {
    pub fn from_picks(db_now: DateTime<Utc>, lease: Duration, picks: PickDeadlines) -> Self {
        Self {
            db_now,
            lease,
            picks,
            times: SnapshotTimes::Resume,
        }
    }

    pub fn tasks_scope(ids: &[Uuid]) -> Select<Entity> {
        Entity::find().filter(Column::Id.is_in(ids.iter().copied()))
    }

    pub fn goals_scope(tenant: Uuid, goals: &[Uuid]) -> Select<Entity> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
    }

    pub fn spaces_scope(spaces: &[Uuid], agents: Option<&[Uuid]>) -> Select<Entity> {
        let mut scope = Entity::find().filter(Column::SpaceId.is_in(spaces.iter().copied()));
        if let Some(agents) = agents {
            scope = scope.filter(Column::Holder.is_in(agents.iter().copied()));
        }
        scope
    }

    pub fn namespace_scope(query: &NamespaceTaskQuery<'_>, spaces: &[Uuid]) -> Select<Entity> {
        namespace_query(Entity::find(), query).filter(Column::SpaceId.is_in(spaces.iter().copied()))
    }

    // Writers record a reopened wait's time when they settle the hold.
    pub fn with_wait_start(mut self) -> Self {
        self.times = SnapshotTimes::WaitAndResume;
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GoalFilter {
    Goal(Uuid),
    None,
    Unfiled,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskListFilter<'a> {
    pub person_id: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub state: Option<&'a str>,
    pub own_person_id: Option<&'a str>,
    pub own_agent_id: Option<&'a str>,
    pub keyword: Option<&'a str>,
    #[builder(default = None)]
    pub goal: Option<GoalFilter>,
    #[builder(default = None)]
    pub excluded: Option<&'a SelectStatement>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupTask {
    pub task: Model,
    pub flag: i32,
    pub time: Option<i64>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WebGroupTask {
    pub task: Model,
    pub rank: i32,
    pub time: Option<i64>,
}

#[derive(Clone, Debug, FromQueryResult)]
struct WebRankedRow {
    #[sea_orm(nested)]
    task: Model,
    rank: i32,
    wait_at: DateTimeWithTimeZone,
}

#[derive(Clone, Debug, FromQueryResult)]
struct WaitingGroupTask {
    #[sea_orm(nested)]
    task: Model,
    flag: i32,
}

#[derive(Clone, Debug, FromQueryResult)]
struct ReviewGroupTask {
    #[sea_orm(nested)]
    task: Model,
    flag: i32,
    asked_at: DateTimeWithTimeZone,
}

#[derive(Clone, Debug, FromQueryResult)]
struct ReturnedGroupTask {
    #[sea_orm(nested)]
    task: Model,
    flag: i32,
    review_changed_at: DateTimeWithTimeZone,
}

impl TaskListFilter<'_> {
    fn condition(&self, backend: DbBackend) -> Condition {
        let mut condition = Condition::all();
        if let Some(person_id) = self.person_id {
            condition = condition.add(Column::PersonId.eq(stored_id(person_id)));
        }
        for agent in [self.agent, self.own_agent_id].into_iter().flatten() {
            condition = match stored_id(agent) {
                Some(id) => condition.add(Column::AgentId.eq(id)),
                None => condition.add(Expr::val(false)),
            };
        }
        if let Some(state) = self.state {
            condition = condition.add(Column::State.eq(state));
        }
        if let Some(person_id) = self.own_person_id {
            condition = condition
                .add(Column::PersonId.eq(stored_id(person_id)))
                .add(Column::State.is_in(["working", "waiting"]));
        }
        if let Some(keyword) = self.keyword {
            condition = condition.add(keyword_match(backend, keyword));
        }
        if let Some(goal) = self.goal {
            condition = condition.add(match goal {
                GoalFilter::Goal(id) => Column::GoalId.eq(id),
                GoalFilter::Unfiled => Column::GoalId.is_null(),
                GoalFilter::None => Expr::val(false),
            });
        }
        if let Some(excluded) = self.excluded {
            condition = condition.add(Column::Id.not_in_subquery(excluded.clone()));
        }
        condition
    }
}

impl<C: ConnectionTrait> TaskRepository<'_, C> {
    fn query(&self) -> Select<Entity> {
        let mut query = Entity::find();
        if let Some(snapshot) = &self.snapshot {
            QuerySelect::query(&mut query).from_clear().from_subquery(
                super::task_snapshot::snapshot(
                    snapshot.db_now.fixed_offset(),
                    snapshot.lease,
                    self.connection.get_database_backend(),
                    &snapshot.picks,
                    snapshot.times,
                ),
                Entity,
            );
        }
        query
    }

    pub async fn lapsed_candidates(
        &self,
        (now, db_now): (DateTimeWithTimeZone, DateTime<Utc>),
        grace: Duration,
        after: Option<LapseCursor>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let coverage = task_hold_coverage();
        let held = coverage
            .clone()
            .and_where(hold::Column::EndedAt.is_null())
            .to_owned();
        let working =
            working_lapse_due(coverage, now, grace, self.connection.get_database_backend())?;
        let mut query = Entity::find()
            .filter(Column::SpaceId.in_subquery(super::space::active_space_ids()))
            .filter(Expr::exists(held).not())
            .filter(
                working.or(Column::State
                    .eq("waiting")
                    .and(Expr::exists(waiting_lapse_pick(db_now)))),
            );
        if let Some((deadline, id)) = after {
            let position = if let Some(deadline) = deadline {
                Column::ClaimLapsesAt
                    .gt(deadline)
                    .or(Column::ClaimLapsesAt.eq(deadline).and(Column::Id.gt(id)))
                    .or(Column::ClaimLapsesAt.is_null())
            } else {
                Column::ClaimLapsesAt.is_null().and(Column::Id.gt(id))
            };
            query = query.filter(position);
        }
        query
            .order_by(Column::ClaimLapsesAt.is_null(), Order::Asc)
            .order_by_asc(Column::ClaimLapsesAt)
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn next_quiet(&self, after: Option<Uuid>) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.in_subquery(super::space::active_space_ids()))
            .filter(Column::State.is_in(["working", "waiting"]));
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query.order_by_asc(Column::Id).one(self.connection).await
    }

    pub async fn try_lock_worker_task(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn count_by_spaces(&self, spaces: &[Uuid]) -> Result<HashMap<Uuid, u64>, DbErr> {
        super::count_by_space(
            self.connection,
            self.query(),
            Column::SpaceId,
            Column::Id,
            spaces,
        )
        .await
    }

    pub async fn open_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        self.open_agent_work(agents, DepartureSpaces::Selected(spaces))
            .await
    }

    pub async fn open_agent_work(
        &self,
        agents: &[Uuid],
        spaces: DepartureSpaces<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_empty() || matches!(spaces, DepartureSpaces::Selected([])) {
            return Ok(Vec::new());
        }
        self.query()
            .filter(spaces.filter(Column::TenantId, Column::SpaceId))
            .filter(addressable_space((Entity, Column::SpaceId)))
            .filter(Column::Holder.is_in(agents.iter().copied()))
            .filter(Column::State.is_in(["working", "waiting"]))
            .order_by_asc(Column::SpaceId)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn planned_children(
        &self,
        parents: &[Uuid],
        agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if parents.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::ParentId.is_in(parents.iter().copied()))
            .filter(Column::PlannerPersonId.is_not_null())
            .filter(
                Condition::any().add(Column::State.eq("planned")).add(
                    Condition::all()
                        .add(Column::Holder.is_in(agents.iter().copied()))
                        .add(Column::State.is_in(["working", "waiting"])),
                ),
            )
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn ended_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_empty() || spaces.is_empty() {
            return Ok(Vec::new());
        }
        self.ranked_ended_for_agents(agents, spaces, 1, None)
            .all(self.connection)
            .await
    }

    pub async fn latest_finished_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
        per_agent: NonZeroU32,
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_empty() || spaces.is_empty() {
            return Ok(Vec::new());
        }
        let finished = Condition::all()
            .add(Column::State.eq(TaskState::Done.as_str()))
            .add(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((Entity, Column::Id)),
            )));
        self.ranked_ended_for_agents(agents, spaces, i64::from(per_agent.get()), Some(finished))
            .order_by_desc(Column::EndedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await
    }

    fn ranked_ended_for_agents(
        &self,
        agents: &[Uuid],
        spaces: &[Uuid],
        per_agent: i64,
        extra: Option<Condition>,
    ) -> Select<Entity> {
        let mut ranked = Query::select();
        ranked
            .column(Column::Id)
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by(Column::AgentId)
                    .order_by(Column::EndedAt, Order::Desc)
                    .order_by(Column::Id, Order::Desc)
                    .take(),
                Alias::new("position"),
            )
            .from(Entity)
            .and_where(Expr::col(Column::SpaceId).is_in(spaces.iter().copied()))
            .and_where(Expr::col(Column::AgentId).is_in(agents.iter().copied()))
            .and_where(Expr::col(Column::EndedAt).is_not_null());
        if let Some(extra) = extra {
            ranked.cond_where(extra);
        }
        let latest = Query::select()
            .column(Column::Id)
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(Alias::new("position")).lte(per_agent))
            .to_owned();
        self.query().filter(Column::Id.in_subquery(latest))
    }

    /// Those of these tasks that are canceled or whose latest result is declined, with that
    /// result's verdict.
    pub async fn turned_down(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, Option<String>)>, DbErr> {
        let latest = Relation::SpaceTaskResult
            .def()
            .on_condition(|task, result| {
                Expr::col((result.clone(), task_result::Column::Version))
                    .equals((task, Column::ResultVersion))
                    .and(Expr::col((result, task_result::Column::CheckpointId)).is_null())
                    .into_condition()
            });
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(ids).chunks(RESULT_BATCH) {
            rows.extend(
                self.query()
                    .select_only()
                    .column(Column::Id)
                    .column(task_result::Column::ReviewState)
                    .join(JoinType::LeftJoin, latest.clone())
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .filter(
                        Condition::any()
                            .add(Column::State.eq(TaskState::Canceled.as_str()))
                            .add(
                                task_result::Column::ReviewState
                                    .eq(TaskReviewState::Declined.as_str()),
                            ),
                    )
                    .into_tuple::<(Uuid, Option<String>)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn lock_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        self.lock_ids_with(ids, LockType::NoKeyUpdate).await?;
        Ok(())
    }

    pub async fn lock_no_key_update(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.lock_ids_with(ids, LockType::NoKeyUpdate).await
    }

    pub async fn share_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = self
            .query()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Share);
        }
        query.all(self.connection).await
    }

    async fn lock_ids_with(&self, ids: &[Uuid], lock: LockType) -> Result<Vec<Model>, DbErr> {
        let unique = super::unique_uuids(ids);
        let mut rows = Vec::new();
        for chunk in unique.chunks(RESULT_BATCH) {
            let mut query = self
                .query()
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .order_by_asc(Column::Id);
            if self.connection.get_database_backend() == DbBackend::Postgres {
                query = query.lock(lock);
            }
            rows.extend(query.all(self.connection).await?);
        }
        Ok(rows)
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        self.query()
            .filter(Column::Id.eq(id))
            .one(self.connection)
            .await
    }

    pub async fn under_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.query()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(super::unique_uuids(goals)))
            .all(self.connection)
            .await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let unique: Vec<_> = ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut rows = Vec::new();
        for chunk in unique.chunks(RESULT_BATCH) {
            rows.extend(
                self.query()
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn ended_since(&self, goal: Uuid, since: DateTimeWithTimeZone) -> Result<u64, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::EndedAt.gt(since))
            .count(self.connection)
            .await
    }

    pub async fn goal_work_counts(&self, goal_id: Uuid) -> Result<Vec<(String, i64)>, DbErr> {
        self.query()
            .filter(Column::GoalId.eq(goal_id))
            .select_only()
            .column(Column::State)
            .column_as(Expr::col(Asterisk).count(), "total")
            .group_by(Column::State)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn done_under_goal(&self, goal_id: Uuid, limit: u64) -> Result<Vec<Model>, DbErr> {
        self.query()
            .filter(Column::GoalId.eq(goal_id))
            .filter(Column::State.eq("done"))
            .order_by_desc(Column::EndedAt)
            .order_by_desc(Column::Number)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn canceled_for_ending(
        &self,
        (goal, parents): (Option<Uuid>, &[Uuid]),
        ended: DateTimeWithTimeZone,
    ) -> Result<Vec<Model>, DbErr> {
        let unique = super::unique_uuids(parents);
        let mut scopes = unique
            .chunks(RESULT_BATCH)
            .map(|chunk| Condition::all().add(Column::ParentId.is_in(chunk.iter().copied())))
            .collect::<Vec<_>>();
        if let Some(goal) = goal {
            scopes.push(Condition::all().add(Column::GoalId.eq(goal)));
        }
        let mut rows = Vec::new();
        for scope in scopes {
            rows.extend(
                Entity::find()
                    .filter(scope)
                    .filter(Column::State.eq("canceled"))
                    .filter(Column::EndedAt.eq(ended))
                    .all(self.connection)
                    .await?,
            );
        }
        rows.sort_unstable_by_key(|row| row.id);
        rows.dedup_by_key(|row| row.id);
        rows.sort_unstable_by_key(|row| row.number);
        Ok(rows)
    }

    pub async fn open_under_goal(&self, goal_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal_id))
            .filter(Column::State.is_in(["planned", "working", "waiting"]))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn open_child_ids(&self, parents: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        let unique = super::unique_uuids(parents);
        let mut rows = Vec::new();
        for chunk in unique.chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .column(Column::Id)
                    .filter(Column::ParentId.is_in(chunk.iter().copied()))
                    .filter(Column::State.is_in(["planned", "working", "waiting"]))
                    .into_tuple::<Uuid>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn child_ids(&self, parent: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::ParentId.eq(parent))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn held_by_session(
        &self,
        (space_id, person_id): (Uuid, Uuid),
        agent_id: Uuid,
        (sign_in_id, session_key): (Uuid, &str),
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::PersonId.eq(person_id))
            .filter(Column::State.is_in(["working", "waiting"]))
            .filter(Column::Holder.eq(agent_id))
            .filter(Column::HoldingSignInId.eq(sign_in_id))
            .filter(Column::HoldingSessionKey.eq(session_key))
            .all(self.connection)
            .await
    }

    /// The linked tasks first, then the others, each the most recently worked on first.
    pub async fn with_news_since(&self, news: NewsTasks<'_>) -> Result<Vec<Model>, DbErr> {
        // A checkpoint of the reader's own agent counts only on a task it holds elsewhere.
        let checkpoints = Query::select()
            .expr(Expr::val(1))
            .from(checkpoint::Entity)
            .and_where(
                Expr::col((checkpoint::Entity, checkpoint::Column::TaskId))
                    .equals((Entity, Column::Id)),
            )
            .and_where(checkpoint::Column::CreatedAt.gte(news.since))
            .cond_where(
                Condition::any()
                    .add(checkpoint::Column::AgentId.ne(news.agent_id))
                    .add(Column::Holder.eq(news.agent_id)),
            )
            .to_owned();
        let finished = Condition::all()
            .add(Column::State.eq("done"))
            .add(Column::EndedAt.gte(news.since))
            .add(Column::AgentId.ne(news.agent_id));
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(news.space_id))
            .filter(Column::LastActivityAt.gte(news.since))
            .filter(Column::Id.is_not_in(news.held.iter().copied()))
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((Entity, Column::Id)),
            )))
            .filter(
                Condition::any()
                    .add(Expr::exists(checkpoints))
                    .add(finished),
            )
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id);
        // Two reads, as one ordered by a computed rank would read the whole window.
        let mut tasks = match news.linked {
            Some(linked) => {
                let linked = query.clone().filter(linked).limit(news.limit);
                linked.all(self.connection).await?
            }
            None => Vec::new(),
        };
        let left = news.limit.saturating_sub(tasks.len() as u64);
        if !news.linked_only && left > 0 {
            query = query.filter(Column::Id.is_not_in(tasks.iter().map(|task| task.id)));
            tasks.extend(query.limit(left).all(self.connection).await?);
        }
        Ok(tasks)
    }

    pub async fn export_page(
        &self,
        space: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = self
            .query()
            .filter(Column::SpaceId.eq(space))
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((Entity, Column::Id)),
            )));
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn by_random_ids_in_tenants(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.query()
            .filter(Column::RandomId.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn by_random_ids(&self, space: &str, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let ids = super::unique_uuids(ids);
        let space = stored_id(space);
        let mut rows = Vec::new();
        for chunk in ids.chunks(RESULT_BATCH) {
            rows.extend(
                self.query()
                    .filter(Column::SpaceId.eq(space))
                    .filter(Column::RandomId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_random_id(&self, task_id: &str) -> Result<Option<Model>, DbErr> {
        self.query()
            .filter(Column::RandomId.eq(decode_task_id(task_id)))
            .one(self.connection)
            .await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        self.query()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn by_number(&self, space_id: &str, number: i64) -> Result<Option<Model>, DbErr> {
        self.query()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(Column::Number.eq(number))
            .one(self.connection)
            .await
    }

    pub async fn by_numbers(&self, space_id: &str, numbers: &[i64]) -> Result<Vec<Model>, DbErr> {
        let mut numbers = numbers.to_vec();
        numbers.sort_unstable();
        numbers.dedup();
        let space = stored_id(space_id);
        let mut rows = Vec::new();
        for chunk in numbers.chunks(RESULT_BATCH) {
            rows.extend(
                self.query()
                    .filter(Column::SpaceId.eq(space))
                    .filter(Column::Number.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn namespace_spaces(
        &self,
        query: &NamespaceTaskQuery<'_>,
    ) -> Result<Vec<Uuid>, DbErr> {
        namespace_query(self.query(), query)
            .select_only()
            .column(Column::SpaceId)
            .distinct()
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn list_namespace(
        &self,
        query: &NamespaceTaskQuery<'_>,
        spaces: &[Uuid],
        after: Option<&NamespaceTaskAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = namespace_query(self.query(), query);
        if let Some(after) = after {
            query = query.filter(
                Condition::any()
                    .add(Column::LastActivityAt.lt(after.last_activity_at))
                    .add(
                        Condition::all()
                            .add(Column::LastActivityAt.eq(after.last_activity_at))
                            .add(Column::Id.lt(after.id)),
                    ),
            );
        }
        let query = query
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id)
            .limit(limit);
        let mut rows = Vec::new();
        for chunk in spaces.chunks(NAMESPACE_SPACE_BATCH) {
            rows.extend(
                query
                    .clone()
                    .filter(Column::SpaceId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
            rows.sort_unstable_by_key(|row| Reverse((row.last_activity_at, row.id)));
            rows.truncate(limit as usize);
        }
        Ok(rows)
    }

    /// The query's newest-started tasks in the space that another agent holds, and their count.
    pub async fn held_by_others(
        &self,
        query: &NamespaceTaskQuery<'_>,
        (space, agent): (Uuid, Uuid),
        limit: u64,
    ) -> Result<(Vec<Model>, u64), DbErr> {
        let others = namespace_query(self.query(), query)
            .filter(Column::SpaceId.eq(space))
            .filter(Column::Holder.ne(agent));
        let total = others.clone().count(self.connection).await?;
        let newest = others
            .order_by_desc(Column::StartedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await?;
        Ok((newest, total))
    }

    pub async fn count_namespace(
        &self,
        query: &NamespaceTaskQuery<'_>,
        spaces: &[Uuid],
    ) -> Result<u64, DbErr> {
        if spaces.is_empty() {
            return Ok(0);
        }
        let base = namespace_query(self.query(), query);
        let mut total = 0_u64;
        for chunk in spaces.chunks(NAMESPACE_SPACE_BATCH) {
            total += base
                .clone()
                .filter(Column::SpaceId.is_in(chunk.iter().copied()))
                .count(self.connection)
                .await?;
        }
        Ok(total)
    }

    pub async fn group_counts(
        &self,
        space_id: Uuid,
        filter: &TaskListFilter<'_>,
        done_after: i64,
    ) -> Result<Vec<(String, i64)>, DbErr> {
        let mut old_done = Condition::all()
            .add(Column::State.eq(TaskGroup::Done.state().as_str()))
            .add(Column::StateChangedAt.lt(stored_time(done_after)?))
            .add(Expr::expr(unreviewed_result().and(open_result_request())).not())
            .add(Expr::expr(returned_result()).not());
        if let Some(number) = filter.keyword.and_then(task_key_number) {
            old_done = old_done.add(Column::Number.ne(number));
        }
        self.query()
            .filter(Column::SpaceId.eq(space_id))
            .filter(filter.condition(self.connection.get_database_backend()))
            .filter(old_done.not())
            .select_only()
            .column_as(group_expression(), "task_group")
            .column_as(Expr::col(Asterisk).count(), "total")
            .group_by(Expr::col(Alias::new("task_group")))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn list_group(&self, group: GroupQuery<'_>) -> Result<Vec<GroupTask>, DbErr> {
        let exact_key = group.filter.keyword.and_then(task_key_number);
        let query = self
            .query()
            .filter(Column::SpaceId.eq(group.space_id))
            .filter(Expr::expr(group_expression()).eq(group.group.as_str()))
            .filter(
                group
                    .filter
                    .condition(self.connection.get_database_backend()),
            )
            .limit(group.limit);
        let (query, skip_after) = apply_exact_key(
            query,
            exact_key,
            group.after.map(|position| position.number),
        );
        let after = group.after.filter(|_| !skip_after);
        if matches!(
            group.group,
            TaskGroup::WaitingOnPeople | TaskGroup::ToReview | TaskGroup::Returned
        ) {
            let group = GroupQuery { after, ..group };
            return self.list_special_group(query, group).await;
        }
        let query = self.plain_group_query(query, &group, exact_key, after)?;
        Ok(query
            .all(self.connection)
            .await?
            .into_iter()
            .map(|task| GroupTask {
                task,
                flag: 0,
                time: None,
            })
            .collect())
    }

    fn plain_group_query(
        &self,
        query: Select<Entity>,
        group: &GroupQuery<'_>,
        exact_key: Option<i64>,
        after: Option<&GroupPosition>,
    ) -> Result<Select<Entity>, DbErr> {
        let by_time = after.and_then(|p| p.time.map(|time| (time, p.number)));
        match group.group {
            TaskGroup::Planned => Ok(planned_order(query, after.map(|p| (p.agent, p.number)))),
            TaskGroup::Working => newest_first(query, Column::LastActivityAt, by_time),
            _ => {
                let query = if group.group == TaskGroup::Done {
                    let recent = Column::StateChangedAt.gte(stored_time(group.done_after)?);
                    let condition = match exact_key {
                        Some(number) => Condition::any().add(recent).add(Column::Number.eq(number)),
                        None => Condition::all().add(recent),
                    };
                    query.filter(condition)
                } else {
                    query
                };
                newest_first(query, Column::StateChangedAt, by_time)
            }
        }
    }

    fn classified_web_query(
        &self,
        scope: (Uuid, Uuid),
        filter: &TaskListFilter<'_>,
        ctx: &WebGroupCtx<'_>,
    ) -> SelectStatement {
        let mut base = self
            .query()
            .filter(Column::TenantId.eq(scope.0))
            .filter(Column::SpaceId.eq(scope.1))
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((Entity, Column::Id)),
            )))
            .filter(filter.condition(self.connection.get_database_backend()));
        QuerySelect::query(&mut base)
            .clone()
            .expr_as(ctx.waiting_you_flag(), Alias::new("waiting_you"))
            .expr_as(ctx.needs_a_look_rank(), Alias::new("rank"))
            .to_owned()
    }

    pub async fn web_group_counts(
        &self,
        scope: (Uuid, Uuid),
        filter: &TaskListFilter<'_>,
        reader: Option<Uuid>,
        done_after: i64,
    ) -> Result<Vec<(Option<String>, i64, i32)>, DbErr> {
        let snapshot = self.snapshot.as_ref().ok_or_else(missing_snapshot)?;
        let ctx = WebGroupCtx::new(snapshot, reader, stored_time(done_after)?, filter);
        let classified = self.classified_web_query(scope, filter, &ctx);
        let mut query = Entity::find();
        QuerySelect::query(&mut query)
            .from_clear()
            .from_subquery(classified, Entity);
        let failed: SimpleExpr = Expr::case(Column::State.eq("failed"), 1).finally(0).max();
        query
            .select_only()
            .column_as(ctx.group_from_classified(), "task_group")
            .column_as(Expr::col(Asterisk).count(), "total")
            .column_as(failed, "has_failed")
            .group_by(Expr::col(Alias::new("task_group")))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn list_web_group(
        &self,
        group: WebGroupQuery<'_>,
    ) -> Result<Vec<WebGroupTask>, DbErr> {
        if group.group == WebTaskGroup::WaitingOnYou && group.reader.is_none() {
            return Ok(Vec::new());
        }
        let snapshot = self.snapshot.as_ref().ok_or_else(missing_snapshot)?;
        let ctx = WebGroupCtx::new(
            snapshot,
            group.reader,
            stored_time(group.done_after)?,
            group.filter,
        );
        let classified =
            self.classified_web_query((group.tenant_id, group.space_id), group.filter, &ctx);
        let mut filtered =
            Entity::find().filter(Expr::expr(ctx.group_from_classified()).eq(group.group.as_str()));
        QuerySelect::query(&mut filtered)
            .from_clear()
            .from_subquery(classified, Entity);
        if matches!(
            group.group,
            WebTaskGroup::WaitingOnYou | WebTaskGroup::NeedsALook
        ) {
            return self
                .list_web_ranked(filtered, (&ctx, group.group), group.after, group.limit)
                .await;
        }
        let (query, skip) = apply_exact_key(filtered, ctx.exact_key, group.after.map(|p| p.number));
        let after = group.after.filter(|_| !skip);
        let by_time = after.and_then(|p| p.time.map(|time| (time, p.number)));
        let rows = match group.group {
            WebTaskGroup::Planned => planned_order(query, after.map(|p| (p.agent, p.number))),
            WebTaskGroup::Working => newest_first(query, Column::LastActivityAt, by_time)?,
            _ => newest_first(query, Column::StateChangedAt, by_time)?,
        }
        .limit(group.limit)
        .all(self.connection)
        .await?;
        Ok(rows
            .into_iter()
            .map(|task| {
                WebGroupTask::builder()
                    .task(task)
                    .rank(0)
                    .time(None)
                    .build()
            })
            .collect())
    }

    async fn list_web_ranked(
        &self,
        filtered: Select<Entity>,
        (ctx, group): (&WebGroupCtx<'_>, WebTaskGroup),
        after: Option<&WebGroupPosition>,
        limit: u64,
    ) -> Result<Vec<WebGroupTask>, DbErr> {
        let mut filtered = filtered;
        let (rank_col, wait_at) = match group {
            WebTaskGroup::WaitingOnYou => (Expr::val(0i32), ctx.waiting_on_you_wait_at()),
            _ => (Expr::col(Alias::new("rank")), ctx.needs_a_look_wait_at()),
        };
        let mut ranked = Query::select();
        let inner = QuerySelect::query(&mut filtered)
            .column(Alias::new("rank"))
            .clone();
        ranked
            .columns(Column::iter())
            .expr_as(rank_col, Alias::new("rank"))
            .expr_as(wait_at, Alias::new("wait_at"))
            .from_subquery(inner, Entity);
        let mut outer = Entity::find().limit(limit);
        QuerySelect::query(&mut outer)
            .from_clear()
            .from_subquery(ranked, Entity);
        let (mut outer, skip) = apply_exact_key(outer, ctx.exact_key, after.map(|p| p.number));
        let after = after.filter(|_| !skip);
        if let Some(a) = after
            && let Some(time) = a.time
        {
            let (r, w) = (
                Expr::col(Alias::new("rank")),
                Expr::col(Alias::new("wait_at")),
            );
            let tie = w.clone().eq(time).and(Column::Number.gt(a.number));
            outer = outer.filter(
                r.clone()
                    .gt(a.rank)
                    .or(r.eq(a.rank).and(w.gt(time).or(tie))),
            );
        }
        let rows = outer
            .column_as(Expr::col(Alias::new("rank")), "rank")
            .column_as(Expr::col(Alias::new("wait_at")), "wait_at")
            .order_by_asc(Expr::col(Alias::new("rank")))
            .order_by_asc(Expr::col(Alias::new("wait_at")))
            .order_by_asc(Column::Number)
            .into_model::<WebRankedRow>()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                WebGroupTask::builder()
                    .task(row.task)
                    .rank(row.rank)
                    .time(Some(row.wait_at.timestamp_micros()))
                    .build()
            })
            .collect())
    }

    async fn list_special_group(
        &self,
        query: Select<Entity>,
        group: GroupQuery<'_>,
    ) -> Result<Vec<GroupTask>, DbErr> {
        if group.group == TaskGroup::WaitingOnPeople {
            return Ok(waiting_order(
                query,
                group.reader,
                group.after,
                self.snapshot
                    .as_ref()
                    .ok_or_else(|| DbErr::Custom("Task snapshot required".into()))?,
            )?
            .into_model::<WaitingGroupTask>()
            .all(self.connection)
            .await?
            .into_iter()
            .map(|row| GroupTask {
                task: row.task,
                flag: row.flag,
                time: None,
            })
            .collect());
        }
        if group.group == TaskGroup::Returned {
            return Ok(returned_order(query, group.reader, group.after)?
                .into_model::<ReturnedGroupTask>()
                .all(self.connection)
                .await?
                .into_iter()
                .map(|row| GroupTask {
                    task: row.task,
                    flag: row.flag,
                    time: Some(row.review_changed_at.timestamp_micros()),
                })
                .collect());
        }
        Ok(to_review_order(query, group.reader, group.after)?
            .into_model::<ReviewGroupTask>()
            .all(self.connection)
            .await?
            .into_iter()
            .map(|row| GroupTask {
                task: row.task,
                flag: row.flag,
                time: Some(row.asked_at.timestamp_micros()),
            })
            .collect())
    }

    /// Stores only the first opening of a failed task by its sponsor.
    pub async fn mark_sponsor_opened(
        &self,
        (tenant, task): (Uuid, Uuid),
        person: Uuid,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::SponsorOpenedAt, Expr::value(at))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(task))
            .filter(Column::PersonId.eq(person))
            .filter(Column::State.eq("failed"))
            .filter(Column::SponsorOpenedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn lock_by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        self.lock_by_id_with(id, LockType::Update).await
    }

    pub async fn lock_by_id_with(&self, id: &str, lock: LockType) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let query = self.query().filter(Column::Id.eq(id));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(lock)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        let row = model.insert(self.connection).await?;
        SearchNameRepository(self.connection).insert(&row).await?;
        Ok(row)
    }

    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<Vec<Model>, DbErr> {
        let rows = Entity::insert_many(models)
            .exec_with_returning(self.connection)
            .await?;
        SearchNameRepository(self.connection)
            .insert_many(&rows)
            .await?;
        Ok(rows)
    }

    pub async fn end_departed_tasks(
        &self,
        reasons: &BTreeMap<&StoredReason, Vec<Uuid>>,
        model: ActiveModel,
        return_to_planner: bool,
    ) -> Result<(), DbErr> {
        if reasons.is_empty() {
            return Ok(());
        }
        for batch in super::reason_batches(reasons) {
            let mut query = Entity::update_many()
                .set(model.clone())
                .col_expr(
                    Column::StateReason,
                    super::grouped_reason(Column::Id, Column::StateReason, &batch, |reason| {
                        reason.columns().0.into()
                    }),
                )
                .col_expr(
                    Column::StateReasonCode,
                    super::grouped_reason(Column::Id, Column::StateReasonCode, &batch, |reason| {
                        reason.columns().1.into()
                    }),
                )
                .col_expr(
                    Column::StateReasonValues,
                    super::grouped_reason(
                        Column::Id,
                        Column::StateReasonValues,
                        &batch,
                        |reason| reason.columns().2.into(),
                    ),
                )
                .filter(Column::Id.is_in(batch.values().flatten().copied()));
            if return_to_planner {
                query = query.col_expr(Column::PersonId, Expr::col(Column::PlannerPersonId));
            }
            query.exec(self.connection).await?;
        }
        Ok(())
    }

    pub async fn cancel_tasks(&self, ids: &[Uuid], model: ActiveModel) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .set(model)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn update(&self, mut model: ActiveModel) -> Result<Model, DbErr> {
        if (model.title.is_set() || model.result_headline.is_set())
            && let Some(title) = model.title.try_as_ref()
        {
            let headline = model
                .result_headline
                .try_as_ref()
                .and_then(Option::as_deref);
            model.text_folded = Set(folded_text([Some(title.as_str()), headline]));
        }
        let row = model.update(self.connection).await?;
        SearchNameRepository(self.connection).rename(&row).await?;
        Ok(row)
    }

    pub async fn deletion_dependents(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        id: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        let dependents = |link: Column| {
            Query::select()
                .column(Column::Id)
                .from(Entity)
                .and_where(Column::TenantId.eq(tenant_id))
                .and_where(Column::SpaceId.eq(space_id))
                .and_where(link.eq(id))
                .to_owned()
        };
        let mut query = dependents(Column::ParentId);
        query.union(UnionType::All, dependents(Column::CancelOf));
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| row.try_get_by_index(0))
            .collect()
    }

    pub async fn delete(&self, tenant_id: Uuid, id: Uuid) -> Result<(), DbErr> {
        for column in [Column::ParentId, Column::CancelOf] {
            Entity::update_many()
                .col_expr(column, Expr::value(Option::<Uuid>::None))
                .filter(column.eq(id))
                .exec(self.connection)
                .await?;
        }
        TaskBlockerRepository::builder()
            .connection(self.connection)
            .tenant_id(tenant_id)
            .build()
            .delete_for_task(id)
            .await?;
        TaskGoalHistoryRepository::builder()
            .connection(self.connection)
            .tenant_id(tenant_id)
            .build()
            .delete_for_task(id)
            .await?;
        TaskKnowledgeRepository::builder()
            .connection(self.connection)
            .tenant_id(tenant_id)
            .build()
            .delete_for_task(id)
            .await?;
        super::GoalPlanRepository::builder()
            .connection(self.connection)
            .build()
            .delete_task_references(id)
            .await?;
        let rows = Entity::delete_many()
            .filter(Column::Id.eq(id))
            .exec_with_returning(self.connection)
            .await?;
        let records = rows
            .iter()
            .map(|row| (row.tenant_id, row.id))
            .collect::<Vec<_>>();
        SearchNameRepository(self.connection)
            .remove(NameKind::Task, &records)
            .await
    }

    pub async fn visible_by_random_id(
        &self,
        tenant: Uuid,
        reader: Uuid,
        task_id: &str,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let Some(random_id) = decode_task_id(task_id) else {
            return Ok(None);
        };
        let row = visible_task_query(tenant, reader, self.token_space)
            .filter(Column::RandomId.eq(random_id))
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }

    pub async fn visible_by_key_number(
        &self,
        tenant: Uuid,
        reader: Uuid,
        number: i64,
    ) -> Result<Vec<(Model, space::Model)>, DbErr> {
        let rows = visible_task_query(tenant, reader, self.token_space)
            .filter(Column::Number.eq(number))
            .limit(2)
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(task, space)| space.map(|space| (task, space)))
            .collect())
    }

    pub async fn latest_live_numbers_for_agents(
        &self,
        tenant: Uuid,
        reader: Uuid,
        agents: &[Uuid],
    ) -> Result<HashMap<Uuid, i64>, DbErr> {
        if agents.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = visible_task_query(tenant, reader, self.token_space)
            .filter(
                Condition::any()
                    .add(Column::Holder.is_in(agents.iter().copied()))
                    .add(Column::AgentId.is_in(agents.iter().copied())),
            )
            .filter(Column::State.is_in(["working", "waiting"]))
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await?;
        let mut latest = HashMap::new();
        for (task, _) in rows {
            for agent in [task.holder, task.agent_id]
                .into_iter()
                .flatten()
                .filter(|id| agents.contains(id))
            {
                latest.entry(agent).or_insert(task.number);
            }
        }
        Ok(latest)
    }

    pub async fn latest_live_for_agent(
        &self,
        tenant: Uuid,
        reader: Uuid,
        agent: Uuid,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let row = visible_task_query(tenant, reader, self.token_space)
            .filter(agent_task_condition(agent))
            .filter(Column::State.is_in(["working", "waiting"]))
            .order_by_desc(Column::LastActivityAt)
            .order_by_desc(Column::Id)
            .limit(1)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }

    pub async fn latest_for_follow_up(
        &self,
        tenant: Uuid,
        reader: Uuid,
        agent: Uuid,
    ) -> Result<Option<(Model, space::Model)>, DbErr> {
        let live_rank = CaseStatement::new()
            .case(
                Expr::col((Entity, Column::State)).is_in(["working", "waiting"]),
                1,
            )
            .finally(0);
        let row = visible_task_query(tenant, reader, self.token_space)
            .filter(agent_task_condition(agent))
            .filter(Column::State.is_in(["working", "waiting", "done", "failed", "canceled"]))
            .order_by(
                Func::coalesce([
                    Expr::col((Entity, Column::EndedAt)),
                    Expr::col((Entity, Column::LastActivityAt)),
                ]),
                Order::Desc,
            )
            .order_by(Expr::expr(live_rank), Order::Desc)
            .order_by_desc(Column::Id)
            .limit(1)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(task, space)| space.map(|space| (task, space))))
    }
}

fn visible_task_query(
    tenant: Uuid,
    reader: Uuid,
    token_space: Option<Uuid>,
) -> sea_orm::SelectTwo<Entity, space::Entity> {
    Entity::find()
        .find_also_related(space::Entity)
        .filter(space::Column::TenantId.eq(tenant))
        .filter(Column::SpaceId.in_subquery(reader_spaces_within(reader, token_space)))
}

fn agent_task_condition(agent: Uuid) -> Condition {
    Condition::any()
        .add(Column::Holder.eq(agent))
        .add(Column::AgentId.eq(agent))
}

fn task_hold_coverage() -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(hold::Entity)
        .and_where(
            Expr::col((hold::Entity, hold::Column::TenantId)).equals((Entity, Column::TenantId)),
        )
        .and_where(
            hold::Column::SpaceId
                .is_null()
                .or(Expr::col((hold::Entity, hold::Column::SpaceId))
                    .equals((Entity, Column::SpaceId))),
        )
        .to_owned()
}

fn working_lapse_due(
    coverage: SelectStatement,
    now: DateTimeWithTimeZone,
    grace: Duration,
    backend: DbBackend,
) -> Result<Expr, DbErr> {
    let grace = chrono::Duration::from_std(grace).map_err(|e| DbErr::Type(e.to_string()))?;
    let lapse = Expr::col((Entity, Column::ClaimLapsesAt));
    let start = Expr::col((hold::Entity, hold::Column::StartedAt));
    let end = Expr::col((hold::Entity, hold::Column::EndedAt));
    let restarted = coverage
        .clone()
        .and_where(hold::Column::EndedAt.lte(now))
        .and_where(
            end.clone()
                .gt(Expr::col((Entity, Column::ClaimLeaseStartedAt))),
        )
        .and_where(start.clone().lt(lapse.clone()))
        .to_owned();
    let elapsed = elapsed_seconds(backend, start.clone(), lapse.clone()).add(elapsed_seconds(
        backend,
        Expr::val(now),
        end,
    ));
    let paused = coverage
        .clone()
        .and_where(start.gte(lapse))
        .and_where(hold::Column::EndedAt.lte(now))
        .and_where(elapsed.lt(grace.as_seconds_f64() - 0.0005))
        .to_owned();
    Ok(Column::State.eq("working").and(
        Expr::exists(restarted).or(Column::ClaimLapsesAt.lte(now).and(
            Column::ClaimLapsedAt.is_null().or(Column::ClaimLapsedAt
                .lte(now - grace)
                .and(Expr::exists(paused).not())),
        )),
    ))
}

fn elapsed_seconds(backend: DbBackend, to: Expr, from: Expr) -> Expr {
    if backend == DbBackend::Postgres {
        return Func::cust(Alias::new("date_part"))
            .arg("epoch")
            .arg(to.sub(from))
            .into();
    }
    let epoch = |time| Expr::expr(Func::cust(Alias::new("unixepoch")).arg(time).arg("subsec"));
    epoch(to).sub(epoch(from))
}

fn waiting_lapse_pick(db_now: DateTime<Utc>) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::FromTaskId)).equals((Entity, Column::Id)),
        )
        .and_where(request::Column::Status.eq("pending"))
        .and_where(request::Column::Blocking.eq(true))
        .and_where(request::Column::HostKind.is_null())
        .and_where(
            request::Column::Id.in_subquery(super::request_hold::expired_holds(
                db_now,
                &PickDeadlines::default(),
                "pick",
            )),
        )
        .to_owned()
}

fn waiting_order(
    mut query: Select<Entity>,
    reader: Uuid,
    after: Option<&GroupPosition>,
    snapshot: &TaskSnapshot,
) -> Result<Select<Entity>, DbErr> {
    let waiting = Query::select()
        .expr(Expr::val(1))
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::FromTaskId)).equals((Entity, Column::Id)),
        )
        .and_where(request::Column::Kind.is_in(["question", "approval"]))
        .and_where(
            Expr::expr(effective_request_status(snapshot.db_now, &snapshot.picks)).eq("pending"),
        )
        .and_where(request::Column::Blocking.eq(true))
        .and_where(Expr::expr(effective_waits_on(snapshot.db_now, &snapshot.picks)).eq(reader))
        .take();
    let mine: Expr = CaseStatement::new()
        .case(Expr::exists(waiting), 1)
        .finally(0)
        .into();
    if let Some(after) = after
        && let Some(time) = after.time
    {
        query = query.filter(
            Condition::any().add(mine.clone().lt(after.flag)).add(
                Condition::all().add(mine.clone().eq(after.flag)).add(
                    Condition::any().add(Column::StateChangedAt.gt(time)).add(
                        Condition::all()
                            .add(Column::StateChangedAt.eq(time))
                            .add(Column::Number.gt(after.number)),
                    ),
                ),
            ),
        );
    }
    Ok(query
        .column_as(mine, "flag")
        .order_by_desc(Expr::col(Alias::new("flag")))
        .order_by_asc(Column::StateChangedAt)
        .order_by_asc(Column::Number))
}

fn to_review_order(
    query: Select<Entity>,
    reader: Uuid,
    after: Option<&GroupPosition>,
) -> Result<Select<Entity>, DbErr> {
    let mine_subquery = Query::select()
        .expr(Expr::val(1))
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::FromTaskId)).equals((Entity, Column::Id)),
        )
        .and_where(request::Column::Kind.eq("result"))
        .and_where(request::Column::Status.eq("pending"))
        .and_where(request::Column::WaitsOn.eq(reader))
        .take();
    let mine: Expr = CaseStatement::new()
        .case(Expr::exists(mine_subquery), 1)
        .finally(0)
        .into();
    let asked_at: SimpleExpr = SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(request::Column::CreatedAt)
                .from(request::Entity)
                .and_where(
                    Expr::col((request::Entity, request::Column::FromTaskId))
                        .equals((Entity, Column::Id)),
                )
                .and_where(request::Column::Kind.eq("result"))
                .and_where(request::Column::Status.eq("pending"))
                .limit(1)
                .take()
                .into(),
        ),
    );
    flagged_time_order(query, mine, asked_at, "asked_at", after)
}

fn returned_order(
    query: Select<Entity>,
    reader: Uuid,
    after: Option<&GroupPosition>,
) -> Result<Select<Entity>, DbErr> {
    let mine: Expr = CaseStatement::new()
        .case(Column::PersonId.eq(reader), 1)
        .finally(0)
        .into();
    let returned_at = returned_at_expr();
    flagged_time_order(query, mine, returned_at, "review_changed_at", after)
}

fn returned_at_expr() -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(task_result::Column::ReviewChangedAt)
                .from(task_result::Entity)
                .and_where(
                    Expr::col((task_result::Entity, task_result::Column::TaskId))
                        .equals((Entity, Column::Id)),
                )
                .and_where(
                    Expr::col((task_result::Entity, task_result::Column::Version))
                        .equals((Entity, Column::ResultVersion)),
                )
                .and_where(
                    Expr::col((task_result::Entity, task_result::Column::CheckpointId)).is_null(),
                )
                .limit(1)
                .take()
                .into(),
        ),
    )
}

fn flagged_time_order(
    mut query: Select<Entity>,
    mine: Expr,
    time_expr: SimpleExpr,
    alias: &'static str,
    after: Option<&GroupPosition>,
) -> Result<Select<Entity>, DbErr> {
    if let Some(after) = after
        && let Some(time) = after.time
    {
        query = query.filter(
            Condition::any().add(mine.clone().lt(after.flag)).add(
                Condition::all().add(mine.clone().eq(after.flag)).add(
                    Condition::any()
                        .add(Expr::expr(time_expr.clone()).gt(time))
                        .add(
                            Condition::all()
                                .add(Expr::expr(time_expr.clone()).eq(time))
                                .add(Column::Number.gt(after.number)),
                        ),
                ),
            ),
        );
    }
    Ok(query
        .column_as(mine, "flag")
        .column_as(time_expr, alias)
        .order_by_desc(Expr::col(Alias::new("flag")))
        .order_by_asc(Expr::col(Alias::new(alias)))
        .order_by_asc(Column::Number))
}

fn planned_order(mut query: Select<Entity>, after: Option<(Option<Uuid>, i64)>) -> Select<Entity> {
    let owner_agent: Expr = Func::coalesce([
        Expr::col(Column::PlannerAgentId),
        Expr::col(Column::AgentId),
    ])
    .into();
    if let Some((agent, number)) = after {
        let condition = match agent {
            Some(agent) => Condition::any()
                .add(owner_agent.clone().is_null())
                .add(owner_agent.clone().gt(agent))
                .add(
                    Condition::all()
                        .add(owner_agent.clone().eq(agent))
                        .add(Column::Number.gt(number)),
                ),
            None => Condition::all()
                .add(owner_agent.clone().is_null())
                .add(Column::Number.gt(number)),
        };
        query = query.filter(condition);
    }
    let unplanned: Expr = CaseStatement::new()
        .case(owner_agent.clone().is_null(), 1)
        .finally(0)
        .into();
    query
        .order_by_asc(unplanned)
        .order_by_asc(owner_agent)
        .order_by_asc(Column::Number)
}

fn newest_first(
    mut query: Select<Entity>,
    column: Column,
    after: Option<(DateTimeWithTimeZone, i64)>,
) -> Result<Select<Entity>, DbErr> {
    if let Some((time, number)) = after {
        query = query.filter(
            Condition::any().add(column.lt(time)).add(
                Condition::all()
                    .add(column.eq(time))
                    .add(Column::Number.lt(number)),
            ),
        );
    }
    Ok(query.order_by_desc(column).order_by_desc(Column::Number))
}

// Leave room for membership, party and cursor parameters on SQLite.
const NAMESPACE_SPACE_BATCH: usize = 500;

fn namespace_query(select: Select<Entity>, query: &NamespaceTaskQuery<'_>) -> Select<Entity> {
    let select = select
        .join(JoinType::InnerJoin, Relation::Space.def())
        .filter(space::Column::TenantId.eq(stored_id(query.tenant_id)))
        .filter(Column::SpaceId.in_subquery(readable_spaces_subquery(
            query.person_id,
            query.agent_id,
            query.token_space,
        )))
        .filter(Column::PersonId.eq(stored_id(query.person_id)));
    let mut open = Condition::all().add(Column::State.is_in(["working", "waiting"]));
    if let Some(holder) = query.holder {
        open = open.add(Column::Holder.eq(holder));
    }
    let mut listed = Condition::any().add(open);
    if !query.sent_back.is_empty() {
        let standing = task_result::Column::ReviewState.is_in(["changes_requested", "declined"]);
        listed = listed.add(
            Condition::all()
                .add(Column::Id.is_in(query.sent_back.iter().copied()))
                .add(Column::State.eq("done"))
                .add(result_state_exists(standing)),
        );
    }
    select.filter(listed)
}

fn apply_exact_key(
    mut query: Select<Entity>,
    exact_key: Option<i64>,
    after_number: Option<i64>,
) -> (Select<Entity>, bool) {
    let Some(number) = exact_key else {
        return (query, false);
    };
    if after_number.is_some() {
        query = query.filter(Column::Number.ne(number));
    } else {
        let exact_first: Expr = CaseStatement::new()
            .case(Column::Number.eq(number), 0)
            .finally(1)
            .into();
        query = query.order_by_asc(exact_first);
    }
    (query, after_number == Some(number))
}

fn task_key_number(keyword: &str) -> Option<i64> {
    parse_key(KeyKind::Task, &keyword.trim().to_ascii_uppercase())
}

fn keyword_match(backend: DbBackend, keyword: &str) -> Condition {
    let mut condition = Condition::any()
        .add(folded_condition(
            backend,
            keyword,
            [(Entity, Column::TextFolded).into_column_ref()],
        ))
        .add(result_keyword_exists(backend, keyword));
    if let Some(number) = task_key_number(keyword) {
        condition = condition.add(Column::Number.eq(number));
    }
    condition
}

fn result_keyword_exists(backend: DbBackend, keyword: &str) -> SimpleExpr {
    let result_matches = Condition::any()
        .add(folded_condition(
            backend,
            keyword,
            [(task_result::Entity, task_result::Column::TextFolded).into_column_ref()],
        ))
        .add(result_child_exists::<task_result_decision::Entity>(
            backend,
            keyword,
            task_result_decision::Column::TaskResultId,
            task_result_decision::Column::TextFolded,
        ))
        .add(result_child_exists::<task_verified_item::Entity>(
            backend,
            keyword,
            task_verified_item::Column::TaskResultId,
            task_verified_item::Column::TextFolded,
        ))
        .add(result_child_exists::<task_result_open_note::Entity>(
            backend,
            keyword,
            task_result_open_note::Column::TaskResultId,
            task_result_open_note::Column::TextFolded,
        ));
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(task_result::Entity)
            .and_where(
                Expr::col((task_result::Entity, task_result::Column::TaskId))
                    .equals((Entity, Column::Id)),
            )
            .and_where(
                Expr::col((task_result::Entity, task_result::Column::CheckpointId)).is_null(),
            )
            .cond_where(result_matches)
            .to_owned(),
    )
}

fn result_child_exists<E>(
    backend: DbBackend,
    keyword: &str,
    result_col: E::Column,
    text_col: E::Column,
) -> SimpleExpr
where
    E: EntityTrait,
    E::Column: IntoColumnRef,
{
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(E::default())
            .and_where(
                Expr::col((E::default(), result_col))
                    .equals((task_result::Entity, task_result::Column::Id)),
            )
            .cond_where(folded_condition(
                backend,
                keyword,
                [(E::default(), text_col).into_column_ref()],
            ))
            .to_owned(),
    )
}

fn open_result_request() -> SimpleExpr {
    let subquery = Query::select()
        .expr(Expr::val(1))
        .from(request::Entity)
        .and_where(
            Expr::col((request::Entity, request::Column::FromTaskId)).equals((Entity, Column::Id)),
        )
        .and_where(request::Column::Kind.eq("result"))
        .and_where(request::Column::Status.eq("pending"))
        .take();
    Expr::exists(subquery)
}

fn result_state_exists(condition: SimpleExpr) -> SimpleExpr {
    let subquery = Query::select()
        .expr(Expr::val(1))
        .from(task_result::Entity)
        .and_where(
            Expr::col((task_result::Entity, task_result::Column::TaskId))
                .equals((Entity, Column::Id)),
        )
        .and_where(
            Expr::col((task_result::Entity, task_result::Column::Version))
                .equals((Entity, Column::ResultVersion)),
        )
        .and_where(Expr::col((task_result::Entity, task_result::Column::CheckpointId)).is_null())
        .and_where(condition)
        .take();
    Expr::exists(subquery)
}

fn returned_result() -> SimpleExpr {
    result_state_exists(task_result::Column::ReviewState.eq("changes_requested"))
}

fn unreviewed_result() -> SimpleExpr {
    result_state_exists(task_result::Column::ReviewState.ne("unreviewed")).not()
}

fn group_expression() -> SimpleExpr {
    Expr::case(
        Column::State.eq("working").and(Column::Quiet.eq(true)),
        "failed_or_quiet",
    )
    .case(Column::State.eq("failed"), "failed_or_quiet")
    .case(Column::State.eq("waiting"), "waiting_on_people")
    .case(Column::State.eq("done").and(returned_result()), "returned")
    .case(
        Column::State
            .eq("done")
            .and(unreviewed_result())
            .and(open_result_request()),
        "to_review",
    )
    .finally(Expr::col(Column::State))
    .into()
}

impl<C: ConnectionTrait> TaskRepository<'_, C> {
    pub async fn under_goal(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        self.query()
            .filter(Column::GoalId.eq(goal))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}

struct WebGroupCtx<'a> {
    snapshot: &'a TaskSnapshot,
    reader: Option<Uuid>,
    done_after: DateTimeWithTimeZone,
    exact_key: Option<i64>,
}

impl<'a> WebGroupCtx<'a> {
    fn new(
        snapshot: &'a TaskSnapshot,
        reader: Option<Uuid>,
        done_after: DateTimeWithTimeZone,
        filter: &TaskListFilter<'_>,
    ) -> Self {
        Self {
            snapshot,
            reader,
            done_after,
            exact_key: filter.keyword.and_then(task_key_number),
        }
    }

    fn open_req(&self, kind: SimpleExpr, reader: Option<Uuid>) -> SelectStatement {
        let (re, rc) = (request::Entity, request::Column::FromTaskId);
        let snap = self.snapshot;
        let mut q = Query::select();
        q.from(re)
            .and_where(Expr::col((re, rc)).equals((Entity, Column::Id)))
            .and_where(kind)
            .cond_where(held_void_scope())
            .and_where(effective_request_status(snap.db_now, &snap.picks).eq("pending"));
        if let Some(reader) = reader {
            q.and_where(Expr::expr(effective_waits_on(snap.db_now, &snap.picks)).eq(reader));
        }
        q
    }

    fn open_task_ask(&self, reader: Option<Uuid>) -> SelectStatement {
        let mut q = self.open_req(
            request::Column::Kind.is_in(["question", "approval"]),
            reader,
        );
        q.and_where(not_superseded_not_me());
        q
    }

    fn open_result_effective(&self, reader: Option<Uuid>) -> SelectStatement {
        self.open_req(request::Column::Kind.eq("result"), reader)
    }

    fn waiting_you_flag(&self) -> SimpleExpr {
        let Some(reader) = self.reader else {
            return Expr::val(0i32);
        };
        let ask = Expr::exists(
            self.open_task_ask(Some(reader))
                .expr(Expr::val(1))
                .to_owned(),
        );
        let res = Expr::exists(
            self.open_result_effective(Some(reader))
                .expr(Expr::val(1))
                .to_owned(),
        );
        let cond = Column::State
            .is_in(["planned", "working", "waiting"])
            .and(ask)
            .or(Column::State.eq("done").and(unreviewed_result()).and(res));
        Expr::case(cond, 1i32).finally(0i32).into()
    }

    fn open_blocker_from(&self) -> SelectStatement {
        let bt = Alias::new("bt");
        Query::select()
            .from(blocker::Entity)
            .join_as(
                JoinType::InnerJoin,
                Entity,
                bt.clone(),
                Expr::col((bt.clone(), Column::TenantId))
                    .equals((blocker::Entity, blocker::Column::TenantId))
                    .and(
                        Expr::col((bt.clone(), Column::SpaceId))
                            .equals((blocker::Entity, blocker::Column::SpaceId)),
                    )
                    .and(
                        Expr::col((bt.clone(), Column::Id))
                            .equals((blocker::Entity, blocker::Column::BlockedById)),
                    ),
            )
            .and_where(
                Expr::col((blocker::Entity, blocker::Column::TenantId))
                    .equals((Entity, Column::TenantId)),
            )
            .and_where(
                Expr::col((blocker::Entity, blocker::Column::SpaceId))
                    .equals((Entity, Column::SpaceId)),
            )
            .and_where(
                Expr::col((blocker::Entity, blocker::Column::TaskId)).equals((Entity, Column::Id)),
            )
            .and_where(Expr::col((bt.clone(), Column::State)).is_not_in(["done", "canceled"]))
            .and_where(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Record,
                Expr::col((bt, Column::Id)),
            )))
            .to_owned()
    }

    fn has_open_blocker(&self) -> SimpleExpr {
        Column::State
            .is_in(["planned", "working", "waiting"])
            .and(Expr::exists(
                self.open_blocker_from().expr(Expr::val(1)).to_owned(),
            ))
    }

    fn needs_a_look_rank(&self) -> SimpleExpr {
        let other_result = Expr::exists(
            self.open_result_effective(None)
                .expr(Expr::val(1))
                .to_owned(),
        );
        Expr::case(Column::State.eq("failed"), 0)
            .case(self.has_open_blocker(), 1)
            .case(Column::State.eq("working").and(Column::Quiet.eq(true)), 2)
            .case(Column::State.eq("done").and(returned_result()), 3)
            .case(
                Column::State.eq("waiting").or(Column::State
                    .eq("done")
                    .and(unreviewed_result())
                    .and(other_result)),
                4,
            )
            .finally(Option::<i32>::None)
            .into()
    }

    fn recent_done(&self) -> SimpleExpr {
        match self.exact_key {
            Some(number) => Column::StateChangedAt
                .gte(self.done_after)
                .or(Column::Number.eq(number)),
            None => Column::StateChangedAt.gte(self.done_after),
        }
    }

    fn group_from_classified(&self) -> SimpleExpr {
        let waiting = Expr::col(Alias::new("waiting_you")).eq(1i32);
        let has_rank = Expr::col(Alias::new("rank")).is_not_null();
        Expr::case(waiting, WebTaskGroup::WaitingOnYou.as_str())
            .case(has_rank, WebTaskGroup::NeedsALook.as_str())
            .case(Column::State.eq("working"), WebTaskGroup::Working.as_str())
            .case(Column::State.eq("planned"), WebTaskGroup::Planned.as_str())
            .case(
                Column::State
                    .is_in(["done", "canceled"])
                    .and(self.recent_done()),
                WebTaskGroup::Done.as_str(),
            )
            .finally(Option::<&str>::None)
            .into()
    }

    fn waiting_on_you_wait_at(&self) -> SimpleExpr {
        let ask_min = min_request_created(self.open_task_ask(self.reader));
        let res_min = min_request_created(self.open_result_effective(self.reader));
        let raw: SimpleExpr = Expr::case(Column::State.eq("done"), res_min)
            .finally(ask_min)
            .into();
        Func::coalesce([raw, Expr::col(Column::StateChangedAt)]).into()
    }

    fn needs_a_look_wait_at(&self) -> SimpleExpr {
        let blocked_at: SimpleExpr = SimpleExpr::SubQuery(
            None,
            Box::new(
                self.open_blocker_from()
                    .expr(Func::min(Expr::col((
                        blocker::Entity,
                        blocker::Column::CreatedAt,
                    ))))
                    .to_owned()
                    .into(),
            ),
        );
        let holding_min = min_request_created(holding_from(
            self.snapshot.db_now.fixed_offset(),
            &self.snapshot.picks,
        ));
        let res_min = min_request_created(self.open_result_effective(None));
        let rank4: SimpleExpr = Expr::case(Column::State.eq("done"), res_min)
            .finally(holding_min)
            .into();
        let rank = Expr::col(Alias::new("rank"));
        let changed = Expr::col(Column::StateChangedAt);
        let raw: SimpleExpr = Expr::case(rank.clone().eq(0), changed.clone())
            .case(rank.clone().eq(1), blocked_at)
            .case(rank.clone().eq(2), Expr::col(Column::LastHolderWriteAt))
            .case(rank.eq(3), returned_at_expr())
            .finally(rank4)
            .into();
        Func::coalesce([raw, changed]).into()
    }
}

fn missing_snapshot() -> DbErr {
    DbErr::Custom("Task snapshot required".into())
}

fn min_request_created(mut query: SelectStatement) -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            query
                .expr(Func::min(Expr::col((
                    request::Entity,
                    request::Column::CreatedAt,
                ))))
                .to_owned()
                .into(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use sea_orm::{DbBackend, EntityTrait, QueryFilter, QueryTrait};

    use super::{Entity, TaskListFilter};

    #[test]
    fn keyword_filter_uses_fixed_bind_parameters_with_exists_subqueries() {
        let filter = TaskListFilter {
            person_id: None,
            agent: None,
            state: None,
            own_person_id: None,
            own_agent_id: None,
            keyword: Some("needle"),
            goal: None,
            excluded: None,
        };
        for backend in [DbBackend::Sqlite, DbBackend::Postgres] {
            let statement = Entity::find()
                .filter(filter.condition(backend))
                .build(backend);
            let bind_count = statement.values.as_ref().map_or(0, |values| values.0.len());
            assert_eq!(bind_count, 9, "{backend:?}: {}", statement.sql);
            let sql = statement.sql.to_ascii_lowercase();
            assert!(sql.contains("exists("), "{sql}");
            assert!(sql.contains("space_task_result"), "{sql}");
            assert!(sql.contains("space_task_result_decision"), "{sql}");
            assert!(sql.contains("space_task_verified_item"), "{sql}");
            assert!(sql.contains("space_task_result_open_note"), "{sql}");
            assert!(!sql.contains(" in ("), "{sql}");
        }
    }
}
