use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, QueryTrait,
};
use uuid::Uuid;

use crate::entity::notification::{Column as UpdateColumn, Entity as UpdateEntity};
use crate::entity::notification_code::{Column, Entity};

pub(crate) type CodeCandidate = (Uuid, Uuid);

pub(crate) struct NotificationCodeRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> NotificationCodeRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn expired_before(
        &self,
        cutoff: DateTimeWithTimeZone,
        limit: u64,
    ) -> Result<Vec<CodeCandidate>, DbErr> {
        self.candidates(expired(cutoff), limit).await
    }

    pub(crate) async fn awaiting_disappearance(
        &self,
        limit: u64,
    ) -> Result<Vec<CodeCandidate>, DbErr> {
        self.candidates(awaiting_disappearance(), limit).await
    }

    async fn candidates(&self, eligible: Expr, limit: u64) -> Result<Vec<CodeCandidate>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::NotificationId, Column::AccountId])
            .filter(eligible)
            .order_by_asc(Column::HeldUntil)
            .order_by_asc(Column::NotificationId)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn lock_codes(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres && !ids.is_empty() {
            Entity::find()
                .select_only()
                .column(Column::NotificationId)
                .filter(Column::NotificationId.is_in(ids.iter().copied()))
                .order_by_asc(Column::AccountId)
                .order_by_asc(Column::Code)
                .lock_exclusive()
                .into_tuple::<Uuid>()
                .all(self.connection)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn mark_disappeared(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::AwaitingDisappearance, Expr::val(true))
            .filter(Column::NotificationId.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn anchor_hold(
        &self,
        candidates: &[CodeCandidate],
        held_until: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let deadline = Expr::case(Column::HeldUntil.lt(held_until), held_until)
            .finally(Expr::col(Column::HeldUntil));
        Entity::update_many()
            .col_expr(Column::HeldUntil, deadline.into())
            .col_expr(Column::AwaitingDisappearance, Expr::val(false))
            .filter(Column::NotificationId.is_in(candidates.iter().map(|&(id, _)| id)))
            .filter(awaiting_disappearance())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn delete_expired(
        &self,
        cutoff: DateTimeWithTimeZone,
        candidates: &[CodeCandidate],
    ) -> Result<Vec<Uuid>, DbErr> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut delete = Entity::delete_many()
            .filter(
                Expr::tuple([Column::NotificationId, Column::AccountId].map(Expr::col)).is_in(
                    candidates
                        .iter()
                        .map(|&(id, account)| Expr::tuple([Expr::val(id), Expr::val(account)])),
                ),
            )
            .filter(expired(cutoff))
            .into_query();
        delete.returning(Query::returning().columns([Column::AccountId]));
        self.connection
            .query_all(&delete)
            .await?
            .iter()
            .map(|row| row.try_get_by_index(0))
            .collect()
    }
}

fn expired(cutoff: DateTimeWithTimeZone) -> Expr {
    Column::AwaitingDisappearance
        .eq(false)
        .and(Column::HeldUntil.lt(cutoff))
        .and(update_absent())
}

fn awaiting_disappearance() -> Expr {
    Column::AwaitingDisappearance.eq(true).and(update_absent())
}

fn update_absent() -> Expr {
    let update = Query::select()
        .expr(1)
        .from(UpdateEntity)
        .and_where(
            Expr::col((UpdateEntity, UpdateColumn::Id))
                .eq(Expr::col((Entity, Column::NotificationId))),
        )
        .take();
    Expr::exists(update).not()
}
