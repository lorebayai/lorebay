use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use bytes::Bytes;
use chrono::{DateTime, NaiveDateTime, Utc};
use lorebay_database::Database;
use lorebay_jobs::JobContext;
use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, JoinType, OnConflict, Query};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait, Order, QueryFilter,
    QueryOrder, QueryResult, QuerySelect, QueryTrait, Set, TryInsertResult,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::tombstones::{
    CLOCK_MARGIN, TombstoneStamp, erase_key, lock_erasure_scopes, lock_order, record_tombstone,
    sample_tombstone_clock,
};
use super::{database_error, database_time, scope_kind};
use crate::entity::{
    erasure_entries as entries, erasure_journal_mark as marks, erasure_tombstones as tombstones,
    scope_keys,
};
use crate::{
    BlobStore, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    JOURNAL_ENTRY_MAX_BYTES, JournalEntry, PurgeClass, Scope, ScopeKind, StorageError,
};

// Fixed for correct restores: an entry keeps the lock it was written under, at least 42 days.
const MARK_MAX_AGE: Duration = Duration::from_secs(41 * 24 * 60 * 60);
const MARK_MARGIN: Duration = Duration::from_secs(24 * 60 * 60);
const ENTRY_VERSION: u8 = 1;
const NAME_TIME_FORMAT: &str = "%Y%m%dT%H%M%S%.6fZ";
const FORM_TIME_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.6fZ";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct EntryForm {
    version: u8,
    id: Uuid,
    created_at: String,
    parts: ErasureParts,
    tombstones: Vec<TombstoneForm>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct TombstoneForm {
    id: Uuid,
    cause: String,
    scope_kind: String,
    scope_id: Uuid,
    tenant_id: Option<Uuid>,
    space_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    covers_record_id: Option<Uuid>,
    class: String,
}

impl TombstoneForm {
    fn from_row(row: &QueryResult) -> Result<Self, StorageError> {
        Ok(Self {
            id: row.try_get("", "id").map_err(database_error)?,
            cause: row.try_get("", "cause").map_err(database_error)?,
            class: row.try_get("", "class").map_err(database_error)?,
            scope_kind: row.try_get("", "scope_kind").map_err(database_error)?,
            scope_id: row.try_get("", "scope_id").map_err(database_error)?,
            tenant_id: row.try_get("", "tenant_id").map_err(database_error)?,
            space_id: row.try_get("", "space_id").map_err(database_error)?,
            covers_record_id: row
                .try_get("", "covers_record_id")
                .map_err(database_error)?,
        })
    }

    fn erasure(&self) -> Result<Erasure, StorageError> {
        Ok(Erasure {
            scope: Scope {
                kind: scope_kind(&self.scope_kind)?,
                id: self.scope_id,
            },
            tenant_id: self.tenant_id,
            space_id: self.space_id,
            covers_record: self.covers_record_id,
            cause: ErasureCause::parse(&self.cause)?,
            class: PurgeClass::parse(&self.class)?,
        })
    }
}

/// Journals unjournaled entries oldest first for the record and its tombstone owners.
/// An empty `tombstone_ids` list journals only the record's own `entry_id`.
/// Confirms all in one write; without `erasure_journal` it does nothing. Errors propagate.
/// Each append gets `storage_timeout`.
pub async fn journal_entry(
    database: &Database,
    store: &dyn BlobStore,
    storage_timeout: Duration,
    record: &ErasureRecord,
) -> Result<(), StorageError> {
    if store.capabilities().erasure_journal.is_none() {
        return Ok(());
    }
    let batch = record_entries(database.connection(), record).await?;
    if batch.is_empty() {
        return Ok(());
    }
    let forms = entry_forms(database.connection(), &batch).await?;
    for (_, form) in &forms {
        append(store, form, storage_timeout).await?;
    }
    let ids: Vec<_> = batch.iter().map(|entry| entry.id).collect();
    database
        .write(async |tx| set_journaled(tx, &ids).await)
        .await
        .map_err(StorageError::from)
}

