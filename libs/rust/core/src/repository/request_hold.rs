use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, ExprTrait, Query, SelectStatement, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_person_request as request;
use crate::entity::space_request_hold::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestHoldRepository<'a, C> {
    pub connection: &'a C,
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
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::State.eq("held"))
            .filter(Column::DeadlineAt.lte(now))
            .filter(Column::TenantId.in_subquery(super::tenant::live_tenant_ids()))
            .filter(
                Column::SpaceId
                    .is_null()
                    .or(Column::SpaceId.in_subquery(super::space::active_space_ids())),
            )
            .order_by_asc(Column::DeadlineAt)
            .order_by_asc(Column::Id);
        if let Some((deadline, id)) = after {
            query = query.filter(
                Column::DeadlineAt
                    .gt(deadline)
                    .or(Column::DeadlineAt.eq(deadline).and(Column::Id.gt(id))),
            );
        }
        query.one(self.connection).await
    }
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}

pub(super) fn expired_holds(now: DateTime<Utc>) -> SelectStatement {
    Query::select()
        .column(Column::RequestId)
        .from(Entity)
        .and_where(Column::State.eq("held"))
        .and_where(Column::DeadlineAt.lte(now))
        .to_owned()
}

pub(super) fn effective_request_status(now: DateTime<Utc>) -> SimpleExpr {
    Expr::case(
        Expr::col((request::Entity, request::Column::Status))
            .eq("pending")
            .and(Expr::col((request::Entity, request::Column::HostKind)).is_null())
            .and(Expr::col((request::Entity, request::Column::Id)).in_subquery(expired_holds(now))),
        "resolved",
    )
    .finally(Expr::col((request::Entity, request::Column::Status)))
    .into()
}
use std::collections::BTreeMap;
