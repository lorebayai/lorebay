use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use uuid::Uuid;

use crate::entity::{
    space_checkpoint as checkpoint, space_person_request as request, space_task as task,
};

type CheckpointHeading = (Uuid, i64, String, DateTimeWithTimeZone);

pub(crate) struct TaskOutlineRepository<'a> {
    pub tx: &'a DatabaseTransaction,
    pub task: &'a task::Model,
}

impl TaskOutlineRepository<'_> {
    pub async fn headings(&self) -> Result<Vec<CheckpointHeading>, DbErr> {
        checkpoint::Entity::find()
            .select_only()
            .columns([
                checkpoint::Column::Id,
                checkpoint::Column::Chapter,
                checkpoint::Column::Headline,
                checkpoint::Column::CreatedAt,
            ])
            .filter(checkpoint::Column::TaskId.eq(self.task.id))
            .order_by_asc(checkpoint::Column::Chapter)
            .into_tuple()
            .all(self.tx)
            .await
    }

    pub async fn checkpoints(&self, ids: Vec<Uuid>) -> Result<Vec<checkpoint::Model>, DbErr> {
        checkpoint::Entity::find()
            .filter(checkpoint::Column::TaskId.eq(self.task.id))
            .filter(checkpoint::Column::Id.is_in(ids))
            .all(self.tx)
            .await
    }

    pub async fn children(&self) -> Result<Vec<Uuid>, DbErr> {
        task::Entity::find()
            .select_only()
            .column(task::Column::Id)
            .filter(task::Column::ParentId.eq(self.task.id))
            .filter(task::Column::SpaceId.eq(self.task.space_id))
            .into_tuple()
            .all(self.tx)
            .await
    }

    pub async fn requests(&self) -> Result<Vec<request::Model>, DbErr> {
        request::Entity::find()
            .filter(request::Column::FromTaskId.eq(self.task.id))
            .filter(request::Column::SpaceId.eq(self.task.space_id))
            .filter(request::Column::TenantId.eq(self.task.tenant_id))
            .order_by_asc(request::Column::CreatedAt)
            .order_by_asc(request::Column::Id)
            .all(self.tx)
            .await
    }
}
