use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_by_uuid_batched, for_results_batched, insert_batched};
use crate::entity::space_task_result_decision::{ActiveModel, Column, Entity, Model, Relation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultDecisionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TaskResultDecisionRepository<'_, C> {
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

    pub async fn for_task_by_id(
        &self,
        tenant: Uuid,
        task: Uuid,
        decision: Uuid,
    ) -> Result<Option<(Model, i64)>, DbErr> {
        use crate::entity::space_task_result as result;
        use sea_orm::{
            ColumnTrait, EntityTrait, JoinType, QueryFilter, QuerySelect, RelationTrait,
        };
        let row = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(decision))
            .join(JoinType::InnerJoin, Relation::SpaceTaskResult.def())
            .filter(result::Column::TenantId.eq(tenant))
            .filter(result::Column::TaskId.eq(task))
            .select_also(result::Entity)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(decision, result)| result.map(|result| (decision, result.version))))
    }

    pub async fn by_ids_with_version(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<(Model, i64)>, DbErr> {
        use crate::entity::space_task_result as result;
        use sea_orm::{
            ColumnTrait, EntityTrait, JoinType, QueryFilter, QuerySelect, RelationTrait,
        };
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .join(JoinType::InnerJoin, Relation::SpaceTaskResult.def())
            .filter(result::Column::TenantId.eq(tenant))
            .select_also(result::Entity)
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(decision, result)| result.map(|result| (decision, result.version)))
            .collect())
    }

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }
}
