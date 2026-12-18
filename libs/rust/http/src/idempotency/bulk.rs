use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseTransaction, DbErr,
    EntityName, EntityTrait, QueryFilter, QueryTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::record::{
    Mode, check_identity, check_lifetime, check_replay, ids_json, insert_or_find, new_run,
    recorded_outcome, run_key, utc_time, with_claim_wait,
};
use super::{
    IdempotencyCaller, IdempotencyError, IdempotencyItem, IdempotencyKey, KeyedWrite,
    RecordedOutcome, RequestDigest, RouteCall,
};
use crate::entity::idempotency_item::{ActiveModel, Column, Entity, Model};
use crate::entity::idempotency_run::Entity as RunEntity;

/// Maximum number of items in one bulk registration call.
pub const MAX_BULK_ITEMS: usize = 1_000;
/// Route template for registering a bulk run.
pub const BULK_RUNS_ROUTE: &str = "/v1/namespaces/{namespace}/bulk-runs";

/// An index in the run's input and its resolved targets, absent for a refused item.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BulkItem {
    pub item: u32,
    #[builder(default = None)]
    pub target_ids: Option<Vec<Uuid>>,
}

/// Registers items for one command, with the run's tenant and default space as the one object ID.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BulkRegistration {
    pub caller: IdempotencyCaller,
    pub key: IdempotencyKey,
    pub call: RouteCall,
    /// The same whole-input SHA-256 digest accompanies every batch of the run.
    pub input_digest: RequestDigest,
    pub items: Vec<BulkItem>,
    pub received_at: SystemTime,
}

/// The current state of a registered index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemState {
    Done,
    Open,
    Refused,
}

/// Permission to run the item, its committed outcome, or a refusal of its claim.
#[derive(Debug)]
pub enum ItemClaim {
    Fresh(FreshItem),
    Recorded(RecordedOutcome),
    Refused,
}

/// A claim for one item with the command's route and the item's resolved targets.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ItemCall {
    pub caller: IdempotencyCaller,
    pub key: IdempotencyKey,
    pub item: IdempotencyItem,
    pub call: RouteCall,
    pub target_ids: Vec<Uuid>,
    pub digest: RequestDigest,
    pub received_at: SystemTime,
}

/// An item whose outcome belongs in the same transaction as the write.
#[derive(Debug)]
pub struct FreshItem {
    run_id: Uuid,
    item: u32,
}

impl FreshItem {
    /// Records the status and result IDs in the transaction that claimed the item.
    pub async fn record(
        self,
        transaction: &DatabaseTransaction,
        outcome: &RecordedOutcome,
    ) -> Result<(), IdempotencyError> {
        if outcome.erasure_entry_id.is_some() {
            return Err(
                DbErr::Custom("a bulk item records no erasure journal entry".into()).into(),
            );
        }
        let status =
            i16::try_from(outcome.status).map_err(|error| DbErr::Type(error.to_string()))?;
        ActiveModel {
            run_id: Set(self.run_id),
            item: Set(item_index(self.item)?),
            status: Set(Some(status)),
            result_ids: Set(Some(ids_json(&outcome.result_ids)?)),
            ..Default::default()
        }
        .update(transaction)
        .await?;
        Ok(())
    }
}

/// Registers a run and returns the states in input order, keeping the first row for each index.
pub async fn register_bulk_run(
    transaction: &DatabaseTransaction,
    registration: &BulkRegistration,
) -> Result<Vec<(u32, ItemState)>, IdempotencyError> {
    if registration.items.len() > MAX_BULK_ITEMS {
        return Err(IdempotencyError::TooManyItems);
    }
    let write = KeyedWrite {
        caller: registration.caller,
        key: registration.key,
        call: registration.call.clone(),
        digest: registration.input_digest,
        received_at: registration.received_at,
    };
    let run = new_run(&write, Mode::Bulk)?;
    let run_id = if let Some(first) = insert_or_find(transaction, &run, &write).await? {
        check_replay(&first, &run)?;
        first.id
    } else {
        run.id
    };
    Ok(register_items(transaction, run_id, run.received_at, &registration.items).await?)
}

