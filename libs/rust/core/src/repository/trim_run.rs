use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::{Expr, ExprTrait, Order};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::trim_run::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TrimRunRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TrimRunRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }

    pub async fn by_claim(&self, id: Uuid, claim: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::ClaimId.eq(claim))
            .filter(Column::State.eq("running"))
            .one(self.connection)
            .await
    }

    pub async fn by_plan(&self, plan: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::PlanId.eq(plan))
            .one(self.connection)
            .await
    }

    pub async fn latest_for_space(
        &self,
        tenant: Uuid,
        space: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .order_by(Expr::col(Column::State).eq("running"), Order::Desc)
            .order_by_desc(Column::StartedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn running(&self, space: Uuid) -> Result<bool, DbErr> {
        Ok(Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::State.eq("running"))
            .one(self.connection)
            .await?
            .is_some())
    }

    pub async fn lock(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn available(&self, now: DateTime<FixedOffset>) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::State.eq("running"))
            .filter(
                Condition::any()
                    .add(Column::ClaimedUntil.is_null())
                    .add(Column::ClaimedUntil.lt(now)),
            )
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn claim(
        &self,
        id: Uuid,
        claim: Uuid,
        times: (DateTime<FixedOffset>, DateTime<FixedOffset>),
    ) -> Result<bool, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::ClaimId, Expr::value(claim))
            .col_expr(Column::ClaimedUntil, Expr::value(times.1))
            .filter(Column::Id.eq(id))
            .filter(Column::State.eq("running"))
            .filter(
                Condition::any()
                    .add(Column::ClaimedUntil.is_null())
                    .add(Column::ClaimedUntil.lt(times.0)),
            )
            .exec(self.connection)
            .await?
            .rows_affected
            == 1)
    }
}
