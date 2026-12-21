use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use uuid::Uuid;

use crate::entity::{
    space_checkpoint as checkpoint, space_person_request as request, space_task as task,
};

type CheckpointHeading = (Uuid, i64, String, DateTimeWithTimeZone);

pub(crate) struct TaskOutlineRepository<'a, C> {
    pub connection: &'a C,
    pub task_id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
}

impl<C: ConnectionTrait> TaskOutlineRepository<'_, C> {
    pub async fn headings(&self) -> Result<Vec<CheckpointHeading>, DbErr> {
        checkpoint::Entity::find()
            .select_only()
            .columns([
                checkpoint::Column::Id,
                checkpoint::Column::Chapter,
                checkpoint::Column::Headline,
                checkpoint::Column::CreatedAt,
            ])
            .filter(checkpoint::Column::TenantId.eq(self.tenant_id))
            .filter(checkpoint::Column::TaskId.eq(self.task_id))
            .order_by_asc(checkpoint::Column::Chapter)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn checkpoints(&self, ids: Vec<Uuid>) -> Result<Vec<checkpoint::Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        checkpoint::Entity::find()
            .filter(checkpoint::Column::TenantId.eq(self.tenant_id))
            .filter(checkpoint::Column::TaskId.eq(self.task_id))
            .filter(checkpoint::Column::Id.is_in(ids))
            .all(self.connection)
            .await
    }

    pub async fn children(&self) -> Result<Vec<(Uuid, Uuid, DateTimeWithTimeZone)>, DbErr> {
        task::Entity::find()
            .select_only()
            .columns([
                task::Column::Id,
                task::Column::RandomId,
                task::Column::CreatedAt,
            ])
            .filter(task::Column::TenantId.eq(self.tenant_id))
            .filter(task::Column::ParentId.eq(self.task_id))
            .filter(task::Column::SpaceId.eq(self.space_id))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn requests(&self) -> Result<Vec<request::Model>, DbErr> {
        request::Entity::find()
            .filter(request::Column::FromTaskId.eq(self.task_id))
            .filter(request::Column::SpaceId.eq(self.space_id))
            .filter(request::Column::TenantId.eq(self.tenant_id))
            .order_by_asc(request::Column::CreatedAt)
            .order_by_asc(request::Column::Id)
            .all(self.connection)
            .await
    }
}
