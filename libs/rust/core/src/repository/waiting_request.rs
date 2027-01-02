use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::serde::ts_milliseconds;
use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::extension::postgres::PgExpr;
use sea_orm::sea_query::extension::sqlite::SqliteExpr;
use sea_orm::sea_query::{Expr, ExprTrait, JoinType, NullOrdering, Order, Query, SimpleExpr};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, RelationTrait, Select,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::request_hold::{
    PickDeadlines, RequestHoldRepository, due_voided_decisions, effective_request_status,
    effective_waits_on, expired_holds, held_not_me_by, held_not_me_requests,
};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_person_request::{Column, Entity, Model, Relation};
use crate::entity::{
    event, member, space, space_agent_approval as approval, space_knowledge as knowledge,
    space_knowledge_proposal as proposal, space_request_assignment as assignment,
    space_request_hold as hold, space_slug,
};
use crate::events::REQUEST_WITHDRAWN;
use crate::{InboxOrder, WaitingRequestOrder, WaitingRequestView};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingRequestRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub now: DateTime<Utc>,
    pub connection: &'a C,
    pub tenant: &'a str,
    pub person: &'a str,
    #[builder(default = WaitingAccess::Person)]
    pub access: WaitingAccess,
    pub reopened_gates: BTreeMap<Uuid, Option<Uuid>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WaitingAccess {
    EligibleSponsor,
    #[default]
    Person,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingAfter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub space: Option<Uuid>,
    // Agent positions need database precision; serialized person cursors use milliseconds.
    #[serde(with = "ts_milliseconds")]
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct InboxAfter {
    pub as_of: i64,
    pub at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum SpaceReach<'a> {
    Inside(&'a [Uuid]),
    Outside(&'a [Uuid]),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum WaitingSpace {
    Id(Uuid),
    Unavailable,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingSelection<'a> {
    pub space: Option<WaitingSpace>,
    pub agent: Option<&'a str>,
    pub kind: Option<&'a str>,
    #[builder(default = None)]
    pub reach: Option<SpaceReach<'a>>,
}

fn accessible_for(
    tenant: &str,
    person: &str,
    token_space: Option<Uuid>,
    access: WaitingAccess,
    pending_approval_filter: SimpleExpr,
) -> Select<Entity> {
    let memberships = Query::select()
        .column(member::Column::SpaceId)
        .from(member::Entity)
        .and_where(member::Column::AccountId.eq(stored_id(person)))
        .and_where(member::Column::AgentId.is_null())
        .and_where(member::Column::State.eq("active"))
        .and_where(member::Column::Role.is_in(["owner", "admin", "contributor"]))
        .to_owned();
    let membership = Column::SpaceId.in_subquery(memberships);
    let pending_approval = Condition::all()
        .add(Column::Status.eq("pending"))
        .add(Column::Kind.eq("agent_join"))
        .add(pending_approval_filter);
    let allowed = match access {
        WaitingAccess::EligibleSponsor => Condition::all().add(membership),
        WaitingAccess::Person => Condition::any()
            .add(membership)
            .add(pending_approval)
            .add(Column::SpaceId.is_null()),
    };
    let query = Entity::find()
        .filter(Column::TenantId.eq(stored_id(tenant)))
        .filter(allowed);
    match token_space {
        Some(id) => query.filter(Column::SpaceId.eq(id)),
        None => query,
    }
}

fn oldest_first(query: Select<Entity>) -> Select<Entity> {
    query
        .order_by_asc(Column::CreatedAt)
        .order_by_asc(Column::Id)
}

impl<C: ConnectionTrait> WaitingRequestRepository<'_, C> {
    fn approval(&self, pending: bool) -> SimpleExpr {
        let mut query = Query::select()
            .expr(Expr::val(1))
            .from(approval::Entity)
            .and_where(
                Expr::col((approval::Entity, approval::Column::RequestId))
                    .equals((Entity, Column::Id)),
            )
            .and_where(approval::Column::PersonId.eq(stored_id(self.person)))
            .to_owned();
        if pending {
            query.and_where(approval::Column::State.eq("pending"));
        }
        Expr::exists(query)
    }

    fn waiting(&self, waits_on: SimpleExpr) -> Condition {
        Condition::any()
            .add(Expr::expr(waits_on).eq(stored_id(self.person)))
            .add(
                Condition::all()
                    .add(Column::Kind.eq("agent_join"))
                    .add(self.approval(true)),
            )
    }

    /// Every row that can wait on the person, those a due Not me reopens included.
    fn waiting_scope(&self) -> Condition {
        Condition::any()
            .add(self.waiting(Expr::col((Entity, Column::WaitsOn))))
            .add(Column::Id.in_subquery(held_not_me_by(stored_id(self.person))))
            .add(
                Condition::all()
                    .add(Column::Gate.is_not_null())
                    .add(Column::Id.in_subquery(held_not_me_requests())),
            )
    }

    async fn effectively_waiting(&self, query: Select<Entity>) -> Result<Select<Entity>, DbErr> {
        let query = query.filter(self.waiting_scope());
        let picks = self.picks(&query).await?;
        Ok(query
            .filter(effective_request_status(self.now, &picks).eq("pending"))
            .filter(self.waiting(effective_waits_on(self.now, &picks)))
            .filter(self.has_current_knowledge_child(&picks)))
    }

    fn accessible(&self) -> Select<Entity> {
        accessible_for(
            self.tenant,
            self.person,
            self.token_space,
            self.access,
            self.approval(true),
        )
    }

    fn selected(&self, selection: &WaitingSelection<'_>) -> Select<Entity> {
        let mut query = self
            .accessible()
            .join(JoinType::LeftJoin, Relation::Space.def())
            .join(JoinType::LeftJoin, space::Relation::SpaceSlug.def())
            .filter(
                Condition::any()
                    .add(Column::SpaceId.is_null())
                    .add(space_slug::Column::RetainedAt.is_null()),
            );
        query = match selection.space {
            Some(WaitingSpace::Id(id)) => query.filter(Column::SpaceId.eq(id)),
            Some(WaitingSpace::Unavailable) => query.filter(Expr::val(false)),
            None => query,
        };
        if let Some(kind) = selection.kind {
            query = match kind {
                "proposal" => {
                    query.filter(Column::Kind.is_in(["knowledge", "goal_proposal", "goal_change"]))
                }
                "approval" => query.filter(Column::Kind.is_in(["approval", "agent_join"])),
                other => query.filter(Column::Kind.eq(other)),
            };
        }
        if let Some(agent) = selection.agent {
            query = match stored_id(agent) {
                Some(id) => query.filter(Column::RequesterAgentId.eq(id)),
                None => query.filter(Expr::val(false)),
            };
        }
        match selection.reach {
            Some(SpaceReach::Inside(spaces)) => {
                query.filter(Column::SpaceId.is_in(spaces.iter().copied()))
            }
            Some(SpaceReach::Outside(spaces)) => query.filter(
                Condition::any()
                    .add(Column::SpaceId.is_null())
                    .add(Column::SpaceId.is_not_in(spaces.iter().copied())),
            ),
            None => query,
        }
    }

    async fn picks(&self, scope: &Select<Entity>) -> Result<PickDeadlines, DbErr> {
        Ok(RequestHoldRepository::builder()
            .connection(self.connection)
            .build()
            .deadlines(scope.clone(), self.now)
            .await?
            .with_reopened_gates(self.reopened_gates.clone()))
    }

    async fn pending(
        &self,
        selection: &WaitingSelection<'_>,
        view: WaitingRequestView,
    ) -> Result<Select<Entity>, DbErr> {
        let query = self.selected(selection);
        match view {
            WaitingRequestView::AlsoDecide => self.also_decide(query).await,
            WaitingRequestView::Waiting => self.effectively_waiting(query).await,
        }
    }

    async fn also_decide(&self, query: Select<Entity>) -> Result<Select<Entity>, DbErr> {
        let query = query
            .filter(Column::Kind.is_in(["knowledge", "result"]))
            .filter(Column::RequestedBy.ne(stored_id(self.person)));
        let picks = self.picks(&query).await?;
        let waits_on = effective_waits_on(self.now, &picks);
        Ok(query
            .filter(
                Condition::any()
                    .add(Expr::expr(waits_on.clone()).is_null())
                    .add(Expr::expr(waits_on).ne(stored_id(self.person))),
            )
            .filter(self.also_decide_eligible(&picks))
            .filter(self.has_current_knowledge_child(&picks))
            .filter(effective_request_status(self.now, &picks).eq("pending")))
    }

    fn has_current_knowledge_child(&self, picks: &PickDeadlines) -> Condition {
        let current = Query::select()
            .expr(Expr::val(1))
            .from(proposal::Entity)
            .inner_join(
                knowledge::Entity,
                Expr::col((proposal::Entity, proposal::Column::KnowledgeId))
                    .equals((knowledge::Entity, knowledge::Column::Id)),
            )
            .and_where(
                Expr::col((proposal::Entity, proposal::Column::RequestId))
                    .equals((Entity, Column::Id)),
            )
            .cond_where(self.effective_open_child(picks))
            .cond_where(current_proposal_basis())
            .to_owned();
        Condition::any()
            .add(Column::Kind.ne("knowledge"))
            .add(Expr::exists(current))
    }

    fn effective_open_child(&self, picks: &PickDeadlines) -> Condition {
        Condition::any()
            .add(proposal::Column::Status.eq("pending"))
            .add(proposal::Column::DecisionId.in_subquery(due_voided_decisions(self.now, picks)))
    }

    fn also_decide_eligible(&self, picks: &PickDeadlines) -> Condition {
        let lead_spaces = Query::select()
            .column(member::Column::SpaceId)
            .from(member::Entity)
            .and_where(member::Column::AccountId.eq(stored_id(self.person)))
            .and_where(member::Column::AgentId.is_null())
            .and_where(member::Column::State.eq("active"))
            .and_where(member::Column::Role.is_in(["owner", "admin"]))
            .to_owned();
        let write_spaces = Query::select()
            .column(member::Column::SpaceId)
            .from(member::Entity)
            .and_where(member::Column::AccountId.eq(stored_id(self.person)))
            .and_where(member::Column::AgentId.is_null())
            .and_where(member::Column::State.eq("active"))
            .and_where(member::Column::Role.is_in(["owner", "admin", "contributor"]))
            .to_owned();
        let non_rule_child = Query::select()
            .expr(Expr::val(1))
            .from(proposal::Entity)
            .inner_join(
                knowledge::Entity,
                Expr::col((proposal::Entity, proposal::Column::KnowledgeId))
                    .equals((knowledge::Entity, knowledge::Column::Id)),
            )
            .and_where(
                Expr::col((proposal::Entity, proposal::Column::RequestId))
                    .equals((Entity, Column::Id)),
            )
            .cond_where(self.effective_open_child(picks))
            .cond_where(current_proposal_basis())
            .and_where(proposal::Column::NewRule.is_null())
            .and_where(knowledge::Column::Rule.eq(false))
            .to_owned();
        Condition::any()
            .add(
                Condition::all().add(Column::Kind.eq("knowledge")).add(
                    Condition::any()
                        .add(Column::SpaceId.in_subquery(lead_spaces))
                        .add(Expr::exists(non_rule_child)),
                ),
            )
            .add(
                Condition::all()
                    .add(Column::Kind.eq("result"))
                    .add(Column::SpaceId.in_subquery(write_spaces)),
            )
    }

    pub async fn counts(&self) -> Result<BTreeMap<Uuid, u64>, DbErr> {
        let query = self.accessible().filter(Column::SpaceId.is_not_null());
        Ok(self
            .effectively_waiting(query)
            .await?
            .select_only()
            .column(Column::SpaceId)
            .column_as(Column::Id.count(), "total")
            .group_by(Column::SpaceId)
            .into_tuple::<(Uuid, i64)>()
            .all(self.connection)
            .await?
            .into_iter()
            .map(|(id, count)| (id, count as u64))
            .collect())
    }

    pub async fn sponsor_spaces_for(
        connection: &C,
        tenant: &str,
        person: &str,
        token_space: Option<Uuid>,
    ) -> Result<Vec<Uuid>, DbErr> {
        accessible_for(
            tenant,
            person,
            token_space,
            WaitingAccess::EligibleSponsor,
            Expr::val(false),
        )
        .filter(Column::SpaceId.is_not_null())
        .select_only()
        .column(Column::SpaceId)
        .distinct()
        .into_tuple::<Uuid>()
        .all(connection)
        .await
    }

    pub async fn sponsor_spaces(&self) -> Result<Vec<Uuid>, DbErr> {
        Self::sponsor_spaces_for(self.connection, self.tenant, self.person, self.token_space).await
    }

    pub async fn agent_counts(
        &self,
        askers: BTreeSet<(Uuid, Uuid)>,
    ) -> Result<HashMap<(Uuid, Uuid), i64>, DbErr> {
        let pairs = askers
            .into_iter()
            .fold(Condition::any(), |pairs, (person, agent)| {
                pairs.add(
                    Column::RequestedBy
                        .eq(person)
                        .and(Column::RequesterAgentId.eq(agent)),
                )
            });
        let query = self.selected(&WaitingSelection::default()).filter(pairs);
        self.count_agents(self.effectively_waiting(query).await?)
            .await
    }

    pub async fn agent_counts_in(
        &self,
        selection: &WaitingSelection<'_>,
    ) -> Result<HashMap<(Uuid, Uuid), i64>, DbErr> {
        let query = self.pending(selection, WaitingRequestView::Waiting).await?;
        self.count_agents(query).await
    }

    async fn count_agents(
        &self,
        query: Select<Entity>,
    ) -> Result<HashMap<(Uuid, Uuid), i64>, DbErr> {
        Ok(query
            .filter(Column::RequesterAgentId.is_not_null())
            .select_only()
            .column(Column::RequestedBy)
            .column(Column::RequesterAgentId)
            .column_as(Column::Id.count(), "total")
            .group_by(Column::RequestedBy)
            .group_by(Column::RequesterAgentId)
            .into_tuple::<(Uuid, Uuid, i64)>()
            .all(self.connection)
            .await?
            .into_iter()
            .map(|(person, agent, count)| ((person, agent), count))
            .collect())
    }

    pub async fn head(
        &self,
        selection: &WaitingSelection<'_>,
    ) -> Result<(u64, Option<chrono::DateTime<chrono::FixedOffset>>), DbErr> {
        let (total, oldest) = self
            .pending(selection, WaitingRequestView::Waiting)
            .await?
            .select_only()
            .column_as(Column::Id.count(), "total")
            .column_as(Column::CreatedAt.min(), "oldest")
            .into_tuple::<(i64, Option<chrono::DateTime<chrono::FixedOffset>>)>()
            .one(self.connection)
            .await?
            .unwrap_or((0, None));
        Ok((total as u64, oldest))
    }

    pub async fn kind_counts(
        &self,
        selection: &WaitingSelection<'_>,
    ) -> Result<Vec<(String, bool, i64)>, DbErr> {
        self.pending(selection, WaitingRequestView::Waiting)
            .await?
            .select_only()
            .column(Column::Kind)
            .column(Column::Blocking)
            .column_as(Column::Id.count(), "total")
            .group_by(Column::Kind)
            .group_by(Column::Blocking)
            .into_tuple::<(String, bool, i64)>()
            .all(self.connection)
            .await
    }

    pub async fn also_count(&self, selection: &WaitingSelection<'_>) -> Result<u64, DbErr> {
        self.pending(selection, WaitingRequestView::AlsoDecide)
            .await?
            .count(self.connection)
            .await
    }

    pub async fn position(
        &self,
        selection: &WaitingSelection<'_>,
        id: Uuid,
    ) -> Result<Option<WaitingAfter>, DbErr> {
        self.selected(selection)
            .filter(Column::Id.eq(id))
            .select_only()
            .expr_as(blocking_request(), "blocking")
            .column(Column::Kind)
            .column(Column::SpaceId)
            .column(Column::IfNoAnswerAt)
            .column(Column::CreatedAt)
            .column(Column::Id)
            .into_tuple::<(
                bool,
                String,
                Option<Uuid>,
                Option<DateTimeWithTimeZone>,
                DateTimeWithTimeZone,
                Uuid,
            )>()
            .one(self.connection)
            .await
            .map(|row| {
                row.map(
                    |(blocking, kind, space, due, created_at, id)| WaitingAfter {
                        blocking: Some(blocking),
                        due: due.map(|at| at.with_timezone(&Utc)),
                        kind: Some(kind),
                        space,
                        created_at: created_at.with_timezone(&Utc),
                        id,
                    },
                )
            })
    }

    pub async fn page(
        &self,
        selection: &WaitingSelection<'_>,
        ordering: (WaitingRequestView, WaitingRequestOrder),
        after: Option<&WaitingAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = self.pending(selection, ordering.0).await?;
        if let Some(after) = after {
            query = query.filter(self.after_position(ordering.1, after)?);
        }
        query = match ordering.1 {
            WaitingRequestOrder::Space => {
                query.order_by_with_nulls(Column::SpaceId, Order::Asc, NullOrdering::Last)
            }
            WaitingRequestOrder::Due if self.access == WaitingAccess::EligibleSponsor => query
                .order_by_desc(blocking_request())
                .order_by_with_nulls(Column::IfNoAnswerAt, Order::Asc, NullOrdering::Last),
            WaitingRequestOrder::Kind if self.access == WaitingAccess::EligibleSponsor => {
                query.order_by_asc(Column::Kind)
            }
            _ => query,
        };
        oldest_first(query).limit(limit).all(self.connection).await
    }

    pub async fn waiting_for_agents(&self, agents: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let query = self
            .selected(&WaitingSelection::default())
            .filter(Column::RequesterAgentId.is_in(agents.iter().copied()));
        oldest_first(self.effectively_waiting(query).await?)
            .all(self.connection)
            .await
    }

    pub async fn waiting_ids(&self) -> Result<Vec<Uuid>, DbErr> {
        let query = self.selected(&WaitingSelection::default());
        self.effectively_waiting(query)
            .await?
            .select_only()
            .column(Column::Id)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    fn after_position(
        &self,
        order: WaitingRequestOrder,
        after: &WaitingAfter,
    ) -> Result<Condition, DbErr> {
        let time = after.created_at;
        let mut position = Condition::any().add(Column::CreatedAt.gt(time)).add(
            Condition::all()
                .add(Column::CreatedAt.eq(time))
                .add(Column::Id.gt(after.id)),
        );
        let (later, same) = match order {
            WaitingRequestOrder::Space => match after.space {
                Some(space) => (
                    Condition::any()
                        .add(Column::SpaceId.gt(space))
                        .add(Column::SpaceId.is_null()),
                    Condition::all().add(Column::SpaceId.eq(space)),
                ),
                None => (
                    Condition::all().add(Expr::val(false)),
                    Condition::all().add(Column::SpaceId.is_null()),
                ),
            },
            WaitingRequestOrder::Due if self.access == WaitingAccess::EligibleSponsor => {
                position = due_position(after, position);
                let blocking = after
                    .blocking
                    .ok_or_else(|| DbErr::Type("Missing waiting blocking position".into()))?;
                (
                    Condition::all().add(blocking_request().lt(blocking)),
                    Condition::all().add(blocking_request().eq(blocking)),
                )
            }
            WaitingRequestOrder::Kind if self.access == WaitingAccess::EligibleSponsor => {
                let kind = after
                    .kind
                    .as_deref()
                    .ok_or_else(|| DbErr::Type("Missing waiting kind position".into()))?;
                (
                    Condition::all().add(Column::Kind.gt(kind)),
                    Condition::all().add(Column::Kind.eq(kind)),
                )
            }
            _ => return Ok(position),
        };
        Ok(Condition::any()
            .add(later)
            .add(Condition::all().add(same).add(position)))
    }

    async fn withdrawn_for_person(&self, since: DateTimeWithTimeZone) -> Result<Vec<Uuid>, DbErr> {
        let (Some(tenant), Some(person)) = (stored_id(self.tenant), stored_id(self.person)) else {
            return Ok(Vec::new());
        };
        let metadata = Expr::col((event::Entity, event::Column::Metadata));
        let waits_on_before = if self.connection.get_database_backend() == DbBackend::Postgres {
            PgExpr::cast_json_field(metadata, "waits_on_before")
        } else {
            SqliteExpr::cast_json_field(metadata, "waits_on_before")
        };
        let rows = event::Entity::find()
            .filter(event::Column::TenantId.eq(tenant))
            .filter(event::Column::Kind.eq(REQUEST_WITHDRAWN.name))
            .filter(event::Column::OccurredAt.gte(since))
            .filter(waits_on_before.eq(person.to_string()))
            .select_only()
            .column(event::Column::Refs)
            .into_tuple::<Value>()
            .all(self.connection)
            .await?;
        let mut ids = Vec::new();
        for refs in rows {
            let Some(record) = refs.get("record") else {
                continue;
            };
            if record.get("kind").and_then(Value::as_str) != Some("request") {
                continue;
            }
            if let Some(id) = record
                .get("id")
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn waited_on_person(&self) -> Condition {
        let history = Query::select()
            .expr(Expr::val(1))
            .from(assignment::Entity)
            .and_where(
                Expr::col((assignment::Entity, assignment::Column::RequestId))
                    .equals((Entity, Column::Id)),
            )
            .cond_where(
                Condition::any()
                    .add(assignment::Column::FromPersonId.eq(stored_id(self.person)))
                    .add(assignment::Column::ToPersonId.eq(stored_id(self.person))),
            )
            .to_owned();
        Condition::any()
            .add(Column::WaitsOn.eq(stored_id(self.person)))
            .add(Expr::exists(history))
            .add(self.approval(false))
    }

    fn visible_closed(&self, status: &SimpleExpr, withdrawn: &[Uuid]) -> Condition {
        let mut closed = Condition::any().add(
            Condition::all()
                .add(Expr::expr(status.clone()).eq("resolved"))
                .add(self.waited_on_person()),
        );
        if !withdrawn.is_empty() {
            closed = closed.add(
                Condition::all()
                    .add(Expr::expr(status.clone()).eq("withdrawn"))
                    .add(Column::Id.is_in(withdrawn.iter().copied())),
            );
        }
        closed
    }

    pub async fn resolved(
        &self,
        selection: &WaitingSelection<'_>,
        (preview_cutoff, limit): (i64, Option<u64>),
        today: i64,
    ) -> Result<(Vec<Model>, u64), DbErr> {
        let since = stored_time(Ord::min(preview_cutoff, today))?;
        let withdrawn = self.withdrawn_for_person(since).await?;
        let mut scope = self.waited_on_person();
        if !withdrawn.is_empty() {
            scope = scope.add(Column::Id.is_in(withdrawn.iter().copied()));
        }
        let query = self.selected(selection).filter(scope);
        let picks = self.picks(&query).await?;
        let decided_at = effective_decided_at(self.now, &picks);
        let status = effective_request_status(self.now, &picks);
        let rows = query
            .clone()
            .filter(self.visible_closed(&status, &withdrawn))
            .filter(Expr::expr(decided_at.clone()).gte(stored_time(preview_cutoff)?))
            .order_by_desc(decided_at.clone())
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await?;
        let count = query
            .filter(status.eq("resolved"))
            .filter(self.waited_on_person())
            .filter(Expr::expr(decided_at).gte(stored_time(today)?))
            .count(self.connection)
            .await?;
        Ok((rows, count))
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "one page query keeps its as-of place and order explicit"
    )]
    pub async fn inbox_page(
        &self,
        selection: &WaitingSelection<'_>,
        order: InboxOrder,
        (as_of, resolved_shown_for): (DateTime<Utc>, Duration),
        after: Option<&InboxAfter>,
        limit: u64,
    ) -> Result<Vec<(Model, DateTimeWithTimeZone)>, DbErr> {
        let cutoff = as_of - resolved_shown_for;
        let withdrawn = self.withdrawn_for_person(cutoff.fixed_offset()).await?;
        let mut waited_on = self.waited_on_person();
        if !withdrawn.is_empty() {
            waited_on = waited_on.add(Column::Id.is_in(withdrawn.iter().copied()));
        }
        let scope = self
            .selected(selection)
            .filter(Column::CreatedAt.lte(as_of));
        let picks = self
            .picks(
                &scope
                    .clone()
                    .filter(Condition::any().add(self.waiting_scope()).add(waited_on)),
            )
            .await?;
        let status = effective_request_status(self.now, &picks);
        let decided = effective_decided_at(self.now, &picks);
        let shown_at: SimpleExpr = Expr::case(
            Expr::expr(status.clone())
                .is_in(["resolved", "withdrawn"])
                .and(Expr::expr(decided.clone()).lte(as_of)),
            Expr::expr(decided.clone()),
        )
        .finally(Expr::col((Entity, Column::CreatedAt)))
        .into();
        let mut query = scope.filter(
            Condition::any()
                .add(
                    Condition::all()
                        .add(Expr::expr(status.clone()).eq("pending"))
                        .add(self.waiting(effective_waits_on(self.now, &picks)))
                        .add(self.has_current_knowledge_child(&picks)),
                )
                .add(
                    Condition::all()
                        .add(self.visible_closed(&status, &withdrawn))
                        .add(Expr::expr(decided).gte(cutoff)),
                ),
        );
        if let Some(after) = after {
            query = query.filter(inbox_after(order, shown_at.clone(), after));
        }
        query = match order {
            InboxOrder::Newest => query
                .order_by(shown_at.clone(), Order::Desc)
                .order_by(Column::Id, Order::Desc),
            InboxOrder::Oldest => query
                .order_by(shown_at.clone(), Order::Asc)
                .order_by(Column::Id, Order::Asc),
        };
        let ids = query
            .select_only()
            .column(Column::Id)
            .expr_as(shown_at, "shown_at")
            .limit(limit)
            .into_tuple::<(Uuid, DateTimeWithTimeZone)>()
            .all(self.connection)
            .await?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let wanted: Vec<Uuid> = ids.iter().map(|(id, _)| *id).collect();
        let models = Entity::find()
            .filter(Column::Id.is_in(wanted))
            .all(self.connection)
            .await?;
        let mut by_id: HashMap<Uuid, Model> =
            models.into_iter().map(|model| (model.id, model)).collect();
        let mut page = Vec::with_capacity(ids.len());
        for (id, shown_at) in ids {
            if let Some(model) = by_id.remove(&id) {
                page.push((model, shown_at));
            }
        }
        Ok(page)
    }
}

fn effective_decided_at(now: DateTime<Utc>, picks: &PickDeadlines) -> SimpleExpr {
    let mut deadline = expired_holds(now, picks, "pick");
    deadline
        .clear_selects()
        .expr(picks.deadline_sql())
        .and_where(Expr::col((hold::Entity, hold::Column::RequestId)).equals((Entity, Column::Id)));
    Expr::case(
        Column::Status.eq("pending"),
        SimpleExpr::SubQuery(None, Box::new(deadline.into())),
    )
    .finally(Expr::col((Entity, Column::DecidedAt)))
    .into()
}

fn inbox_after(order: InboxOrder, shown_at: SimpleExpr, after: &InboxAfter) -> Condition {
    let same_time = Condition::all().add(Expr::expr(shown_at.clone()).eq(after.at));
    match order {
        InboxOrder::Newest => Condition::any()
            .add(Expr::expr(shown_at).lt(after.at))
            .add(same_time.add(Column::Id.lt(after.id))),
        InboxOrder::Oldest => Condition::any()
            .add(Expr::expr(shown_at).gt(after.at))
            .add(same_time.add(Column::Id.gt(after.id))),
    }
}

fn current_proposal_basis() -> Condition {
    let basis_matches = Condition::all()
        .add(sql_eq_nullable(
            Expr::col((knowledge::Entity, knowledge::Column::LatestVersion)),
            Expr::col((proposal::Entity, proposal::Column::BaseVersion)),
        ))
        .add(sql_eq_nullable(
            Expr::col((knowledge::Entity, knowledge::Column::Path)),
            Expr::col((proposal::Entity, proposal::Column::BasePath)),
        ))
        .add(sql_eq_nullable(
            Expr::col((knowledge::Entity, knowledge::Column::DisplayName)),
            Expr::col((proposal::Entity, proposal::Column::BaseDisplayName)),
        ));
    Condition::any()
        .add(proposal::Column::Status.eq("approved"))
        .add(Column::ReversesDecision.is_not_null())
        .add(proposal::Column::Action.eq("create"))
        .add(basis_matches)
}

fn sql_eq_nullable(left: impl Into<SimpleExpr>, right: impl Into<SimpleExpr>) -> Condition {
    let left = left.into();
    let right = right.into();
    Condition::any()
        .add(left.clone().eq(right.clone()))
        .add(Condition::all().add(left.is_null()).add(right.is_null()))
}

fn blocking_request() -> SimpleExpr {
    Column::Blocking.eq(true).or(Column::Kind.eq("agent_join"))
}

fn due_position(after: &WaitingAfter, position: Condition) -> Condition {
    match after.due {
        Some(due) => Condition::any()
            .add(Column::IfNoAnswerAt.gt(due))
            .add(Column::IfNoAnswerAt.is_null())
            .add(
                Condition::all()
                    .add(Column::IfNoAnswerAt.eq(due))
                    .add(position),
            ),
        None => Condition::all()
            .add(Column::IfNoAnswerAt.is_null())
            .add(position),
    }
}
