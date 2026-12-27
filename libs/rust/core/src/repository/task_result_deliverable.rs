use sea_orm::sea_query::Expr;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, QueryTrait, RelationTrait, UpdateMany,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_result as task_result;
use crate::entity::space_task_result_deliverable::{ActiveModel, Column, Entity, Model, Relation};

#[derive(Clone, Debug)]
pub(crate) struct DeliverableTombstone<'a> {
    pub code: &'a str,
    pub values: Option<Value>,
    pub deleted_name: Option<&'a str>,
}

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

    /// The file, version and verdict of each finished result's files, oldest result first.
    pub async fn verdicts_of_files(
        &self,
        file_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Option<i64>, String)>, DbErr> {
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(file_ids).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::FileId, Column::FileVersionNumber])
                    .column(task_result::Column::ReviewState)
                    .join(JoinType::InnerJoin, Relation::SpaceTaskResult.def())
                    .filter(Column::FileId.is_in(chunk.iter().copied()))
                    .filter(task_result::Column::Version.gt(0))
                    .order_by_asc(task_result::Column::Version)
                    .into_tuple::<(Uuid, Option<i64>, String)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }

    pub async fn for_result_and_number(
        &self,
        result_id: Uuid,
        file_number: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskResultId.eq(result_id))
            .filter(Column::FileNumber.eq(file_number))
            .one(self.connection)
            .await
    }

    pub async fn tombstone_for_file(
        &self,
        tenant_id: Uuid,
        file_id: Uuid,
        tombstone: &DeliverableTombstone<'_>,
    ) -> Result<(), DbErr> {
        tombstone_update(tombstone)
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::FileId.eq(file_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn tombstone_for_file_versions(
        &self,
        (tenant_id, file_id): (Uuid, Uuid),
        versions: &[i64],
        tombstone: &DeliverableTombstone<'_>,
    ) -> Result<(), DbErr> {
        for chunk in versions.chunks(RESULT_BATCH) {
            tombstone_update(tombstone)
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::FileId.eq(file_id))
                .filter(Column::FileVersionNumber.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn tombstone_ids(
        &self,
        ids: &[Uuid],
        tombstone: &DeliverableTombstone<'_>,
    ) -> Result<(), DbErr> {
        for chunk in ids.chunks(RESULT_BATCH) {
            tombstone_update(tombstone)
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn references_to_files(
        &self,
        file_ids: &[Uuid],
        version: Option<i64>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        if file_ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::FileId, Column::Id])
            .filter(Column::FileId.is_in(file_ids.iter().copied()))
            .apply_if(version, |query, number| {
                query.filter(Column::FileVersionNumber.eq(number))
            })
            .order_by_asc(Column::FileId)
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::Id, ids).await
    }
}

fn tombstone_update(tombstone: &DeliverableTombstone<'_>) -> UpdateMany<Entity> {
    Entity::update_many()
        .col_expr(Column::FileId, Expr::value(Option::<Uuid>::None))
        .col_expr(
            Column::TombstoneCode,
            Expr::value(tombstone.code.to_owned()),
        )
        .col_expr(
            Column::TombstoneValues,
            Expr::value(tombstone.values.clone()),
        )
        .col_expr(
            Column::DeletedName,
            Expr::value(tombstone.deleted_name.map(str::to_owned)),
        )
}
