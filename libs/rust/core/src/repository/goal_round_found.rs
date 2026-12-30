use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, insert_batched, unique_uuids};
use crate::entity::space_goal_round_found::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRoundFoundRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalRoundFoundRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn for_rounds(&self, tenant: Uuid, rounds: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(rounds).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::RoundId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::RoundId)
                    .order_by_asc(Column::Position)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}
