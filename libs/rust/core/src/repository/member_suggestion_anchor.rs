use crate::entity::space_member_suggestion_anchor::{ActiveModel, Column, Entity, Model};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberSuggestionAnchorRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> MemberSuggestionAnchorRepository<'_, C> {
    pub async fn delete_for_task(
        &self,
        tenant: Uuid,
        space: Uuid,
        task: Uuid,
    ) -> Result<(), DbErr> {
        use crate::entity::space_member_suggestion as suggestion;
        use sea_orm::sea_query::Query;
        let ids = Query::select()
            .column(suggestion::Column::Id)
            .from(suggestion::Entity)
            .and_where(suggestion::Column::TenantId.eq(tenant))
            .and_where(suggestion::Column::SpaceId.eq(space))
            .and_where(suggestion::Column::TaskId.eq(task))
            .to_owned();
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::SuggestionId.in_subquery(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        if !rows.is_empty() {
            Entity::insert_many(rows).exec(self.connection).await?;
        }
        Ok(())
    }
    pub async fn for_suggestions(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SuggestionId.is_in(ids.iter().copied()))
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }
}
