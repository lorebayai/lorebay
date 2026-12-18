use std::sync::Arc;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType, OnConflict, Order, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryResult, QueryTrait,
};
use uuid::Uuid;

use crate::entity::notification::{Column as UpdateColumn, Entity as UpdateEntity};
use crate::entity::notification_read::{Column, Entity};
use crate::repository::notification_generation::active_generation;

pub(crate) struct NotificationReadRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> NotificationReadRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn delete_disappeared(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::NotificationId.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn delete(&self, account_id: Uuid, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut delete = Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::NotificationId.in_subquery(owned_updates(account_id, ids)))
            .into_query();
        delete.returning(Query::returning().columns([Column::NotificationId]));
        read_notification_ids(&self.connection.query_all(&delete).await?)
    }

    pub(crate) async fn insert(
        &self,
        account_id: Uuid,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut updates = owned_updates(account_id, ids);
        // Keep the selected updates present until their read rows commit.
        updates
            .column(UpdateColumn::AccountId)
            .expr(now)
            .order_by(UpdateColumn::Id, Order::Asc)
            .lock(LockType::KeyShare);
        let mut insert = Query::insert();
        insert
            .into_table(Entity)
            .columns([Column::NotificationId, Column::AccountId, Column::ReadAt])
            .select_from(updates)
            .map_err(|error| DbErr::TryIntoErr {
                from: "update selection",
                into: "read state insert",
                source: Arc::new(error),
            })?
            .on_conflict(
                OnConflict::column(Column::NotificationId)
                    .do_nothing()
                    .to_owned(),
            )
            .returning(Query::returning().columns([Column::NotificationId]));
        read_notification_ids(&self.connection.query_all(&insert).await?)
    }
}

fn read_notification_ids(rows: &[QueryResult]) -> Result<Vec<Uuid>, DbErr> {
    rows.iter().map(|row| row.try_get_by_index(0)).collect()
}

fn owned_updates(account_id: Uuid, ids: &[Uuid]) -> SelectStatement {
    Query::select()
        .column(UpdateColumn::Id)
        .from(UpdateEntity)
        .and_where(UpdateColumn::AccountId.eq(account_id))
        .and_where(UpdateColumn::Generation.in_subquery(active_generation()))
        .and_where(Expr::col(UpdateColumn::Id).is_in(ids.iter().copied()))
        .to_owned()
}