/// Finds a pending journal entry by its tombstone's unique scope and cause.
pub async fn unjournaled_entry_for_scope<C: ConnectionTrait>(
    db: &C,
    tenant_id: Uuid,
    scope: Scope,
    cause: ErasureCause,
) -> Result<Option<ErasureRecord>, StorageError> {
    use tombstones::{Column as T, Entity as Tombstones};
    let pending = entries::Entity::find()
        .select_only()
        .column(entries::Column::Id)
        .filter(entries::Column::JournaledAt.is_null())
        .into_query();
    let row = Tombstones::find()
        .select_only()
        .columns([T::EntryId, T::Id])
        .filter(T::TenantId.eq(tenant_id))
        .filter(T::ScopeKind.eq(scope.kind.as_str()))
        .filter(T::ScopeId.eq(scope.id))
        .filter(T::Cause.eq(cause.as_str()))
        .filter(T::EntryId.in_subquery(pending))
        .into_tuple::<(Uuid, Uuid)>()
        .one(db)
        .await
        .map_err(database_error)?;
    Ok(row.map(|(entry_id, id)| ErasureRecord {
        entry_id,
        tombstone_ids: vec![id],
    }))
}

/// Returns unjournaled erasure entries (oldest first) for `tenant_id` and `scope_kind` with their `ErasureParts`.
pub async fn unjournaled_entries_for_tenant<C: ConnectionTrait>(
    db: &C,
    tenant_id: Uuid,
    scope_kind: ScopeKind,
) -> Result<Vec<(ErasureRecord, ErasureParts)>, StorageError> {
    use entries::{Column as E, Entity as Entries};
    use tombstones::{Column as T, Entity as Tombstones};
    let query = Query::select()
        .column((Entries, E::Id))
        .column((Entries, E::Parts))
        .column((Tombstones, T::Id))
        .from(Entries)
        .join(
            JoinType::InnerJoin,
            Tombstones,
            Expr::col((Tombstones, T::EntryId)).eq(Expr::col((Entries, E::Id))),
        )
        .and_where(Expr::col((Entries, E::JournaledAt)).is_null())
        .and_where(Expr::col((Tombstones, T::TenantId)).eq(tenant_id))
        .and_where(Expr::col((Tombstones, T::ScopeKind)).eq(scope_kind.as_str()))
        .order_by((Entries, E::CreatedAt), Order::Asc)
        .order_by((Entries, E::Id), Order::Asc)
        .order_by((Tombstones, T::Id), Order::Asc)
        .to_owned();
    let rows = db.query_all(&query).await.map_err(database_error)?;
    let mut grouped: Vec<(Uuid, Value, Vec<Uuid>)> = Vec::new();
    for row in rows {
        let entry_id: Uuid = row.try_get_by_index(0).map_err(database_error)?;
        let tombstone_id: Uuid = row.try_get_by_index(2).map_err(database_error)?;
        if let Some((last_id, _, ids)) = grouped.last_mut()
            && *last_id == entry_id
        {
            ids.push(tombstone_id);
        } else {
            let parts: Value = row.try_get_by_index(1).map_err(database_error)?;
            grouped.push((entry_id, parts, vec![tombstone_id]));
        }
    }
    grouped
        .into_iter()
        .map(|(entry_id, parts, tombstone_ids)| {
            let parsed: ErasureParts =
                serde_json::from_value(parts).map_err(anyhow::Error::from)?;
            Ok((
                ErasureRecord {
                    entry_id,
                    tombstone_ids,
                },
                parsed,
            ))
        })
        .collect()
}

