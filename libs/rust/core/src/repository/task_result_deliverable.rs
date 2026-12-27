use std::collections::BTreeMap;

use sea_orm::sea_query::Expr;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, QueryTrait, RelationTrait, UpdateMany,
};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_result as task_result;
use crate::entity::space_task_result_deliverable::{ActiveModel, Column, Entity, Model, Relation};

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

    pub async fn tombstone_for_files(
        &self,
        file_ids: &[Uuid],
        tombstone_code: &str,
        base_values: &Map<String, Value>,
        deleted_name: Option<&str>,
    ) -> Result<(), DbErr> {
        for chunk in file_ids.chunks(RESULT_BATCH) {
            let rows = Entity::find()
                .select_only()
                .columns([Column::Id, Column::FileVersionNumber])
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .into_tuple::<(Uuid, Option<i64>)>()
                .all(self.connection)
                .await?;
            let mut by_version: BTreeMap<Option<i64>, Vec<Uuid>> = BTreeMap::new();
            for (id, version) in rows {
                by_version.entry(version).or_default().push(id);
            }
            for (version, ids) in by_version {
                let values = with_version(base_values, version);
                let values = (!values.is_empty()).then_some(Value::Object(values));
                tombstone_update(tombstone_code, values, deleted_name)
                    .filter(Column::Id.is_in(ids))
                    .exec(self.connection)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn tombstone_ids(
        &self,
        ids: &[Uuid],
        tombstone_code: &str,
        tombstone_values: Option<Value>,
    ) -> Result<(), DbErr> {
        tombstone_update(tombstone_code, tombstone_values, None)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn references_to_files(
        &self,
        file_ids: &[Uuid],
        version: Option<i64>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Option<i64>)>, DbErr> {
        if file_ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::FileId, Column::Id, Column::FileVersionNumber])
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

fn with_version(base: &Map<String, Value>, version: Option<i64>) -> Map<String, Value> {
    let mut values = base.clone();
    if let Some(number) = version
        .and_then(|v| u64::try_from(v).ok())
        .filter(|v| *v > 0)
    {
        values.insert("version".to_owned(), Value::Number(number.into()));
    }
    values
}

fn tombstone_update(
    tombstone_code: &str,
    tombstone_values: Option<Value>,
    deleted_name: Option<&str>,
) -> UpdateMany<Entity> {
    Entity::update_many()
        .col_expr(Column::FileId, Expr::value(Option::<Uuid>::None))
        .col_expr(Column::FileVersionNumber, Expr::value(Option::<i64>::None))
        .col_expr(
            Column::TombstoneCode,
            Expr::value(tombstone_code.to_owned()),
        )
        .col_expr(Column::TombstoneValues, Expr::value(tombstone_values))
        .col_expr(
            Column::DeletedName,
            Expr::value(deleted_name.map(str::to_owned)),
        )
}