/// Claims the item's row before domain work, waiting up to the claim timeout on Postgres.
pub async fn claim_item(
    transaction: &DatabaseTransaction,
    call: &ItemCall,
) -> Result<ItemClaim, IdempotencyError> {
    let index = item_index(call.item.get())?;
    let mut query = Entity::find()
        .filter(Column::Item.eq(index))
        .find_both_related(RunEntity)
        .filter(run_key(call.caller, call.key));
    QueryTrait::query(&mut query).lock_with_tables(LockType::Update, [Entity.table_ref()]);
    let Some((item, run)) = with_claim_wait(transaction, query.one(transaction)).await? else {
        return Ok(ItemClaim::Refused);
    };
    let received_at = utc_time(call.received_at)?.fixed_offset();
    check_lifetime(&run, received_at)?;
    check_identity(
        &run,
        call.call.tenant_id,
        &Mode::Bulk.to_value(),
        &call.call.method,
        &call.call.route,
    )?;
    let Some(target_ids) = item.target_ids else {
        return Ok(ItemClaim::Refused);
    };
    if ids_json(&call.target_ids)? != target_ids {
        return Err(IdempotencyError::KeyReused);
    }
    let digest = call.digest.as_bytes();
    if item.status.is_some() {
        if item.request_hash.as_deref() != Some(digest) {
            return Err(IdempotencyError::KeyReused);
        }
        return Ok(ItemClaim::Recorded(recorded_outcome(
            item.status,
            item.result_ids,
            None,
        )?));
    }
    ActiveModel {
        run_id: Set(run.id),
        item: Set(index),
        request_hash: Set(Some(digest.to_vec())),
        updated_at: Set(received_at),
        ..Default::default()
    }
    .update(transaction)
    .await?;
    Ok(ItemClaim::Fresh(FreshItem {
        run_id: run.id,
        item: call.item.get(),
    }))
}

async fn register_items(
    transaction: &DatabaseTransaction,
    run_id: Uuid,
    received_at: DateTime<FixedOffset>,
    items: &[BulkItem],
) -> Result<Vec<(u32, ItemState)>, DbErr> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    // A stable insertion order avoids opposing lock orders across overlapping batches.
    let mut unique = BTreeMap::new();
    for item in items {
        unique.entry(item_index(item.item)?).or_insert(item);
    }
    let rows = unique.iter().map(|(&index, item)| {
        Ok(ActiveModel {
            run_id: Set(run_id),
            item: Set(index),
            target_ids: Set(item.target_ids.as_deref().map(ids_json).transpose()?),
            created_at: Set(received_at),
            updated_at: Set(received_at),
            ..Default::default()
        })
    });
    Entity::insert_many(rows.collect::<Result<Vec<_>, DbErr>>()?)
        .on_conflict(
            OnConflict::columns([Column::RunId, Column::Item])
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(transaction)
        .await?;
    let states = Entity::find()
        .filter(Column::RunId.eq(run_id))
        .filter(Column::Item.is_in(unique.into_keys()))
        .all(transaction)
        .await?
        .into_iter()
        .map(|row| (row.item, item_state(&row)))
        .collect::<HashMap<_, _>>();
    items
        .iter()
        .map(|item| {
            let state = states
                .get(&item_index(item.item)?)
                .copied()
                .ok_or_else(|| {
                    DbErr::RecordNotFound("the idempotency item that owns the index".into())
                })?;
            Ok((item.item, state))
        })
        .collect()
}

fn item_index(item: u32) -> Result<i32, DbErr> {
    i32::try_from(item).map_err(|error| DbErr::Type(error.to_string()))
}

fn item_state(item: &Model) -> ItemState {
    match (item.target_ids.is_some(), item.status.is_some()) {
        (false, _) => ItemState::Refused,
        (true, false) => ItemState::Open,
        (true, true) => ItemState::Done,
    }
}
