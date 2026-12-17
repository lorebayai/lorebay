use std::collections::{BTreeMap, HashMap};

use chrono::serde::ts_milliseconds;
use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, JoinType, NullOrdering, Order, Query, SimpleExpr};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, RelationTrait, Select,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::request_hold::{effective_request_status, expired_holds};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_person_request::{Column, Entity, Model, Relation};
use crate::entity::{
    member, space, space_agent_approval as approval, space_knowledge as knowledge,
    space_knowledge_proposal as proposal, space_request_assignment as assignment,
    space_request_hold as hold, space_slug,
};
use crate::{WaitingRequestOrder, WaitingRequestView};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingRequestRepository<'a, C> {
    pub now: DateTime<Utc>,
    pub connection: &'a C,
    pub tenant: &'a str,
    pub person: &'a str,
    #[builder(default = WaitingAccess::Person)]
    pub access: WaitingAccess,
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
    pub space: Option<String>,
    // Agent positions need database precision; serialized person cursors use milliseconds.
    #[serde(with = "ts_milliseconds")]
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum SpaceReach<'a> {
    Inside(&'a [Uuid]),
    Outside(&'a [Uuid]),
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingSelection<'a> {
    pub space: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub kind: Option<&'a str>,
    #[builder(default = None)]
    pub reach: Option<SpaceReach<'a>>,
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

    fn waiting(&self) -> Condition {
        Condition::any()
            .add(Column::WaitsOn.eq(stored_id(self.person)))
            .add(
                Condition::all()
                    .add(Column::Kind.eq("agent_join"))
                    .add(self.approval(true)),
            )
    }

    fn accessible(&self) -> Select<Entity> {
        let memberships = Query::select()
            .column(member::Column::SpaceId)
            .from(member::Entity)
            .and_where(member::Column::AccountId.eq(stored_id(self.person)))
            .and_where(member::Column::AgentId.is_null())
            .and_where(member::Column::State.eq("active"))
            .and_where(member::Column::Role.is_in(["owner", "admin", "contributor"]))
            .to_owned();
        let membership = Column::SpaceId.in_subquery(memberships);
        let allowed = match self.access {
            WaitingAccess::EligibleSponsor => Condition::all().add(membership),
            WaitingAccess::Person => Condition::any()
                .add(membership)
                .add(self.approval(false))
                .add(Column::SpaceId.is_null()),
        };
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(self.tenant)))
            .filter(allowed)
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
        if let Some(space) = selection.space {
            query = query.filter(
                Condition::any()
                    .add(space_slug::Column::Slug.eq(space))
                    .add(space::Column::Id.eq(stored_id(space))),
            );
        }
        if let Some(kind) = selection.kind {
            query = query.filter(Column::Kind.eq(if kind == "proposal" {
                "knowledge"
            } else {
                kind
            }));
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

    fn pending(
        &self,
        selection: &WaitingSelection<'_>,
        view: WaitingRequestView,
    ) -> Select<Entity> {
        let query = self
            .selected(selection)
            .filter(Expr::expr(effective_request_status(self.now)).eq("pending"));
        match view {
            WaitingRequestView::AlsoDecide => query
                .filter(Column::Kind.is_in(["knowledge", "result"]))
                .filter(
                    Condition::any()
                        .add(Column::WaitsOn.is_null())
                        .add(Column::WaitsOn.ne(stored_id(self.person))),
                )
                .filter(Column::RequestedBy.ne(stored_id(self.person)))
                .filter(self.also_decide_eligible()),
            WaitingRequestView::Waiting => query.filter(self.waiting()),
        }
    }

    fn also_decide_eligible(&self) -> Condition {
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
            .and_where(proposal::Column::Status.eq("pending"))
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
        Ok(self
            .accessible()
            .filter(Column::SpaceId.is_not_null())
            .filter(Expr::expr(effective_request_status(self.now)).eq("pending"))
            .filter(self.waiting())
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

    pub async fn sponsor_spaces(&self) -> Result<Vec<Uuid>, DbErr> {
        self.accessible()
            .filter(Column::SpaceId.is_not_null())
            .select_only()
            .column(Column::SpaceId)
            .distinct()
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn agent_counts(&self) -> Result<HashMap<(Uuid, Uuid), i64>, DbErr> {
        self.agent_counts_in(&WaitingSelection::default()).await
    }

    pub async fn agent_counts_in(
        &self,
        selection: &WaitingSelection<'_>,
    ) -> Result<HashMap<(Uuid, Uuid), i64>, DbErr> {
        Ok(self
            .pending(selection, WaitingRequestView::Waiting)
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
            .column(space_slug::Column::Slug)
            .column(Column::IfNoAnswerAt)
            .column(Column::CreatedAt)
            .column(Column::Id)
            .into_tuple::<(
                bool,
                String,
                Option<String>,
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
        let mut query = self.pending(selection, ordering.0);
        if let Some(after) = after {
            query = query.filter(self.after_position(ordering.1, after)?);
        }
        query = match ordering.1 {
            WaitingRequestOrder::Space => {
                query.order_by_with_nulls(space_slug::Column::Slug, Order::Asc, NullOrdering::Last)
            }
            WaitingRequestOrder::Due if self.access == WaitingAccess::EligibleSponsor => query
                .order_by_desc(blocking_request())
                .order_by_with_nulls(Column::IfNoAnswerAt, Order::Asc, NullOrdering::Last),
            WaitingRequestOrder::Kind if self.access == WaitingAccess::EligibleSponsor => {
                query.order_by_asc(Column::Kind)
            }
            _ => query,
        };
        query
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .limit(limit)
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
            WaitingRequestOrder::Space => match after.space.as_deref() {
                Some(space) => (
                    Condition::any()
                        .add(space_slug::Column::Slug.gt(space))
                        .add(Column::SpaceId.is_null()),
                    Condition::all().add(space_slug::Column::Slug.eq(space)),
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

    pub async fn resolved(
        &self,
        selection: &WaitingSelection<'_>,
        cutoff: i64,
        limit: Option<u64>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut deadline = expired_holds(self.now);
        deadline
            .clear_selects()
            .column(hold::Column::DeadlineAt)
            .and_where(
                Expr::col((hold::Entity, hold::Column::RequestId)).equals((Entity, Column::Id)),
            );
        let decided_at: SimpleExpr = Expr::case(
            Column::Status.eq("pending"),
            SimpleExpr::SubQuery(None, Box::new(deadline.into())),
        )
        .finally(Expr::col((Entity, Column::DecidedAt)))
        .into();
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
        self.selected(selection)
            .filter(Expr::expr(effective_request_status(self.now)).eq("resolved"))
            .filter(Expr::expr(decided_at.clone()).gte(stored_time(cutoff)?))
            .filter(
                Condition::any()
                    .add(Column::WaitsOn.eq(stored_id(self.person)))
                    .add(Expr::exists(history))
                    .add(self.approval(false)),
            )
            .order_by_desc(decided_at)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }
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
