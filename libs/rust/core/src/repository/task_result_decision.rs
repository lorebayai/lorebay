use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    delete_by_uuid_batched, for_results_batched, insert_batched,
    result_ids_matching_keyword_batched,
};
use crate::entity::space_task_result_decision::{ActiveModel, Column, Entity, Model};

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

    pub async fn delete_for_results(&self, result_ids: &[Uuid]) -> Result<(), DbErr> {
        delete_by_uuid_batched::<Entity, _>(self.connection, Column::TaskResultId, result_ids).await
    }

    pub async fn result_ids_matching_keyword(
        &self,
        result_ids: &[Uuid],
        keyword: &str,
    ) -> Result<Vec<Uuid>, DbErr> {
        result_ids_matching_keyword_batched::<Entity, _>(
            self.connection,
            Column::TaskResultId,
            &[
                Column::Choice,
                Column::Reason,
                Column::AlternativesRuledOut,
                Column::DeadEnds,
            ],
            result_ids,
            keyword,
        )
        .await
    }
}
