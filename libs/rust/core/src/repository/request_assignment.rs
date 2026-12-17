use std::collections::BTreeSet;

use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_request_assignment::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestAssignmentRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> RequestAssignmentRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
    pub async fn for_requests(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.is_in(ids.iter().copied()))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn delete_for_requests(&self, request_ids: &[Uuid]) -> Result<(), DbErr> {
        let ids: Vec<_> = request_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for chunk in ids.chunks(500) {
            Entity::delete_many()
                .filter(Column::RequestId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }
}