/// Re-applies missing entries in bounded writes, then moves the mark; returns the applied count.
/// `JournalMarkExpired` for a mark older than 41 days, or than a shorter journal lock less one day;
/// `InvalidScope` for unregistered parts or pairs;
/// `Corrupt` for bad entries. Without `erasure_journal` it does nothing and returns 0.
pub async fn reapply_journal(
    database: &Database,
    store: &dyn BlobStore,
    registry: &ErasureRegistry,
) -> Result<u64, StorageError> {
    let Some(lock) = store.capabilities().erasure_journal else {
        return Ok(0);
    };
    let mark = marks::Entity::find_by_id(true)
        .one(database.connection())
        .await
        .map_err(database_error)?
        .ok_or(StorageError::Corrupt)?
        .mark;
    let now = database_time(database.connection()).await?;
    // A day inside the lock, so no entry the mark still needs has been free to delete.
    let limit = lock.saturating_sub(MARK_MARGIN).min(MARK_MAX_AGE);
    let age = SystemTime::from(now).duration_since(SystemTime::from(mark));
    if age.is_ok_and(|age| age > limit) {
        return Err(StorageError::JournalMarkExpired {
            mark: mark.into(),
            limit,
        });
    }
    let after = DateTimeUtc::from(mark).format(NAME_TIME_FORMAT).to_string();
    let mut cursor = None;
    let mut applied = 0;
    loop {
        let page = store.list_journal(&after, cursor.as_deref()).await?;
        for entry in page.entries {
            let (form, created_at) = parse_entry(&entry)?;
            let inserted = database
                .write(async |tx| apply_entry(tx, registry, &form, created_at).await)
                .await
                .map_err(StorageError::from)?;
            applied += u64::from(inserted);
        }
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    move_mark(database, true).await?;
    Ok(applied)
}

pub(super) fn check_entry_size(
    id: Uuid,
    now: DateTimeWithTimeZone,
    erasures: &[Erasure],
    parts: &ErasureParts,
) -> Result<(), StorageError> {
    let tombstones = erasures
        .iter()
        .map(|erasure| TombstoneForm {
            id: Uuid::nil(),
            cause: erasure.cause.as_str().to_owned(),
            scope_kind: erasure.scope.kind.as_str().to_owned(),
            scope_id: erasure.scope.id,
            tenant_id: Some(erasure.tenant_id.unwrap_or(Uuid::nil())),
            space_id: Some(erasure.space_id.unwrap_or(Uuid::nil())),
            covers_record_id: erasure.covers_record,
            class: erasure.class.as_str().to_owned(),
        })
        .collect();
    let form = form(id, now, parts.clone(), tombstones);
    let bytes = serde_json::to_vec(&form).map_err(anyhow::Error::from)?;
    if bytes.len() as u64 > JOURNAL_ENTRY_MAX_BYTES {
        return Err(StorageError::TooLarge {
            limit: JOURNAL_ENTRY_MAX_BYTES,
        });
    }
    Ok(())
}

pub(super) async fn entry_forms<C: ConnectionTrait>(
    db: &C,
    batch: &[entries::Model],
) -> Result<Vec<(Uuid, JournalEntry)>, StorageError> {
    use scope_keys::{Column as K, Entity as Keys};
    use tombstones::{Column as T, Entity as Tombstones};
    let query = Query::select()
        .columns(
            [
                T::Id,
                T::EntryId,
                T::Cause,
                T::Class,
                T::ScopeKind,
                T::ScopeId,
                T::TenantId,
                T::CoversRecordId,
            ]
            .map(|column| (Tombstones, column)),
        )
        .column((Keys, K::SpaceId))
        .from(Tombstones)
        .join(
            JoinType::LeftJoin,
            Keys,
            Expr::col((Keys, K::ScopeKind))
                .eq(Expr::col((Tombstones, T::ScopeKind)))
                .and(Expr::col((Keys, K::ScopeId)).eq(Expr::col((Tombstones, T::ScopeId)))),
        )
        .and_where(Expr::col((Tombstones, T::EntryId)).is_in(batch.iter().map(|entry| entry.id)))
        .order_by((Tombstones, T::EntryId), sea_orm::Order::Asc)
        .order_by((Tombstones, T::Id), sea_orm::Order::Asc)
        .to_owned();
    let mut grouped: BTreeMap<Uuid, Vec<TombstoneForm>> = BTreeMap::new();
    for row in db.query_all(&query).await.map_err(database_error)? {
        grouped
            .entry(row.try_get("", "entry_id").map_err(database_error)?)
            .or_default()
            .push(TombstoneForm::from_row(&row)?);
    }
    batch
        .iter()
        .map(|entry| {
            let form = form(
                entry.id,
                entry.created_at,
                serde_json::from_value(entry.parts.clone()).map_err(anyhow::Error::from)?,
                grouped.remove(&entry.id).unwrap_or_default(),
            );
            Ok((
                entry.id,
                JournalEntry {
                    name: entry_name(entry.created_at, entry.id),
                    bytes: Bytes::from(serde_json::to_vec(&form).map_err(anyhow::Error::from)?),
                },
            ))
        })
        .collect()
}

pub(super) async fn journal_pending(
    context: &JobContext,
    (store, storage_timeout): (&dyn BlobStore, Duration),
    clock: &dyn Clock,
    after: &mut Option<(DateTimeWithTimeZone, Uuid)>,
    limit: u64,
) -> Result<(), StorageError> {
    if store.capabilities().erasure_journal.is_none() {
        return Ok(());
    }
    let from = after.take();
    let batch = context
        .step(pending_batch(context.database().connection(), from, limit))
        .await?;
    if batch.is_empty() {
        return Ok(());
    }
    let forms = context
        .step(entry_forms(context.database().connection(), &batch))
        .await?;
    let mut written = Vec::new();
    let mut failed = None;
    // One object per entry requires a separate append outside the database write.
    for (entry, (id, form)) in batch.iter().zip(forms) {
        if context.is_stopping() {
            break;
        }
        if let Err(error) = context.step(append(store, &form, storage_timeout)).await {
            let age = clock.now().duration_since(entry.created_at.into());
            let age_seconds = age.unwrap_or_default().as_secs();
            tracing::error!(
                entry_id = %id,
                age_seconds,
                %error,
                "could not write erasure journal entry"
            );
            failed = Some(entry);
            break;
        }
        written.push(id);
    }
    // An outage costs one append a round, and no entry holds up the ones behind it.
    let full = batch.len() as u64 == limit;
    let next = failed.or_else(|| batch.last().filter(|_| full));
    *after = if context.is_stopping() {
        from
    } else {
        next.map(|entry| (entry.created_at, entry.id))
    };
    if !written.is_empty() {
        context
            .step(
                context
                    .database()
                    .write(async |tx| set_journaled(tx, &written).await),
            )
            .await
            .map_err(StorageError::from)?;
    }
    Ok(())
}

async fn pending_batch<C: ConnectionTrait>(
    db: &C,
    after: Option<(DateTimeWithTimeZone, Uuid)>,
    limit: u64,
) -> Result<Vec<entries::Model>, StorageError> {
    let mut query = entries::Entity::find().filter(entries::Column::JournaledAt.is_null());
    if let Some((created_at, id)) = after {
        // The lower bound repeats what the OR says, so that the query seeks the index.
        query = query
            .filter(entries::Column::CreatedAt.gte(created_at))
            .filter(
                Condition::any()
                    .add(entries::Column::CreatedAt.gt(created_at))
                    .add(entries::Column::Id.gt(id)),
            );
    }
    query
        .order_by_asc(entries::Column::CreatedAt)
        .order_by_asc(entries::Column::Id)
        .limit(limit)
        .all(db)
        .await
        .map_err(database_error)
}

pub(super) async fn move_mark(database: &Database, journal: bool) -> Result<(), StorageError> {
    let lag = database.write_time() + CLOCK_MARGIN;
    database
        .write_with_transaction_timeout(async |tx| {
            // A commit can outlive the lag while its erasure entry is still invisible.
            let Some(bound) = sample_tombstone_clock(tx).await? else {
                return Ok(());
            };
            let oldest = if journal {
                entries::Entity::find()
                    .filter(entries::Column::JournaledAt.is_null())
                    .order_by_asc(entries::Column::CreatedAt)
                    .one(tx)
                    .await
                    .map_err(database_error)?
                    .map(|entry| SystemTime::from(entry.created_at))
            } else {
                None
            };
            let lagged = SystemTime::from(bound) - lag;
            let mark: DateTimeWithTimeZone =
                DateTimeUtc::from(oldest.map_or(lagged, |oldest| oldest.min(lagged))).into();
            let result = marks::Entity::update_many()
                .filter(marks::Column::Id.eq(true))
                .col_expr(marks::Column::Mark, Expr::val(mark))
                .col_expr(marks::Column::UpdatedAt, Expr::current_timestamp())
                .exec(tx)
                .await
                .map_err(database_error)?;
            if result.rows_affected != 1 {
                return Err(StorageError::Corrupt);
            }
            Ok(())
        })
        .await
        .map_err(StorageError::from)
}

async fn append(
    store: &dyn BlobStore,
    entry: &JournalEntry,
    storage_timeout: Duration,
) -> Result<(), StorageError> {
    timeout(
        storage_timeout,
        store.append_journal(&entry.name, entry.bytes.clone()),
    )
    .await
    .map_err(|_| anyhow!("journal write timed out"))?
    .map_err(|error| StorageError::Other(error.into()))
}

async fn record_entries<C: ConnectionTrait>(
    db: &C,
    record: &ErasureRecord,
) -> Result<Vec<entries::Model>, StorageError> {
    let entry = entries::Entity::find_by_id(record.entry_id)
        .one(db)
        .await
        .map_err(database_error)?
        .ok_or_else(|| anyhow!("erasure entry {} is not recorded", record.entry_id))?;
    let owners = Query::select()
        .column(tombstones::Column::EntryId)
        .from(tombstones::Entity)
        .and_where(tombstones::Column::Id.is_in(record.tombstone_ids.iter().copied()))
        .to_owned();
    let mut batch = entries::Entity::find()
        .filter(entries::Column::Id.in_subquery(owners))
        .filter(entries::Column::JournaledAt.is_null())
        .all(db)
        .await
        .map_err(database_error)?;
    if entry.journaled_at.is_none() && !batch.iter().any(|owner| owner.id == entry.id) {
        batch.push(entry);
    }
    batch.sort_unstable_by_key(|entry| (entry.created_at, entry.id));
    Ok(batch)
}

async fn set_journaled<C: ConnectionTrait>(tx: &C, ids: &[Uuid]) -> Result<(), StorageError> {
    let now = database_time(tx).await?;
    entries::Entity::update_many()
        .filter(entries::Column::Id.is_in(ids.iter().copied()))
        .filter(entries::Column::JournaledAt.is_null())
        .col_expr(entries::Column::JournaledAt, Expr::val(now))
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(())
}

fn form(
    id: Uuid,
    created_at: DateTimeWithTimeZone,
    parts: ErasureParts,
    tombstones: Vec<TombstoneForm>,
) -> EntryForm {
    EntryForm {
        version: ENTRY_VERSION,
        id,
        created_at: DateTimeUtc::from(created_at)
            .format(FORM_TIME_FORMAT)
            .to_string(),
        parts,
        tombstones,
    }
}

fn entry_name(created_at: DateTimeWithTimeZone, id: Uuid) -> String {
    format!(
        "{}-{id}",
        DateTimeUtc::from(created_at).format(NAME_TIME_FORMAT)
    )
}

fn parse_entry(entry: &JournalEntry) -> Result<(EntryForm, DateTimeWithTimeZone), StorageError> {
    let form: EntryForm =
        serde_json::from_slice(&entry.bytes).map_err(|_| StorageError::Corrupt)?;
    let created_at: DateTime<Utc> =
        NaiveDateTime::parse_from_str(&form.created_at, FORM_TIME_FORMAT)
            .map_err(|_| StorageError::Corrupt)?
            .and_utc();
    if form.version != ENTRY_VERSION
        || created_at.format(FORM_TIME_FORMAT).to_string() != form.created_at
        || entry_name(created_at.into(), form.id) != entry.name
    {
        return Err(StorageError::Corrupt);
    }
    for tombstone in &form.tombstones {
        tombstone.erasure()?;
    }
    Ok((form, created_at.into()))
}

tokio::task_local! {
    static REPLAY_ERASURES: RefCell<Vec<Erasure>>;
}

/// Registers extra tombstones discovered while replaying an erasure part.
pub fn record_replay_erasures(
    erasures: impl IntoIterator<Item = Erasure>,
) -> Result<(), StorageError> {
    REPLAY_ERASURES
        .try_with(|cell| cell.borrow_mut().extend(erasures))
        .map_err(|_| {
            StorageError::InvalidScope("replay erasures require an active journal replay".into())
        })
}

async fn apply_entry(
    tx: &DatabaseTransaction,
    registry: &ErasureRegistry,
    form: &EntryForm,
    created_at: DateTimeWithTimeZone,
) -> Result<bool, StorageError> {
    let now = database_time(tx).await?;
    let inserted = entries::Entity::insert(entries::ActiveModel {
        id: Set(form.id),
        created_at: Set(created_at),
        parts: Set(serde_json::to_value(&form.parts).map_err(anyhow::Error::from)?),
        journaled_at: Set(Some(now)),
    })
    .on_conflict(
        OnConflict::column(entries::Column::Id)
            .do_nothing()
            .to_owned(),
    )
    .try_insert()
    .exec(tx)
    .await
    .map_err(database_error)?;
    match inserted {
        TryInsertResult::Conflicted => return Ok(false),
        TryInsertResult::Empty => return Err(StorageError::Corrupt),
        TryInsertResult::Inserted(_) => (),
    }
    let mut erasures = replay_erasures(registry, form)?;
    let extra = REPLAY_ERASURES
        .scope(RefCell::new(Vec::new()), async {
            let reserved = registry.personal_context_name();
            if let Some(name) = reserved
                && let Some(part) = form.parts.get(name)
            {
                replay_part(tx, registry, name, part).await?;
            }
            for (name, part) in &form.parts {
                if reserved == Some(name.as_str()) {
                    continue;
                }
                replay_part(tx, registry, name, part).await?;
            }
            Ok::<_, StorageError>(REPLAY_ERASURES.with(|cell| take(&mut *cell.borrow_mut())))
        })
        .await?;
    merge_replay_erasures(registry, &mut erasures, extra)?;
    lock_erasure_scopes(tx, erasures.iter().map(|(_, erasure)| erasure.scope), false).await?;
    // Each tombstone locks its key root to leaf before recording the dependent purge row.
    for (id, erasure) in erasures {
        if erasure.scope.kind != ScopeKind::PersonalContext {
            erase_key(tx, &erasure, now).await?;
        }
        let stamp = TombstoneStamp { id, created_at };
        record_tombstone(tx, &erasure, form.id, stamp, registry.purge_delay()).await?;
    }
    Ok(true)
}

fn merge_replay_erasures(
    registry: &ErasureRegistry,
    erasures: &mut Vec<(Uuid, Erasure)>,
    extra: Vec<Erasure>,
) -> Result<(), StorageError> {
    if extra.is_empty() {
        return Ok(());
    }
    let mut seen: BTreeSet<(&'static str, Uuid, &'static str)> = erasures
        .iter()
        .map(|(_, erasure)| {
            (
                erasure.scope.kind.as_str(),
                erasure.scope.id,
                erasure.cause.as_str(),
            )
        })
        .collect();
    for erasure in extra {
        if matches!(
            erasure.scope.kind,
            ScopeKind::Export | ScopeKind::PersonalContext
        ) || registry.functions(&erasure.scope, erasure.cause).is_none()
        {
            return Err(StorageError::InvalidScope(
                "unregistered erasure pair".to_owned(),
            ));
        }
        let key = (
            erasure.scope.kind.as_str(),
            erasure.scope.id,
            erasure.cause.as_str(),
        );
        if seen.insert(key) {
            erasures.push((Uuid::now_v7(), erasure));
        }
    }
    erasures.sort_by_key(|(_, erasure)| (lock_order(erasure.scope.kind), erasure.scope.id));
    Ok(())
}

async fn replay_part(
    tx: &DatabaseTransaction,
    registry: &ErasureRegistry,
    name: &str,
    part: &Value,
) -> Result<(), StorageError> {
    registry
        .replay(name)
        .ok_or_else(|| StorageError::InvalidScope(format!("unregistered erasure part: {name}")))?
        .replay(tx, part)
        .await
}

fn replay_erasures(
    registry: &ErasureRegistry,
    form: &EntryForm,
) -> Result<Vec<(Uuid, Erasure)>, StorageError> {
    let mut erasures = form
        .tombstones
        .iter()
        .map(|tombstone| {
            let erasure = tombstone.erasure()?;
            if registry.functions(&erasure.scope, erasure.cause).is_none() {
                return Err(StorageError::InvalidScope(
                    "unregistered erasure pair".to_owned(),
                ));
            }
            Ok((tombstone.id, erasure))
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    if erasures
        .iter()
        .any(|(_, erasure)| erasure.scope.kind == ScopeKind::PersonalContext)
        && !registry
            .personal_context_name()
            .is_some_and(|name| form.parts.contains_key(name))
    {
        return Err(StorageError::Corrupt);
    }
    erasures.sort_by_key(|(_, erasure)| (lock_order(erasure.scope.kind), erasure.scope.id));
    Ok(erasures)
}
