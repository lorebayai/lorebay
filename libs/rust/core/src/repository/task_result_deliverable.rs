use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_result_deliverable::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultDeliverableRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskResultDeliverableRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, models).await
    }

    pub async fn for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        for_results_batched::<Entity, _>(
            self.connection,
            Column::TaskResultId,
            Column::Position,
            result_ids,
        )
        .await
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }

    pub async fn tombstone_for_files(
        &self,
        file_ids: &[Uuid],
        tombstone_line: &str,
        deleted_name: &str,
        deleted_role: &str,
    ) -> Result<(), DbErr> {
        for chunk in file_ids.chunks(RESULT_BATCH) {
            Entity::update_many()
                .col_expr(Column::FileId, Expr::value(Option::<Uuid>::None))
                .col_expr(
                    Column::TombstoneLine,
                    Expr::value(Some(tombstone_line.to_owned())),
                )
                .col_expr(
                    Column::DeletedName,
                    Expr::value(Some(deleted_name.to_owned())),
                )
                .col_expr(
                    Column::DeletedRole,
                    Expr::value(Some(deleted_role.to_owned())),
                )
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn delete_for_files(&self, file_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::FileId, file_ids).await
    }
}
