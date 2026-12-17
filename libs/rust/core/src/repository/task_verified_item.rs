use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_task_verified_item::{ActiveModel, Column, Entity, Model};

// Keep seven-column inserts and IN clauses well below SQLite's 32,766 and Postgres's 65,535 bind-parameter limits.
const VERIFIED_BATCH: usize = 500;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerifiedItemRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskVerifiedItemRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        let mut models = models.into_iter();
        loop {
            let batch: Vec<_> = models.by_ref().take(VERIFIED_BATCH).collect();
            if batch.is_empty() {
                break;
            }
            Entity::insert_many(batch).exec(self.connection).await?;
        }
        Ok(())
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in result_ids.chunks(VERIFIED_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::TaskResultId)
                    .order_by_asc(Column::Number)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn ids_for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        let mut ids = Vec::new();
        for chunk in result_ids.chunks(VERIFIED_BATCH) {
            ids.extend(
                Entity::find()
                    .select_only()
                    .column(Column::Id)
                    .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                    .into_tuple::<Uuid>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(ids)
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        for chunk in result_ids.chunks(VERIFIED_BATCH) {
            Entity::delete_many()
                .filter(Column::TaskResultId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }
}
