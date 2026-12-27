use std::collections::BTreeMap;

use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_verified_item::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerifiedItemRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskVerifiedItemRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, models).await
    }

    pub async fn set_evidence_file_numbers(
        &self,
        tenant_id: Uuid,
        bindings: BTreeMap<i64, Vec<Uuid>>,
    ) -> Result<(), DbErr> {
        for (file_number, ids) in bindings {
            for chunk in ids.chunks(RESULT_BATCH) {
                Entity::update_many()
                    .col_expr(Column::EvidenceFileNumber, Expr::value(file_number))
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .exec(self.connection)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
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

    pub async fn ids_for_results(&self, result_ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        let mut ids = Vec::new();
        for chunk in result_ids.chunks(RESULT_BATCH) {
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
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }
}
