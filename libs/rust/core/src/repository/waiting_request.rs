use std::collections::{BTreeMap, HashMap};

use sea_orm::sea_query::{Expr, ExprTrait, JoinType, Query};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, RelationTrait, Select,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_person_request::{Column, Entity, Model, Relation};
use crate::entity::{member, space, space_request_assignment as assignment, space_slug};
use crate::{WaitingRequestOrder, WaitingRequestView};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingRequestRepository<'a, C> {
    pub connection: &'a C,
    pub tenant: &'a str,
    pub person: &'a str,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingAfter {
    pub space: String,
    pub created_at: i64,
    pub id: Uuid,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingSelection<'a> {
    pub space: Option<&'a str>,
    pub agent: Option<&'a str>,
}

impl<C: ConnectionTrait> WaitingRequestRepository<'_, C> {
    fn accessible(&self) -> Select<Entity> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .join(JoinType::InnerJoin, space::Relation::Member.def())
            .filter(space::Column::TenantId.eq(stored_id(self.tenant)))
            .filter(member::Column::AccountId.eq(stored_id(self.person)))
            .filter(member::Column::Role.is_in(["owner", "admin", "contributor"]))
    }

    fn selected(&self, selection: &WaitingSelection<'_>) -> Select<Entity> {
        let mut query = self
            .accessible()
            .join(JoinType::InnerJoin, space::Relation::SpaceSlug.def())
            .filter(space_slug::Column::RetainedAt.is_null());
        if let Some(space) = selection.space {
            query = query.filter(
                Condition::any()
                    .add(space_slug::Column::Slug.eq(space))
                    .add(space::Column::Id.eq(stored_id(space))),
            );
        }
        if let Some(agent) = selection.agent {
            query = query.filter(Column::RequesterAgentName.eq(agent));
        }
        query
    }

    fn pending(
        &self,
        selection: &WaitingSelection<'_>,
        view: WaitingRequestView,
    ) -> Select<Entity> {
        let query = self
            .selected(selection)
            .filter(Column::Status.eq("pending"));
        match view {
            WaitingRequestView::AlsoDecide => query
                .filter(
                    Condition::any()
                        .add(Column::WaitsOn.is_null())
                        .add(Column::WaitsOn.ne(stored_id(self.person))),
                )
                .filter(Column::RequestedBy.ne(stored_id(self.person))),
            WaitingRequestView::Waiting => query.filter(Column::WaitsOn.eq(stored_id(self.person))),
        }
    }

    pub async fn counts(&self) -> Result<BTreeMap<Uuid, u64>, DbErr> {
        Ok(self
            .accessible()
            .filter(Column::Status.eq("pending"))
            .filter(Column::WaitsOn.eq(stored_id(self.person)))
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

    pub async fn agent_counts(&self) -> Result<HashMap<(Uuid, String), i64>, DbErr> {
        Ok(self
            .accessible()
            .filter(Column::Status.eq("pending"))
            .filter(Column::WaitsOn.eq(stored_id(self.person)))
            .filter(Column::RequesterAgentName.is_not_null())
            .select_only()
            .column(Column::RequestedBy)
            .column(Column::RequesterAgentName)
            .column_as(Column::Id.count(), "total")
            .group_by(Column::RequestedBy)
            .group_by(Column::RequesterAgentName)
            .into_tuple::<(Uuid, String, i64)>()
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

    pub async fn also_count(&self, selection: &WaitingSelection<'_>) -> Result<u64, DbErr> {
        self.pending(selection, WaitingRequestView::AlsoDecide)
            .count(self.connection)
            .await
    }

    pub async fn page(
        &self,
        selection: &WaitingSelection<'_>,
        ordering: (WaitingRequestView, WaitingRequestOrder),
        after: Option<&WaitingAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = self.pending(selection, ordering.0);
        let by_space = ordering.1 == WaitingRequestOrder::Space;
        if let Some(after) = after {
            let time = stored_time(after.created_at)?;
            let position = Condition::any().add(Column::CreatedAt.gt(time)).add(
                Condition::all()
                    .add(Column::CreatedAt.eq(time))
                    .add(Column::Id.gt(after.id)),
            );
            query = query.filter(if by_space {
                Condition::any()
                    .add(space_slug::Column::Slug.gt(&after.space))
                    .add(
                        Condition::all()
                            .add(space_slug::Column::Slug.eq(&after.space))
                            .add(position),
                    )
            } else {
                position
            });
        }
        if by_space {
            query = query.order_by_asc(space_slug::Column::Slug);
        }
        query
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn resolved(
        &self,
        selection: &WaitingSelection<'_>,
        cutoff: i64,
        limit: Option<u64>,
    ) -> Result<Vec<Model>, DbErr> {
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
            .filter(Column::Status.eq("resolved"))
            .filter(Column::DecidedAt.gte(stored_time(cutoff)?))
            .filter(
                Condition::any()
                    .add(Column::WaitsOn.eq(stored_id(self.person)))
                    .add(Expr::exists(history)),
            )
            .order_by_desc(Column::DecidedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }
}
