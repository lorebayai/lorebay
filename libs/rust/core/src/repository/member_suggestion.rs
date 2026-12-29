use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_member_suggestion::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberSuggestionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> MemberSuggestionRepository<'_, C> {
    pub async fn delete_for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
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
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn pick_up(
        &self,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
        agent: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::update_many()
            .col_expr(Column::PickedUpAt, Expr::value(now))
            .col_expr(Column::RecipientAgentId, Expr::value(agent))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::PickedUpAt.is_null())
            .exec_with_returning(self.connection)
            .await
    }
}
