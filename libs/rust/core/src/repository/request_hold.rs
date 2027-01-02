use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use sea_orm::sea_query::{CaseStatement, Expr, ExprTrait, Query, SelectStatement, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, JoinType,
    QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::space_hold::{HoldClock, hold_history, space_intervals};
use crate::domain::space_hold::{EffectivePick, Episode, HoldEpisodes, effective_pick_deadline};
use crate::entity::space_request_hold::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    space_hold as space_pause, space_knowledge_proposal as proposal,
    space_person_request as request, space_request_attachment_span as span,
    space_request_relay as relay, space_task as task,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestHoldRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedPick {
    pub hold: Model,
    pub effective: EffectivePick,
    pub scope_held: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PickDeadlines {
    deadlines: BTreeMap<Uuid, Option<DateTime<Utc>>>,
    reopened_gates: BTreeMap<Uuid, Option<Uuid>>,
}

impl PickDeadlines {
    pub fn with_reopened_gates(mut self, reopened_gates: BTreeMap<Uuid, Option<Uuid>>) -> Self {
        self.reopened_gates = reopened_gates;
        self
    }

    pub fn deadline_sql(&self) -> SimpleExpr {
        let stored = Expr::col((Entity, Column::DeadlineAt));
        if self.deadlines.is_empty() {
            return stored;
        }
        let mut cases = CaseStatement::new();
        for (&id, &deadline) in &self.deadlines {
            cases = cases.case(Column::Id.eq(id), deadline);
        }
        cases.finally(stored).into()
    }

    fn from_resolved(picks: impl IntoIterator<Item = ResolvedPick>) -> Self {
        Self {
            deadlines: picks
                .into_iter()
                .filter_map(|pick| {
                    let deadline = match pick.effective {
                        EffectivePick::Frozen { .. } => None,
                        EffectivePick::Unfrozen {
                            effective_deadline, ..
                        } => Some(effective_deadline),
                    };
                    (deadline != Some(pick.hold.deadline_at.to_utc()))
                        .then_some((pick.hold.id, deadline))
                })
                .collect(),
            reopened_gates: BTreeMap::new(),
        }
    }
}

impl<C: ConnectionTrait> RequestHoldRepository<'_, C> {
    /// The entries settling a held Not me on these requests may write: each declined create's.
    pub async fn held_void_entries(&self, requests: &[Uuid]) -> Result<BTreeSet<Uuid>, DbErr> {
        if requests.is_empty() {
            return Ok(BTreeSet::new());
        }
        let decisions = held_not_me(Column::DecisionId)
            .and_where(Column::RequestId.is_in(requests.iter().copied()))
            .to_owned();
        let proposals = Query::select()
            .column(relay::Column::ProposalId)
            .from(relay::Entity)
            .and_where(relay::Column::Operation.eq("decline_knowledge"))
            .and_where(relay::Column::Id.in_subquery(decisions))
            .to_owned();
        Ok(proposal::Entity::find()
            .select_only()
            .column(proposal::Column::KnowledgeId)
            .filter(proposal::Column::Action.eq("create"))
            .filter(proposal::Column::Id.in_subquery(proposals))
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?
            .into_iter()
            .collect())
    }

    /// Requests of any status whose held Not me would put a proposal back on this entry.
    pub async fn held_void_parent_ids_for_entry(
        &self,
        entry: Uuid,
        version: Option<i64>,
    ) -> Result<Vec<Uuid>, DbErr> {
        self.held_void_parent_ids_for_entries(&BTreeSet::from([entry]), version)
            .await
    }

    /// Requests of any status whose held Not me would put a proposal back on these entries.
    pub async fn held_void_parent_ids_for_entries(
        &self,
        entries: &BTreeSet<Uuid>,
        version: Option<i64>,
    ) -> Result<Vec<Uuid>, DbErr> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        // Joins by primary key from the live holds, whatever the size of the history.
        let decision = Entity::belongs_to(relay::Entity)
            .from(Column::DecisionId)
            .to(relay::Column::Id)
            .into();
        Entity::find()
            .select_only()
            .column(Column::RequestId)
            .distinct()
            .join(JoinType::InnerJoin, decision)
            .join(
                JoinType::InnerJoin,
                relay::Relation::SpaceKnowledgeProposal.def(),
            )
            .filter(Column::State.eq("held"))
            .filter(Column::Kind.eq("not_me"))
            .filter(proposal::Column::KnowledgeId.is_in(entries.iter().copied()))
            .apply_if(version, |query, number| {
                query.filter(proposal::Column::BaseVersion.eq(number))
            })
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Requests in these spaces that the person's held Not me would reopen, whoever they wait on.
    pub async fn held_by(
        &self,
        spaces: &[Uuid],
        person: Uuid,
    ) -> Result<Vec<request::Model>, DbErr> {
        request::Entity::find()
            .filter(request::Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(request::Column::Id.in_subquery(held_not_me_by(Some(person))))
            .order_by_asc(request::Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn held_gate_approvals(&self, spaces: &[Uuid]) -> Result<Vec<request::Model>, DbErr> {
        self.held_gate_approval_rows(
            request::Entity::find().filter(request::Column::SpaceId.is_in(spaces.iter().copied())),
        )
        .await
    }

    pub async fn held_gate_approval_rows(
        &self,
        scope: Select<request::Entity>,
    ) -> Result<Vec<request::Model>, DbErr> {
        gate_approvals_with_hold(scope, held_not_me(Column::RequestId))
            .order_by_asc(request::Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn expired_not_me_gate_approvals(
        &self,
        scope: Select<request::Entity>,
        picks: &PickDeadlines,
        now: DateTime<Utc>,
    ) -> Result<Vec<request::Model>, DbErr> {
        gate_approvals_with_hold(scope, expired_holds(now, picks, "not_me"))
            .all(self.connection)
            .await
    }

    pub async fn for_requests(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.is_in(ids.iter().copied()))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await
    }
    pub async fn active(&self, request: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.eq(request))
            .filter(Column::State.eq("held"))
            .one(self.connection)
            .await
    }

    pub async fn active_for_requests(&self, ids: &[Uuid]) -> Result<BTreeMap<Uuid, Model>, DbErr> {
        if ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        Ok(Entity::find()
            .filter(Column::RequestId.is_in(ids.iter().copied()))
            .filter(Column::State.eq("held"))
            .all(self.connection)
            .await?
            .into_iter()
            .map(|row| (row.request_id, row))
            .collect())
    }
    pub async fn due(
        &self,
        now: DateTime<Utc>,
        after: Option<(DateTime<Utc>, Uuid)>,
        limit: u64,
    ) -> Result<Option<(DateTime<Utc>, Model)>, DbErr> {
        let scope = due_request_scope();
        let base = Entity::find()
            .filter(Column::State.eq("held"))
            .filter(Column::RequestId.in_subquery(request_ids(scope)))
            .filter(Column::DeadlineAt.lte(now))
            .order_by_asc(Column::DeadlineAt)
            .order_by_asc(Column::Id);
        let affected = pick_has_hold_history();
        let unaffected = seek_due(base.clone().filter(affected.clone().not()), after)
            .one(self.connection)
            .await?
            .map(|row| (row.deadline_at.to_utc(), row));
        self.due_with_history(base.filter(affected), (now, limit), after, unaffected)
            .await
    }

    async fn due_with_history(
        &self,
        base: Select<Entity>,
        (now, limit): (DateTime<Utc>, u64),
        after: Option<(DateTime<Utc>, Uuid)>,
        mut best: Option<(DateTime<Utc>, Model)>,
    ) -> Result<Option<(DateTime<Utc>, Model)>, DbErr> {
        let mut stored_after = None;
        loop {
            let mut query = seek_due(base.clone(), stored_after);
            if let Some((at, row)) = &best {
                query = query.filter(
                    Column::DeadlineAt
                        .lt(*at)
                        .or(Column::DeadlineAt.eq(*at).and(Column::Id.lt(row.id))),
                );
            }
            let rows = query.limit(limit).all(self.connection).await?;
            let Some(last) = rows.last() else {
                return Ok(best);
            };
            stored_after = Some((last.deadline_at.to_utc(), last.id));
            for (at, row) in self.settlement_candidates(rows, now).await? {
                let key = (at, row.id);
                if after.is_none_or(|after| key > after)
                    && best.as_ref().is_none_or(|(at, row)| key < (*at, row.id))
                {
                    best = Some((at, row));
                }
            }
            // Holds only move a deadline later, so the remaining stored keys cannot beat this pick.
            if best
                .as_ref()
                .is_some_and(|(at, row)| Some((*at, row.id)) <= stored_after)
            {
                return Ok(best);
            }
        }
    }

    async fn settlement_candidates(
        &self,
        rows: Vec<Model>,
        now: DateTime<Utc>,
    ) -> Result<impl Iterator<Item = (DateTime<Utc>, Model)>, DbErr> {
        let picks = self.resolve(rows, now).await?;
        let blocked: Vec<_> = picks
            .iter()
            .filter(|pick| pick.scope_held)
            .map(|pick| pick.hold.request_id)
            .collect();
        let hosts: BTreeSet<_> = if blocked.is_empty() {
            BTreeSet::new()
        } else {
            request::Entity::find()
                .filter(request::Column::Id.is_in(blocked))
                .filter(request::Column::HostKind.is_not_null())
                .select_only()
                .column(request::Column::Id)
                .into_tuple::<Uuid>()
                .all(self.connection)
                .await?
                .into_iter()
                .collect()
        };
        Ok(picks.into_iter().filter_map(move |pick| {
            let at = pick.effective.expired_at()?;
            (!hosts.contains(&pick.hold.request_id)).then_some((at, pick.hold))
        }))
    }

    pub async fn resolve(
        &self,
        rows: Vec<Model>,
        now: DateTime<Utc>,
    ) -> Result<Vec<ResolvedPick>, DbErr> {
        let Some(since) = rows.iter().map(|row| row.created_at.to_utc()).min() else {
            return Ok(Vec::new());
        };
        let detached = span::Column::DbDetachedAt;
        let ids = rows
            .iter()
            .filter(|row| row.space_id.is_none())
            .map(|row| row.request_id)
            .collect::<BTreeSet<_>>();
        let spans = if ids.is_empty() {
            Vec::new()
        } else {
            span::Entity::find()
                .filter(span::Column::RequestId.is_in(ids))
                .filter(detached.is_null().or(detached.gt(since)))
                .all(self.connection)
                .await?
        };
        let history = hold_history(
            self.connection,
            rows.iter().map(|row| row.tenant_id).collect(),
            rows.iter()
                .filter_map(|row| row.space_id)
                .chain(spans.iter().map(|span| span.space_id))
                .collect(),
            since,
            HoldClock::Database,
        )
        .await?;
        Ok(rows
            .into_iter()
            .map(|hold| resolve_pick(hold, &history, &spans, now))
            .collect())
    }

    async fn resolve_scope(
        &self,
        scope: Select<request::Entity>,
        now: DateTime<Utc>,
    ) -> Result<Vec<ResolvedPick>, DbErr> {
        let rows = Entity::find()
            .filter(Column::RequestId.in_subquery(request_ids(scope)))
            .filter(Column::State.eq("held"))
            .filter(Column::DeadlineAt.lte(now))
            .filter(pick_has_hold_history())
            .all(self.connection)
            .await?;
        self.resolve(rows, now).await
    }

    pub async fn deadlines(
        &self,
        scope: Select<request::Entity>,
        now: DateTime<Utc>,
    ) -> Result<PickDeadlines, DbErr> {
        Ok(PickDeadlines::from_resolved(
            self.resolve_scope(scope, now).await?,
        ))
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}

pub(crate) fn task_request_scope(
    tasks: Select<task::Entity>,
    blocking_only: bool,
) -> Select<request::Entity> {
    let ids = QuerySelect::query(&mut tasks.select_only().column(task::Column::Id))
        .clear_order_by()
        .to_owned();
    let mut scope = request::Entity::find()
        .filter(request::Column::FromTaskId.in_subquery(ids))
        .filter(held_void_scope());
    if blocking_only {
        scope = scope.filter(request::Column::Blocking.eq(true));
    }
    scope
}

fn gate_approvals_with_hold(
    scope: Select<request::Entity>,
    holds: SelectStatement,
) -> Select<request::Entity> {
    scope
        .filter(request::Column::Kind.eq("approval"))
        .filter(request::Column::Gate.is_not_null())
        .filter(request::Column::Status.eq("resolved"))
        .filter(request::Column::Id.in_subquery(holds))
}

fn resolve_pick(
    hold: Model,
    history: &[space_pause::Model],
    spans: &[span::Model],
    now: DateTime<Utc>,
) -> ResolvedPick {
    let episodes = if let Some(space) = hold.space_id {
        HoldEpisodes::new(
            space_intervals(history, hold.tenant_id, space, HoldClock::Database).collect(),
        )
    } else {
        HoldEpisodes::new(
            spans
                .iter()
                .filter(|span| span.request_id == hold.request_id)
                .flat_map(|span| {
                    space_intervals(history, span.tenant_id, span.space_id, HoldClock::Database)
                        .map(|episode| attached_interval(episode, span))
                })
                .collect(),
        )
    };
    let effective = effective_pick_deadline(
        &episodes,
        hold.created_at.to_utc(),
        hold.deadline_at.to_utc(),
        now,
    );
    ResolvedPick {
        hold,
        effective,
        scope_held: episodes.is_held(),
    }
}

fn attached_interval((start, end): Episode, span: &span::Model) -> Episode {
    let end = match (end, span.db_detached_at) {
        (Some(end), Some(detach)) => Some(Ord::min(end, detach.to_utc())),
        (end, detach) => end.or(detach.map(|at| at.to_utc())),
    };
    (Ord::max(start, span.db_attached_at.to_utc()), end)
}

fn seek_due(query: Select<Entity>, after: Option<(DateTime<Utc>, Uuid)>) -> Select<Entity> {
    if let Some((at, id)) = after {
        return query.filter(
            Column::DeadlineAt
                .gt(at)
                .or(Column::DeadlineAt.eq(at).and(Column::Id.gt(id))),
        );
    }
    query
}

fn pick_has_hold_history() -> Expr {
    let pick_space = Expr::col((Entity, Column::SpaceId));
    let hold_space = Expr::col((space_pause::Entity, space_pause::Column::SpaceId));
    let hold_end = Expr::col((space_pause::Entity, space_pause::Column::DbEndedAt));
    let attached = Query::select()
        .expr(Expr::val(1))
        .from(span::Entity)
        .and_where(
            Expr::col((span::Entity, span::Column::RequestId)).equals((Entity, Column::RequestId)),
        )
        .and_where(
            hold_space.clone().is_null().or(hold_space
                .clone()
                .equals((span::Entity, span::Column::SpaceId))),
        )
        .and_where(
            hold_end.clone().is_null().or(hold_end
                .clone()
                .gt(Expr::col((span::Entity, span::Column::DbAttachedAt)))),
        )
        .to_owned();
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(space_pause::Entity)
            .and_where(
                Expr::col((space_pause::Entity, space_pause::Column::TenantId))
                    .equals((Entity, Column::TenantId)),
            )
            .and_where(
                hold_end
                    .clone()
                    .is_null()
                    .or(hold_end.gt(Expr::col((Entity, Column::CreatedAt)))),
            )
            .and_where(
                pick_space
                    .clone()
                    .is_not_null()
                    .and(
                        hold_space
                            .clone()
                            .is_null()
                            .or(hold_space.equals((Entity, Column::SpaceId))),
                    )
                    .or(pick_space.is_null().and(Expr::exists(attached))),
            )
            .to_owned(),
    )
}

fn due_request_scope() -> Select<request::Entity> {
    request::Entity::find()
        .filter(held_void_scope())
        .filter(request::Column::TenantId.in_subquery(super::tenant::live_tenant_ids()))
        .filter(
            request::Column::SpaceId
                .is_null()
                .or(request::Column::SpaceId.in_subquery(super::space::active_space_ids())),
        )
}

fn request_ids(scope: Select<request::Entity>) -> SelectStatement {
    QuerySelect::query(&mut scope.select_only().column(request::Column::Id))
        .clear_order_by()
        .to_owned()
}

fn held_not_me(column: Column) -> SelectStatement {
    Query::select()
        .column(column)
        .from(Entity)
        .and_where(Column::State.eq("held"))
        .and_where(Column::Kind.eq("not_me"))
        .to_owned()
}

pub(super) fn held_not_me_requests() -> SelectStatement {
    held_not_me(Column::RequestId)
}

/// Request ids this person's held Not me names.
pub(super) fn held_not_me_by(person: Option<Uuid>) -> SelectStatement {
    held_not_me(Column::RequestId)
        .and_where(Column::HolderPersonId.eq(person))
        .to_owned()
}

/// Requests a hold can still change: pending ones, and resolved ones a held Not me can reopen.
pub(crate) fn held_void_scope() -> Condition {
    Condition::any()
        .add(request::Column::Status.eq("pending"))
        .add(request::Column::Id.in_subquery(held_not_me(Column::RequestId)))
}

pub(super) fn is_not_erased_question() -> SimpleExpr {
    Expr::col((request::Entity, request::Column::Kind))
        .eq("question")
        .and(Expr::col((request::Entity, request::Column::WordsRemoved)).eq(true))
        .not()
}

pub(super) fn expired_holds(
    now: DateTime<Utc>,
    picks: &PickDeadlines,
    kind: &str,
) -> SelectStatement {
    let mut query = Query::select()
        .column(Column::RequestId)
        .from(Entity)
        .and_where(Column::State.eq("held"))
        .and_where(Column::Kind.eq(kind))
        .and_where(Expr::expr(picks.deadline_sql()).lte(now))
        .to_owned();
    if kind == "pick" {
        query.and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(request::Entity)
                .and_where(
                    Expr::col((request::Entity, request::Column::Id))
                        .equals((Entity, Column::RequestId)),
                )
                .and_where(is_not_erased_question())
                .to_owned(),
        ));
    }
    query
}

/// Decisions a due Not me has voided before its hold settles.
pub(super) fn due_voided_decisions(now: DateTime<Utc>, picks: &PickDeadlines) -> SelectStatement {
    let mut query = expired_holds(now, picks, "not_me");
    query.clear_selects().column(Column::DecisionId);
    query
}

fn id_is_in(rows: SelectStatement) -> SimpleExpr {
    Expr::col((request::Entity, request::Column::Id)).in_subquery(rows)
}

pub(super) fn effective_request_status(now: DateTime<Utc>, picks: &PickDeadlines) -> SimpleExpr {
    let status = Expr::col((request::Entity, request::Column::Status));
    let mut expr = Expr::case(
        status
            .clone()
            .eq("pending")
            .and(Expr::col((request::Entity, request::Column::HostKind)).is_null())
            .and(id_is_in(expired_holds(now, picks, "pick"))),
        "resolved",
    )
    .case(
        status
            .clone()
            .eq("resolved")
            .and(Expr::col((request::Entity, request::Column::TakeOptionId)).is_not_null())
            .and(id_is_in(expired_holds(now, picks, "not_me"))),
        "withdrawn",
    );
    let stale_gates: Vec<Uuid> = picks
        .reopened_gates
        .iter()
        .filter_map(|(&id, recipient)| recipient.is_none().then_some(id))
        .collect();
    if !stale_gates.is_empty() {
        expr = expr.case(
            status
                .clone()
                .eq("resolved")
                .and(Expr::col((request::Entity, request::Column::Id)).is_in(stale_gates)),
            "stale",
        );
    }
    expr.case(
        status
            .clone()
            .eq("resolved")
            .and(id_is_in(expired_holds(now, picks, "not_me"))),
        "pending",
    )
    .finally(status)
    .into()
}

/// Who a request waits on once a due Not me has reopened it: the current gate decider for gate
/// approvals, or its holder where no one else was asked.
pub(super) fn effective_waits_on(now: DateTime<Utc>, picks: &PickDeadlines) -> SimpleExpr {
    let waits_on = Expr::col((request::Entity, request::Column::WaitsOn));
    let holder = held_not_me(Column::HolderPersonId)
        .and_where(
            Expr::col((Entity, Column::RequestId)).equals((request::Entity, request::Column::Id)),
        )
        .to_owned();
    let reopened = Expr::col((request::Entity, request::Column::Status))
        .eq("resolved")
        .or(waits_on.clone().is_null());
    let mut cases = CaseStatement::new();
    for (&id, &recipient) in &picks.reopened_gates {
        cases = cases.case(
            reopened
                .clone()
                .and(Expr::col((request::Entity, request::Column::Id)).eq(id)),
            recipient,
        );
    }
    cases
        .case(
            reopened.and(id_is_in(expired_holds(now, picks, "not_me"))),
            SimpleExpr::SubQuery(None, Box::new(holder.into())),
        )
        .finally(waits_on)
        .into()
}
