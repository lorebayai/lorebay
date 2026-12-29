use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, CommonTableExpression, Expr, ExprTrait, OnConflict, Query};
use sea_orm::{
    ActiveEnum, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use uuid::Uuid;

use crate::delivery::{DeliveryState, RELAY_PURPOSE, SLOT_KEEP};
use crate::digest::LocalDay;
use crate::entity::notification_delivery::{Column as DeliveryColumn, Entity as DeliveryEntity};
use crate::entity::notification_relay_item::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy)]
pub(crate) struct RelayPartition {
    pub(crate) tenant: Uuid,
    pub(crate) person: Uuid,
    pub(crate) account: Uuid,
}

pub(crate) struct RelayItemRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> RelayItemRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        for batch in rows.chunks(100) {
            Entity::insert_many(batch.iter().cloned())
                .on_conflict(
                    OnConflict::columns([Column::EventId, Column::PersonId])
                        .do_nothing()
                        .to_owned(),
                )
                .try_insert()
                .exec_without_returning(self.connection)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn unassigned_partitions(
        &self,
        after: Option<RelayPartition>,
        limit: u64,
    ) -> Result<Vec<RelayPartition>, DbErr> {
        let scope = [Column::TenantId, Column::PersonId, Column::AccountId];
        let mut query = Entity::find()
            .select_only()
            .columns(scope)
            .filter(Column::DeliveryId.is_null())
            .distinct()
            .order_by_asc(Column::TenantId)
            .order_by_asc(Column::PersonId)
            .order_by_asc(Column::AccountId)
            .limit(limit);
        if let Some(after) = after {
            query = query.filter(Expr::tuple(scope.map(Expr::col)).gt(Expr::tuple(
                [after.tenant, after.person, after.account].map(Expr::val),
            )));
        }
        let rows = query
            .into_tuple::<(Uuid, Uuid, Uuid)>()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(tenant, person, account)| RelayPartition {
                tenant,
                person,
                account,
            })
            .collect())
    }

    pub(crate) async fn assigned(
        &self,
        delivery: Uuid,
        partition: RelayPartition,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::DeliveryId.eq(delivery))
            .filter(Column::AccountId.eq(partition.account))
            .filter(Column::TenantId.eq(partition.tenant))
            .filter(Column::PersonId.eq(partition.person))
            .order_by_asc(Column::DecidedAt)
            .order_by_asc(Column::EventId)
            .all(self.connection)
            .await
    }

    pub(crate) async fn sent_events(
        &self,
        account: Uuid,
        events: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        let copies = Query::select()
            .column(DeliveryColumn::Id)
            .from(DeliveryEntity)
            .and_where(DeliveryColumn::RecipientId.eq(account))
            .and_where(DeliveryColumn::Purpose.eq(RELAY_PURPOSE))
            .and_where(DeliveryColumn::State.eq(DeliveryState::Sent.to_value()))
            .take();
        Entity::find()
            .select_only()
            .column(Column::EventId)
            .filter(Column::AccountId.eq(account))
            .filter(Column::EventId.is_in(events.iter().copied()))
            .filter(Column::DeliveryId.in_subquery(copies))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn copied_decisions_between(
        &self,
        accounts: &[Uuid],
        tenant: Uuid,
        start: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
    ) -> Result<Vec<(Uuid, DateTimeWithTimeZone)>, DbErr> {
        let copies = Query::select()
            .column(DeliveryColumn::Id)
            .from(DeliveryEntity)
            .and_where(DeliveryColumn::RecipientId.is_in(accounts.iter().copied()))
            .and_where(DeliveryColumn::TenantId.eq(tenant))
            .and_where(DeliveryColumn::Purpose.eq(RELAY_PURPOSE))
            .and_where(DeliveryColumn::State.is_in([
                DeliveryState::Pending.to_value(),
                DeliveryState::Sent.to_value(),
            ]))
            .take();
        Entity::find()
            .select_only()
            .columns([Column::AccountId, Column::DecidedAt])
            .filter(Column::DeliveryId.in_subquery(copies))
            .filter(Column::DecidedAt.gte(start))
            .filter(Column::DecidedAt.lt(end))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn drop_before(
        &self,
        partition: RelayPartition,
        released_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(partition.unassigned())
            .filter(Column::DecidedAt.lte(released_at))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn first_unassigned(
        &self,
        partition: RelayPartition,
        from: Option<DateTime<Utc>>,
    ) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::DecidedAt)
            .filter(partition.unassigned())
            .order_by_asc(Column::DecidedAt)
            .limit(1);
        if let Some(from) = from {
            query = query.filter(Column::DecidedAt.gte(from.fixed_offset()));
        }
        query.into_tuple().one(self.connection).await
    }

    pub(crate) async fn first_assigned(
        &self,
        delivery: Uuid,
    ) -> Result<Option<(DateTimeWithTimeZone, Uuid, DateTimeWithTimeZone)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::DecidedAt, Column::EventId, Column::KeptUntil])
            .filter(Column::DeliveryId.eq(delivery))
            .order_by_asc(Column::DecidedAt)
            .order_by_asc(Column::EventId)
            .limit(1)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub(crate) async fn assign(
        &self,
        partition: RelayPartition,
        delivery: Uuid,
        now: DateTime<Utc>,
        held_day: Option<&LocalDay>,
    ) -> Result<u64, DbErr> {
        let release = Alias::new("relay_release");
        let prompt = Alias::new("prompt");
        let prompts = Query::select()
            .expr(Expr::val(1))
            .from(Entity)
            .cond_where(partition.unassigned())
            .and_where(Column::Held.eq(false))
            .take();
        let mode = Query::select()
            .expr_as(Expr::exists(prompts), prompt.clone())
            .take();
        // Freeze the release mode before the update changes which rows count as prompts.
        let mode = CommonTableExpression::new()
            .table_name(release.clone())
            .materialized(true)
            .query(mode)
            .to_owned();
        let prompt = Expr::col((release.clone(), prompt));
        let held_slot = held_day.map_or(now, |day| day.ends_at);
        let kept_until = Expr::case(prompt.clone(), (now + SLOT_KEEP).fixed_offset())
            .finally((held_slot + SLOT_KEEP).fixed_offset());
        let mut due = Condition::any().add(prompt);
        if let Some(day) = held_day {
            let ranges = day.ranges.iter().fold(Condition::any(), |ranges, span| {
                ranges.add(
                    Condition::all()
                        .add(Column::DecidedAt.gte(span.start.fixed_offset()))
                        .add(Column::DecidedAt.lt(span.end.fixed_offset())),
                )
            });
            due = due.add(Condition::all().add(Column::Held.eq(true)).add(ranges));
        }
        let assignment = Query::update()
            .table(Entity)
            .from(release)
            .value(Column::DeliveryId, delivery)
            .value(Column::KeptUntil, kept_until)
            .cond_where(partition.unassigned())
            .cond_where(due)
            .with_cte(mode)
            .take();
        Ok(self.connection.execute(&assignment).await?.rows_affected())
    }
}

impl RelayPartition {
    fn unassigned(self) -> Condition {
        Condition::all()
            .add(Column::TenantId.eq(self.tenant))
            .add(Column::PersonId.eq(self.person))
            .add(Column::AccountId.eq(self.account))
            .add(Column::DeliveryId.is_null())
    }
}
