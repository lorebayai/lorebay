use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_result_open_note::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultOpenNoteRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskResultOpenNoteRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, models).await
    }

    pub async fn for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        for_results_batched::<Entity, _>(
            self.connection,
            Column::TaskResultId,
            Column::Number,
            result_ids,
        )
        .await
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }
}
