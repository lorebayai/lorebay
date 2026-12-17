use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_task_verified_outcome::{ActiveModel, Column, Entity, Model};

// Keep IN clauses well below SQLite's 32,766 and Postgres's 65,535 bind-parameter limits.
const VERIFIED_BATCH: usize = 500;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerifiedOutcomeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskVerifiedOutcomeRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn for_items(&self, item_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in item_ids.chunks(VERIFIED_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::VerifiedItemId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::VerifiedItemId)
                    .order_by_asc(Column::Sequence)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn delete_for_items(&self, item_ids: &[Uuid]) -> Result<(), DbErr> {
        for chunk in item_ids.chunks(VERIFIED_BATCH) {
            Entity::delete_many()
                .filter(Column::VerifiedItemId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }
}
