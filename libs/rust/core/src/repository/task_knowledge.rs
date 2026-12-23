use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, insert_batched};
use crate::entity::space_task_knowledge::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskKnowledgeRepository<'a, C> {
    pub connection: &'a C,
    pub tenant_id: Uuid,
}

impl<C: ConnectionTrait> TaskKnowledgeRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, models).await
    }

    /// Each task's links, in the order they were given.
    pub async fn for_tasks(&self, tasks: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in tasks.chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(self.tenant_id))
                    .filter(Column::TaskId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::TaskId)
                    .order_by_asc(Column::Position)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn delete_for_task(&self, task: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(self.tenant_id))
            .filter(Column::TaskId.eq(task))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
