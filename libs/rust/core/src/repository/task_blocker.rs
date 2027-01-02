use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, insert_batched};
use crate::entity::space_task_blocker::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskBlockerRepository<'a, C> {
    pub connection: &'a C,
    pub tenant_id: Uuid,
}

impl<C: ConnectionTrait> TaskBlockerRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, models).await
    }

    /// The links whose blocked task is one of `tasks`.
    pub async fn blocking(&self, tasks: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.matching(Column::TaskId, tasks).await
    }

    /// The links whose blocker is one of `blockers`.
    pub async fn blocked_by(&self, blockers: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.matching(Column::BlockedById, blockers).await
    }

    pub async fn delete_link(&self, task: Uuid, blocker: Uuid) -> Result<bool, DbErr> {
        let result = Entity::delete_many()
            .filter(Column::TenantId.eq(self.tenant_id))
            .filter(Column::TaskId.eq(task))
            .filter(Column::BlockedById.eq(blocker))
            .exec(self.connection)
            .await?;
        Ok(result.rows_affected > 0)
    }

    pub async fn delete_for_task(&self, task: Uuid) -> Result<(), DbErr> {
        for column in [Column::TaskId, Column::BlockedById] {
            Entity::delete_many()
                .filter(Column::TenantId.eq(self.tenant_id))
                .filter(column.eq(task))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    async fn matching(&self, column: Column, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in ids.chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(self.tenant_id))
                    .filter(column.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}
