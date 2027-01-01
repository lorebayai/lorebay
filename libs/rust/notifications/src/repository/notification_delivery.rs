use std::collections::{BTreeSet, HashMap, HashSet};

use sea_orm::prelude::{DateTimeWithTimeZone, Json};
use sea_orm::sea_query::{
    Asterisk, Expr, ExprTrait, Func, InsertStatement, LockBehavior, LockType, OnConflict, Query,
};
use sea_orm::{
    ActiveEnum, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, DeriveIden, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select, Set,
};
use uuid::Uuid;

use crate::delivery::{DIGEST_PURPOSE, DeliveryState, NOTICE_PURPOSE, REQUEST_PURPOSE};
use crate::entity::notification_delivery::{ActiveModel, Column, Entity, Model};

pub(crate) struct DeliveryRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> DeliveryRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn insert_many(&self, rows: &[ActiveModel]) -> Result<(), DbErr> {
        // Keep the number of bound columns below SQLite's parameter limit.
        for batch in rows.chunks(INSERT_BATCH) {
            self.connection.execute(&insert_intents(batch)).await?;
        }
        Ok(())
    }

    pub(crate) async fn insert_digest_intents(
        &self,
        rows: &[ActiveModel],
    ) -> Result<HashSet<Uuid>, DbErr> {
        let mut inserted = HashSet::new();
        for batch in rows.chunks(INSERT_BATCH) {
            let mut query = insert_intents(batch);
            query.returning(Query::returning().columns([Column::RecipientId]));
            for row in self.connection.query_all(&query).await? {
                inserted.insert(row.try_get("", "recipient_id")?);
            }
        }
        Ok(inserted)
    }

    pub(crate) async fn insert_relay(&self, row: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(row)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn list_for_recipient(&self, recipient: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RecipientId.eq(recipient))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// The `(source_key, type_key)` of each of these events already mailed to the account on its own.
    pub(crate) async fn sent_notices(
        &self,
        recipient: Uuid,
        source_keys: Vec<String>,
    ) -> Result<HashSet<(String, String)>, DbErr> {
        if source_keys.is_empty() {
            return Ok(HashSet::new());
        }
        // The state is checked here: a term on it leads SQLite to the state index and every sent row.
        let notices: Vec<(String, String, DeliveryState)> = Entity::find()
            .select_only()
            .columns([Column::SourceKey, Column::TypeKey, Column::State])
            .filter(Column::SourceKey.is_in(BTreeSet::from_iter(source_keys)))
            .filter(Column::RecipientId.eq(recipient))
            .filter(Column::Purpose.eq(NOTICE_PURPOSE))
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(notices
            .into_iter()
            .filter(|(.., state)| *state == DeliveryState::Sent)
            .map(|(source_key, type_key, _)| (source_key, type_key))
            .collect())
    }

    pub(crate) async fn claim_due(
        &self,
        now: DateTimeWithTimeZone,
        claim_until: DateTimeWithTimeZone,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = due_locked(self.connection, now)
            .filter(Column::ExpiresAt.gt(now))
            .order_by_asc(Column::Lane)
            .order_by_asc(Column::NextAttemptAt)
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await?;
        if !rows.is_empty() {
            Entity::update_many()
                .col_expr(Column::Attempts, Expr::col(Column::Attempts).add(1))
                .col_expr(Column::NextAttemptAt, claim_until.into())
                .col_expr(Column::UpdatedAt, now.into())
                .filter(Column::Id.is_in(rows.iter().map(|row| row.id)))
                .exec(self.connection)
                .await?;
            for row in &mut rows {
                row.attempts += 1;
                row.next_attempt_at = claim_until;
                row.updated_at = now;
            }
        }
        Ok(rows)
    }

    pub(crate) async fn expire_due(
        &self,
        now: DateTimeWithTimeZone,
        limit: u64,
    ) -> Result<u64, DbErr> {
        let due = due_locked(self.connection, now)
            .select_only()
            .column(Column::Id)
            .filter(Column::ExpiresAt.lte(now))
            .order_by_asc(Column::NextAttemptAt)
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
        if due.is_empty() {
            return Ok(0);
        }
        Ok(Entity::update_many()
            .set(ActiveModel {
                state: Set(DeliveryState::Failed.to_value()),
                reason: Set(Some("expired".into())),
                provider_status: Set(None),
                address: Set(None),
                updated_at: Set(now),
                ..Default::default()
            })
            .filter(Column::Id.is_in(due))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub(crate) async fn skip_deleted(
        &self,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .set(ActiveModel {
                state: Set(DeliveryState::Skipped.to_value()),
                reason: Set(Some("no_access".into())),
                provider_status: Set(None),
                address: Set(None),
                updated_at: Set(now),
                ..Default::default()
            })
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub(crate) async fn update_claim(
        &self,
        id: Uuid,
        attempts: i32,
        changes: ActiveModel,
    ) -> Result<bool, DbErr> {
        Ok(Entity::update_many()
            .set(changes)
            .filter(claim_owner(id, attempts))
            .exec(self.connection)
            .await?
            .rows_affected
            == 1)
    }

    pub(crate) async fn freeze_digest_start(
        &self,
        digest: &Model,
        start: DateTimeWithTimeZone,
        now: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::DigestWindowStartedAt, start.into())
            .col_expr(Column::UpdatedAt, now.into())
            .filter(claim_owner(digest.id, digest.attempts))
            .filter(Column::DigestWindowStartedAt.is_null())
            .exec(self.connection)
            .await?
            .rows_affected
            == 1)
    }

    pub(crate) async fn prior_digest_slot(
        &self,
        digest: &Model,
        floor: DateTimeWithTimeZone,
        end: DateTimeWithTimeZone,
    ) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::SlotAt)
            .filter(Column::RecipientId.eq(digest.recipient_id))
            .filter(Column::TenantId.eq(digest.tenant_id))
            .filter(Column::PersonId.eq(digest.person_id))
            .filter(Column::Purpose.eq(DIGEST_PURPOSE))
            .filter(Column::State.eq(DeliveryState::Sent.to_value()))
            .filter(Column::SlotAt.gt(floor))
            .filter(Column::SlotAt.lt(end))
            .order_by_desc(Column::SlotAt)
            .limit(1)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub(crate) async fn oldest_due_by_lane(
        &self,
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<(i16, DateTimeWithTimeZone, i64)>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Lane)
            .column_as(
                Expr::from(Func::min(Expr::col(Column::NextAttemptAt))),
                "oldest",
            )
            .column_as(Expr::from(Func::count(Expr::col(Asterisk))), "pending")
            .filter(due_pending(now))
            .group_by(Column::Lane)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn existing_recipients(
        &self,
        source_key: &str,
        purpose: &str,
        recipients: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::RecipientId)
            .filter(Column::SourceKey.eq(source_key))
            .filter(Column::Purpose.eq(purpose))
            .filter(Column::RecipientId.is_in(recipients.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// The requests the accounts hold sent intents, or pending ones not yet expired, of one type for in a tenant, oldest first.
    pub(crate) async fn pending_or_sent_request_intents(
        &self,
        accounts: &[Uuid],
        tenant: Uuid,
        type_key: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<(Uuid, Uuid, Json)>, DbErr> {
        let live = Condition::any()
            .add(Column::State.eq(DeliveryState::Sent.to_value()))
            .add(
                Condition::all()
                    .add(Column::State.eq(DeliveryState::Pending.to_value()))
                    .add(Column::ExpiresAt.gt(now)),
            );
        let mut rows = Vec::new();
        for batch in accounts.chunks(900) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::RecipientId, Column::RecordId, Column::Fields])
                    .filter(Column::RecipientId.is_in(batch.iter().copied()))
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::Purpose.eq(REQUEST_PURPOSE))
                    .filter(live.clone())
                    .filter(Column::TypeKey.eq(type_key))
                    .order_by_asc(Column::CreatedAt)
                    .order_by_asc(Column::Id)
                    .into_tuple::<(Uuid, Option<Uuid>, Json)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows
            .into_iter()
            .filter_map(|(account, request, fields)| Some((account, request?, fields)))
            .collect())
    }

    pub(crate) async fn batch_associations(
        &self,
        filter: &BatchFilter<'_>,
    ) -> Result<Vec<(Uuid, DateTimeWithTimeZone, String)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::PersonId, Column::BatchStartedAt, Column::Purpose])
            .filter(Column::PersonId.is_in(filter.people.iter().copied()))
            .filter(Column::TenantId.eq(filter.tenant))
            .filter(Column::AgentId.eq(filter.agent))
            .filter(Column::BatchStartedAt.gt(filter.after))
            .filter(Column::BatchStartedAt.lte(filter.through))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn expired_slots(
        &self,
        now: DateTimeWithTimeZone,
        limit: u64,
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(expired_slot(now))
            .order_by_asc(Column::KeptUntil)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn event_retention_page(
        &self,
        now: DateTimeWithTimeZone,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, bool)>, DbErr> {
        let mut page = Entity::find()
            .select_only()
            .column(Column::Id)
            .column_as(prunable(now), "prunable")
            .filter(Column::EventId.is_not_null())
            .order_by_asc(Column::Id)
            .limit(limit);
        if let Some(after) = after {
            page = page.filter(Column::Id.gt(after));
        }
        page.into_tuple().all(self.connection).await
    }

    pub(crate) async fn delete_prunable(
        &self,
        now: DateTimeWithTimeZone,
        ids: &[Uuid],
    ) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(prunable(now))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn digest_slot_tenants(
        &self,
        slots: &[DigestSlotRead<'_>],
    ) -> Result<HashMap<Uuid, Vec<Uuid>>, DbErr> {
        let mut tenants: HashMap<_, Vec<_>> = HashMap::new();
        // Keep three parameters per slot under SQLite's bind and expression depth limits.
        for batch in slots.chunks(300) {
            let scopes = batch
                .iter()
                .fold(Condition::any(), |scopes, &(account, slot, suffix)| {
                    scopes.add(
                        Condition::all()
                            .add(Column::RecipientId.eq(account))
                            .add(Column::SlotAt.eq(slot))
                            .add(Column::SourceKey.ends_with(suffix)),
                    )
                });
            let issued = Entity::find()
                .select_only()
                .columns([Column::RecipientId, Column::TenantId])
                .filter(Column::Purpose.eq(DIGEST_PURPOSE))
                .filter(scopes)
                .into_tuple::<(Uuid, Uuid)>()
                .all(self.connection)
                .await?;
            for (account, tenant) in issued {
                tenants.entry(account).or_default().push(tenant);
            }
        }
        Ok(tenants)
    }

    pub(crate) async fn digest_sources_for_accounts(
        &self,
        accounts: &[Uuid],
    ) -> Result<HashMap<Uuid, HashSet<String>>, DbErr> {
        let mut sources: HashMap<Uuid, HashSet<String>> = HashMap::new();
        for batch in accounts.chunks(ACCOUNT_BATCH) {
            for (recipient, source_key) in Entity::find()
                .select_only()
                .columns([Column::RecipientId, Column::SourceKey])
                .filter(Column::RecipientId.is_in(batch.iter().copied()))
                .filter(Column::Purpose.eq(DIGEST_PURPOSE))
                .into_tuple::<(Uuid, String)>()
                .all(self.connection)
                .await?
            {
                sources.entry(recipient).or_default().insert(source_key);
            }
        }
        Ok(sources)
    }

    pub(crate) async fn has_slot_period(
        &self,
        account: Uuid,
        purpose: &str,
        period_suffix: &str,
    ) -> Result<bool, DbErr> {
        Ok(Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::RecipientId.eq(account))
            .filter(Column::Purpose.eq(purpose))
            .filter(Column::SourceKey.ends_with(period_suffix))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?
            .is_some())
    }
}

