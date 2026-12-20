use chrono::{DateTime, Utc};
use sea_orm::sea_query::{CaseStatement, Expr, ExprTrait, Query, SelectStatement, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::space_hold::{HoldClock, hold_history, space_intervals};
use crate::domain::space_hold::{EffectivePick, Episode, HoldEpisodes, effective_pick_deadline};
use crate::entity::space_request_hold::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    space_hold as space_pause, space_person_request as request,
    space_request_attachment_span as span, space_task as task,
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
pub(crate) struct PickDeadlines(BTreeMap<Uuid, Option<DateTime<Utc>>>);

impl PickDeadlines {
    pub fn deadline_sql(&self) -> SimpleExpr {
        let stored = Expr::col((Entity, Column::DeadlineAt));
        if self.0.is_empty() {
            return stored;
        }
        let mut cases = CaseStatement::new();
        for (&id, &deadline) in &self.0 {
            cases = cases.case(Column::Id.eq(id), deadline);
        }
        cases.finally(stored).into()
    }

    fn from_resolved(picks: impl IntoIterator<Item = ResolvedPick>) -> Self {
        Self(
            picks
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
        )
    }
}

impl<C: ConnectionTrait> RequestHoldRepository<'_, C> {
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
        self.due_with_history(base.filter(affected), now, after, unaffected)
            .await
    }

    async fn due_with_history(
        &self,
        base: Select<Entity>,
        now: DateTime<Utc>,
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
            let rows = query.limit(SETTLE_PAGE_SIZE).all(self.connection).await?;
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

    pub async fn task_deadlines(
        &self,
        tasks: Select<task::Entity>,
        now: DateTime<Utc>,
    ) -> Result<PickDeadlines, DbErr> {
        let ids = QuerySelect::query(&mut tasks.select_only().column(task::Column::Id))
            .clear_order_by()
            .to_owned();
        self.deadlines(
            request::Entity::find()
                .filter(request::Column::FromTaskId.in_subquery(ids))
                .filter(request::Column::Blocking.eq(true))
                .filter(request::Column::Status.eq("pending")),
            now,
        )
        .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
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

const SETTLE_PAGE_SIZE: u64 = 32;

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
        .filter(request::Column::Status.eq("pending"))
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

pub(super) fn expired_holds(now: DateTime<Utc>, picks: &PickDeadlines) -> SelectStatement {
    Query::select()
        .column(Column::RequestId)
        .from(Entity)
        .and_where(Column::State.eq("held"))
        .and_where(Expr::expr(picks.deadline_sql()).lte(now))
        .to_owned()
}

pub(super) fn effective_request_status(now: DateTime<Utc>, picks: &PickDeadlines) -> SimpleExpr {
    Expr::case(
        Expr::col((request::Entity, request::Column::Status))
            .eq("pending")
            .and(Expr::col((request::Entity, request::Column::HostKind)).is_null())
            .and(
                Expr::col((request::Entity, request::Column::Id))
                    .in_subquery(expired_holds(now, picks)),
            ),
        "resolved",
    )
    .finally(Expr::col((request::Entity, request::Column::Status)))
    .into()
}
use std::collections::{BTreeMap, BTreeSet};
