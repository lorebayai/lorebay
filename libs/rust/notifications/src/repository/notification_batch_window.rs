use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, FromQueryResult, Iterable, QueryFilter,
    QuerySelect, QueryTrait,
};
use uuid::Uuid;

use crate::entity::notification_batch_window::{ActiveModel, Column, Entity, Model};
use crate::repository::notification_delivery::BatchFilter;

pub(crate) struct BatchWindowRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> BatchWindowRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn anchors(
        &self,
        filter: &BatchFilter<'_>,
    ) -> Result<Vec<(Uuid, DateTimeWithTimeZone)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::PersonId, Column::HourStartedAt])
            .filter(Column::PersonId.is_in(filter.people.iter().copied()))
            .filter(Column::TenantId.eq(filter.tenant))
            .filter(Column::AgentId.eq(filter.agent))
            .filter(Column::HourStartedAt.gt(filter.after))
            .filter(Column::HourStartedAt.lte(filter.through))
            .filter(Column::EventId.is_null())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn admit_members(&self, rows: Vec<ActiveModel>) -> Result<Vec<Model>, DbErr> {
        let conflict = OnConflict::columns([
            Column::PersonId,
            Column::TenantId,
            Column::AgentId,
            Column::EventId,
        ])
        .target_and_where(Column::EventId.is_not_null())
        .do_nothing()
        .to_owned();
        self.returning_inserts(rows, conflict).await
    }

    pub(crate) async fn increment(&self, rows: Vec<ActiveModel>) -> Result<Vec<Model>, DbErr> {
        let conflict = OnConflict::columns([
            Column::PersonId,
            Column::TenantId,
            Column::AgentId,
            Column::HourStartedAt,
        ])
        .target_and_where(Column::EventId.is_null())
        .value(Column::Count, Expr::col((Entity, Column::Count)).add(1))
        .to_owned();
        self.returning_inserts(rows, conflict).await
    }

    async fn returning_inserts(
        &self,
        rows: Vec<ActiveModel>,
        conflict: OnConflict,
    ) -> Result<Vec<Model>, DbErr> {
        let mut inserted = Vec::new();
        for batch in rows.chunks(INSERT_BATCH) {
            let mut query = Entity::insert_many(batch.iter().cloned())
                .on_conflict(conflict.clone())
                .as_query()
                .to_owned();
            query.returning(Query::returning().columns(Column::iter()));
            for row in self.connection.query_all(&query).await? {
                inserted.push(Model::from_query_result(&row, "")?);
            }
        }
        Ok(inserted)
    }
}

// Eight values per row, plus one for the increment, fit below 999 SQL parameters.
const INSERT_BATCH: usize = 124;