const ACCOUNT_BATCH: usize = 900;
const INSERT_BATCH: usize = 25;

fn insert_intents(rows: &[ActiveModel]) -> InsertStatement {
    Entity::insert_many(rows.iter().cloned())
        .on_conflict(
            OnConflict::columns([Column::SourceKey, Column::RecipientId, Column::Purpose])
                .do_nothing()
                .to_owned(),
        )
        .as_query()
        .to_owned()
}

pub(crate) struct BatchFilter<'a> {
    pub(crate) people: &'a [Uuid],
    pub(crate) tenant: Uuid,
    pub(crate) agent: Uuid,
    pub(crate) after: DateTimeWithTimeZone,
    pub(crate) through: DateTimeWithTimeZone,
}

pub(crate) type DigestSlotRead<'a> = (Uuid, DateTimeWithTimeZone, &'a str);

#[derive(DeriveIden)]
enum Event {
    Id,
    Table,
}

fn expired_slot(now: DateTimeWithTimeZone) -> Condition {
    Condition::all()
        .add(Column::SlotAt.is_not_null())
        .add(Column::KeptUntil.lt(now))
}

// A live event can be replayed; a slot row names no event, so only its time holds it.
fn prunable(now: DateTimeWithTimeZone) -> Expr {
    Column::KeptUntil.lt(now).and(event_is_gone())
}

fn event_is_gone() -> Expr {
    // The UUID is Core's durable event identity, indexed independently of log order.
    let event = Query::select()
        .expr(Expr::val(1))
        .from(Event::Table)
        .and_where(Expr::col((Event::Table, Event::Id)).eq(Expr::col((Entity, Column::EventId))))
        .take();
    Expr::not_exists(event)
}

fn claim_owner(id: Uuid, attempts: i32) -> Condition {
    Condition::all()
        .add(Column::Id.eq(id))
        .add(Column::State.eq(DeliveryState::Pending.to_value()))
        .add(Column::Attempts.eq(attempts))
}

fn due_pending(now: DateTimeWithTimeZone) -> Condition {
    Condition::all()
        .add(Column::State.eq(DeliveryState::Pending.to_value()))
        .add(Column::NextAttemptAt.lte(now))
}

fn due_locked(connection: &impl ConnectionTrait, now: DateTimeWithTimeZone) -> Select<Entity> {
    let query = Entity::find().filter(due_pending(now));
    if connection.get_database_backend() == DbBackend::Postgres {
        query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
    } else {
        // SQLite's immediate transaction already excludes concurrent writers.
        query
    }
}
