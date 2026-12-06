use sea_orm::sea_query::{Query, SelectStatement};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};

use crate::entity::notification_generation::{ActiveModel, Column, Entity, Model};
use crate::generation::GenerationState;

pub(crate) struct NotificationGenerationRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> NotificationGenerationRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    /// Every row in generation order, locked first on Postgres.
    pub(crate) async fn lock_all(&self) -> Result<Vec<Model>, DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // Waits out a concurrent rebuild, switch or building batch; the reads that follow see what it committed.
            Entity::find().lock_exclusive().all(self.connection).await?;
        }
        Entity::find()
            .order_by_asc(Column::Generation)
            .all(self.connection)
            .await
    }

    /// The generation's row, share-locked on Postgres.
    pub(crate) async fn find_shared(&self, generation: i32) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(generation);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_shared();
        }
        query.one(self.connection).await
    }

    pub(crate) async fn find(&self, generation: i32) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(generation).one(self.connection).await
    }

    /// The lowest generation in the state.
    pub(crate) async fn first_in(&self, state: GenerationState) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::State.eq(state.to_value()))
            .order_by_asc(Column::Generation)
            .one(self.connection)
            .await
    }

    /// The rows in any of the states, ordered by state, then generation.
    pub(crate) async fn in_states(&self, states: &[GenerationState]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::State.is_in(states.iter().map(ActiveEnum::to_value)))
            .order_by_asc(Column::State)
            .order_by_asc(Column::Generation)
            .all(self.connection)
            .await
    }

    pub(crate) async fn insert(&self, row: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(row)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn update(&self, row: ActiveModel) -> Result<(), DbErr> {
        row.update(self.connection).await?;
        Ok(())
    }

    pub(crate) async fn delete(&self, generation: i32) -> Result<(), DbErr> {
        Entity::delete_by_id(generation)
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

/// Selects the active generation, so one statement reads one generation.
pub(crate) fn active_generation() -> SelectStatement {
    Query::select()
        .column((Entity, Column::Generation))
        .from(Entity)
        .and_where(Column::State.eq(GenerationState::Active.to_value()))
        .to_owned()
}
