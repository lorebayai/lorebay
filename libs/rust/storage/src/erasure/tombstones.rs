use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use lorebay_database::Database;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{
    Alias, Asterisk, Expr, ExprTrait, Func, JoinType, OnConflict, Query, SelectStatement,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, Statement, TryInsertResult,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::journal::check_entry_size;
use super::purge_rows::new_row;
use super::{database_error, database_time, scope_kind};
use crate::entity::{
    erasure_entries, erasure_journal_mark as mark, erasure_tombstones as tombstones, purge_rows,
    scope_keys,
};
use crate::{
    Erasure, ErasureCause, ErasureEntryParts, ErasureParts, ErasureRecord, ErasureRegistry,
    PurgeClass, Scope, ScopeChain, ScopeKind, StorageError, Tombstone,
};

const TOMBSTONE_ORDER_LOCK: i64 = 0x4c4f_5245_544f_4d42;
// Correctness between servers: their clocks may differ by this much, so a lag or a wait that
// covers another server's write adds it.
pub(super) const CLOCK_MARGIN: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TombstoneStamp {
    pub(super) id: Uuid,
    pub(super) created_at: DateTimeWithTimeZone,
}

/// Records permanent tombstones and purges, or replay parts alone, in the caller's write.
/// `TooLarge` when the journal entry's upper bound exceeds `JOURNAL_ENTRY_MAX_BYTES`; roll back on error.
pub async fn erase<'a, C: ConnectionTrait>(
    tx: &C,
    registry: &ErasureRegistry,
    erasures: &[Erasure],
    parts: impl Into<ErasureEntryParts<'a>>,
) -> Result<ErasureRecord, StorageError> {
    let (entry_id, now) = insert_entry(tx, registry, erasures, parts.into()).await?;
    if erasures.is_empty() {
        return Ok(ErasureRecord {
            entry_id,
            tombstone_ids: Vec::new(),
        });
    }
    let mut ordered: Vec<_> = erasures.iter().collect();
    ordered.sort_by_key(|erasure| (lock_order(erasure.scope.kind), erasure.scope.id));
    lock_erasure_scopes(tx, ordered.iter().map(|erasure| erasure.scope), false).await?;
    let mut ids = BTreeMap::new();
    // Erased keys lock root to leaf, matching publishers; private scopes hold no key row.
    for erasure in ordered {
        if erasure.scope.kind != ScopeKind::PersonalContext {
            erase_key(tx, erasure, now).await?;
        }
        let id = record_tombstone(
            tx,
            erasure,
            entry_id,
            TombstoneStamp {
                id: Uuid::now_v7(),
                created_at: now,
            },
            registry.purge_delay(),
        )
        .await?;
        ids.insert(
            (
                erasure.scope.kind.as_str(),
                erasure.scope.id,
                erasure.cause.as_str(),
            ),
            id,
        );
    }
    Ok(ErasureRecord {
        entry_id,
        tombstone_ids: erasures
            .iter()
            .map(|erasure| {
                ids.get(&(
                    erasure.scope.kind.as_str(),
                    erasure.scope.id,
                    erasure.cause.as_str(),
                ))
                .copied()
                .ok_or(StorageError::Corrupt)
            })
            .collect::<Result<_, _>>()?,
    })
}

async fn insert_entry(
    tx: &impl ConnectionTrait,
    registry: &ErasureRegistry,
    erasures: &[Erasure],
    entry: ErasureEntryParts<'_>,
) -> Result<(Uuid, DateTimeWithTimeZone), StorageError> {
    let (id, parts) = match entry {
        ErasureEntryParts::New(parts) => (Uuid::now_v7(), parts),
        ErasureEntryParts::Replay { id, parts } if erasures.is_empty() => (id, parts),
        ErasureEntryParts::Replay { .. } => {
            return Err(StorageError::InvalidScope(
                "a replay entry cannot have scopes".into(),
            ));
        }
    };
    validate(erasures, registry, parts)?;
    let now = erasure_time(tx).await?;
    check_entry_size(id, now, erasures, parts)?;
    let insert = erasure_entries::Entity::insert(erasure_entries::ActiveModel {
        id: Set(id),
        parts: Set(serde_json::to_value(parts).map_err(anyhow::Error::from)?),
        journaled_at: Set(None),
        created_at: Set(now),
    });
    if matches!(entry, ErasureEntryParts::Replay { .. }) {
        let result = insert
            .on_conflict(
                OnConflict::column(erasure_entries::Column::Id)
                    .do_nothing()
                    .to_owned(),
            )
            .try_insert()
            .exec(tx)
            .await
            .map_err(database_error)?;
        if matches!(result, TryInsertResult::Empty) {
            return Err(StorageError::Corrupt);
        }
    } else {
        insert.exec(tx).await.map_err(database_error)?;
    }
    Ok((id, now))
}

/// Holds the named scopes against new tombstones until this write commits.
pub async fn guard_tombstones(
    tx: &DatabaseTransaction,
    scopes: impl IntoIterator<Item = Scope>,
) -> Result<(), StorageError> {
    lock_erasure_scopes(tx, scopes, true).await
}

#[expect(
    clippy::disallowed_methods,
    reason = "The query builder cannot bind a PostgreSQL array to unnest."
)]
pub(super) async fn lock_erasure_scopes<C: ConnectionTrait>(
    tx: &C,
    scopes: impl IntoIterator<Item = Scope>,
    shared: bool,
) -> Result<(), StorageError> {
    if tx.get_database_backend() != DbBackend::Postgres {
        return Ok(());
    }
    let names = scopes
        .into_iter()
        .map(|scope| format!("erasure/{}/{}", scope.kind.as_str(), scope.id))
        .collect::<Vec<_>>();
    let lock = if shared {
        "pg_advisory_xact_lock_shared"
    } else {
        "pg_advisory_xact_lock"
    };
    // Lock even scopes without a key row. Sort the lock keys themselves, including collisions.
    let sql = format!(
        "SELECT {lock}(key) FROM (SELECT DISTINCT hashtextextended(name, 0) AS key \
         FROM unnest($1::text[]) AS name ORDER BY key) AS keys"
    );
    tx.query_all_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [names.into()],
    ))
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Before saving and `take_bytes`, locks chain keys root to leaf; SQLite callers use an immediate write.
pub async fn lock_scope_for_publish<C: ConnectionTrait>(
    tx: &C,
    chain: &ScopeChain,
) -> Result<(), StorageError> {
    // One statement per scope fixes the lock order root to leaf.
    for (index, scope) in chain.scopes().iter().enumerate() {
        let mut query = scope_keys::Entity::find_by_id((scope.kind.as_str().to_owned(), scope.id));
        if tx.get_database_backend() == DbBackend::Postgres {
            query = query.lock_shared();
        }
        let row = query
            .one(tx)
            .await
            .map_err(database_error)?
            .filter(|row| row.wrapped_key.is_some())
            .ok_or(StorageError::ScopeErased(*scope))?;
        let parent = index
            .checked_sub(1)
            .map(|previous| chain.scopes()[previous]);
        if row.parent_kind.as_deref() != parent.map(|parent| parent.kind.as_str())
            || row.parent_id != parent.map(|parent| parent.id)
        {
            return Err(StorageError::InvalidScope(
                "the chain disagrees with a stored parent".to_owned(),
            ));
        }
    }
    refuse_tombstones(tx, chain.scopes()).await
}

/// Before row reads or writes, check all owning scopes, including the account; lookups batch by kind.
pub async fn covering_tombstones<C: ConnectionTrait>(
    db: &C,
    scopes: &[Scope],
) -> Result<Vec<Tombstone>, StorageError> {
    let mut kinds: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
    for scope in scopes {
        kinds.entry(scope.kind.as_str()).or_default().push(scope.id);
    }
    let mut result = Vec::new();
    for (kind, mut ids) in kinds {
        ids.sort_unstable();
        ids.dedup();
        for ids in ids.chunks(250) {
            let rows = tombstones::Entity::find()
                .filter(tombstones::Column::ScopeKind.eq(kind))
                .filter(tombstones::Column::ScopeId.is_in(ids.iter().copied()))
                .all(db)
                .await
                .map_err(database_error)?;
            for row in rows {
                result.push(Tombstone {
                    id: row.id,
                    scope: Scope {
                        kind: scope_kind(&row.scope_kind)?,
                        id: row.scope_id,
                    },
                    cause: ErasureCause::parse(&row.cause)?,
                    class: PurgeClass::parse(&row.class)?,
                    created_at: row.created_at,
                });
            }
        }
    }
    Ok(result)
}

/// Builds an existence subquery for deletion or erasure of a correlated scope ID.
pub fn non_removal_tombstones(kind: ScopeKind, id: Expr) -> SelectStatement {
    tombstones_for_scope(kind, id)
        .and_where(tombstones::Column::Cause.is_in([
            ErasureCause::Deletion.as_str(),
            ErasureCause::Erasure.as_str(),
        ]))
        .to_owned()
}

/// Tests for a tombstone on one scope identified by a query expression.
pub fn scope_has_tombstone(kind: ScopeKind, id: Expr) -> Expr {
    Expr::exists(tombstones_for_scope(kind, id))
}

fn tombstones_for_scope(kind: ScopeKind, id: Expr) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(tombstones::Entity)
        .and_where(tombstones::Column::ScopeKind.eq(kind.as_str()))
        .and_where(tombstones::Column::ScopeId.into_expr().eq(id))
        .to_owned()
}

pub(crate) async fn refuse_tombstones<C: ConnectionTrait>(
    db: &C,
    scopes: &[Scope],
) -> Result<(), StorageError> {
    if let Some(tombstone) = covering_tombstones(db, scopes).await?.first() {
        return Err(StorageError::ScopeErased(tombstone.scope));
    }
    Ok(())
}

pub(crate) fn key_tombstones() -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from(tombstones::Entity)
        .and_where(
            Expr::col((tombstones::Entity, tombstones::Column::ScopeKind)).eq(Expr::col((
                scope_keys::Entity,
                scope_keys::Column::ScopeKind,
            ))),
        )
        .and_where(
            Expr::col((tombstones::Entity, tombstones::Column::ScopeId))
                .eq(Expr::col((scope_keys::Entity, scope_keys::Column::ScopeId))),
        )
        .to_owned()
}

pub(super) async fn erase_key<C: ConnectionTrait>(
    tx: &C,
    erasure: &Erasure,
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    erase_key_rows(
        tx,
        [erased_key(
            erasure.scope,
            erasure.tenant_id,
            erasure.space_id,
            now,
        )],
    )
    .await
}

fn erased_key(
    scope: Scope,
    tenant_id: Option<Uuid>,
    space_id: Option<Uuid>,
    now: DateTimeWithTimeZone,
) -> scope_keys::ActiveModel {
    scope_keys::ActiveModel {
        scope_kind: Set(scope.kind.as_str().to_owned()),
        scope_id: Set(scope.id),
        parent_kind: Set(None),
        parent_id: Set(None),
        tenant_id: Set(tenant_id),
        space_id: Set(space_id),
        wrapped_key: Set(None),
        master_key_id: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
}

async fn erase_key_rows(
    tx: &impl ConnectionTrait,
    rows: impl IntoIterator<Item = scope_keys::ActiveModel>,
) -> Result<(), StorageError> {
    use scope_keys::{Column as K, Entity as Keys};
    Keys::insert_many(rows)
        .on_conflict(
            OnConflict::columns([K::ScopeKind, K::ScopeId])
                .update_columns([K::WrappedKey, K::UpdatedAt])
                .to_owned(),
        )
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(())
}

pub(super) async fn record_tombstone<C: ConnectionTrait>(
    tx: &C,
    erasure: &Erasure,
    entry_id: Uuid,
    stamp: TombstoneStamp,
    purge_delay: Duration,
) -> Result<Uuid, StorageError> {
    use tombstones::{Column as T, Entity as Tombstones};
    Tombstones::insert(tombstones::ActiveModel {
        id: Set(stamp.id),
        entry_id: Set(entry_id),
        tenant_id: Set(erasure.tenant_id),
        covers_record_id: Set(erasure.covers_record),
        scope_kind: Set(erasure.scope.kind.as_str().to_owned()),
        scope_id: Set(erasure.scope.id),
        cause: Set(erasure.cause.as_str().to_owned()),
        class: Set(erasure.class.as_str().to_owned()),
        created_at: Set(stamp.created_at),
    })
    .on_conflict(
        OnConflict::columns([T::Cause, T::ScopeKind, T::ScopeId])
            .do_nothing()
            .to_owned(),
    )
    .try_insert()
    .exec(tx)
    .await
    .map_err(database_error)?;
    let tombstone = Tombstones::find()
        .filter(T::Cause.eq(erasure.cause.as_str()))
        .filter(T::ScopeKind.eq(erasure.scope.kind.as_str()))
        .filter(T::ScopeId.eq(erasure.scope.id))
        .one(tx)
        .await
        .map_err(database_error)?
        .ok_or(StorageError::Corrupt)?;
    let mut row = new_row(tombstone.created_at);
    row.tombstone_id = Set(Some(tombstone.id));
    row.scope_kind = Set(tombstone.scope_kind);
    row.scope_id = Set(Some(tombstone.scope_id));
    row.cause = Set(tombstone.cause);
    row.class = Set(tombstone.class);
    row.due_at =
        Set(DateTimeUtc::from(SystemTime::from(tombstone.created_at) + purge_delay).into());
    purge_rows::Entity::insert(row)
        .on_conflict(
            OnConflict::column(purge_rows::Column::TombstoneId)
                .do_nothing()
                .to_owned(),
        )
        .try_insert()
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(tombstone.id)
}

fn validate(
    erasures: &[Erasure],
    registry: &ErasureRegistry,
    parts: &ErasureParts,
) -> Result<(), StorageError> {
    if (erasures.is_empty() && parts.is_empty())
        || erasures
            .iter()
            .any(|erasure| erasure.scope.kind == ScopeKind::Export)
    {
        return Err(StorageError::InvalidScope(
            "erasure requires parts or supported scopes, and cannot include export scopes"
                .to_owned(),
        ));
    }
    for erasure in erasures {
        if registry.functions(&erasure.scope, erasure.cause).is_none() {
            return Err(StorageError::InvalidScope(
                "unregistered erasure pair".to_owned(),
            ));
        }
    }
    if erasures
        .iter()
        .any(|erasure| erasure.scope.kind == ScopeKind::PersonalContext)
        && !registry
            .personal_context_name()
            .is_some_and(|name| parts.contains_key(name))
    {
        return Err(StorageError::InvalidScope(
            "personal_context erasure requires Core's part".to_owned(),
        ));
    }
    validate_parts(registry, parts)
}

fn validate_parts(registry: &ErasureRegistry, parts: &ErasureParts) -> Result<(), StorageError> {
    for name in parts.keys() {
        if !registry
            .functions
            .values()
            .any(|functions| functions.contains_key(name))
        {
            return Err(StorageError::InvalidScope(format!(
                "unregistered erasure part: {name}"
            )));
        }
    }
    Ok(())
}

pub(super) fn lock_order(kind: ScopeKind) -> u8 {
    match kind {
        ScopeKind::Account | ScopeKind::Tenant => 0,
        ScopeKind::Space => 1,
        ScopeKind::Record => 2,
        ScopeKind::File => 3,
        ScopeKind::Export | ScopeKind::Version => 4,
        ScopeKind::PersonalContext => 5,
    }
}

/// Advances through permanent tombstones in database-time and ID order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TombstoneCursor {
    pub created_at: DateTimeWithTimeZone,
    pub id: Uuid,
}

pub struct StoredTombstone {
    pub id: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub tenant_id: Option<Uuid>,
    pub covers_record_id: Option<Uuid>,
    pub scope: Scope,
    pub cause: ErasureCause,
    pub class: PurgeClass,
}

pub enum TombstoneWindow {
    Count(u64),
    Ids(Vec<Uuid>),
}

/// Earliest time that can still receive a tombstone through writes or journal replay.
pub async fn tombstone_window_start(
    tx: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    let mark = mark::Entity::find_by_id(true)
        .one(tx)
        .await
        .map_err(database_error)?
        .ok_or(StorageError::Corrupt)?;
    Ok(mark
        .tombstone_cutoff
        .map(|cutoff| Ord::min(cutoff, mark.mark)))
}

/// Reads the inclusive record, file and version window for a tenant, including unscoped rows.
pub async fn read_tombstone_window(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    from: Option<DateTimeWithTimeZone>,
    limit: u64,
) -> Result<TombstoneWindow, StorageError> {
    use sea_orm::PaginatorTrait;
    use tombstones::{Column as T, Entity};

    let mut query = Entity::find()
        .filter(T::TenantId.eq(tenant_id).or(T::TenantId.is_null()))
        .filter(T::ScopeKind.is_in(
            [ScopeKind::Record, ScopeKind::File, ScopeKind::Version].map(ScopeKind::as_str),
        ));
    if let Some(from) = from {
        query = query.filter(T::CreatedAt.gte(from));
    }
    let ids = query
        .clone()
        .select_only()
        .column(T::Id)
        .limit(limit.saturating_add(1))
        .into_tuple::<Uuid>()
        .all(tx)
        .await
        .map_err(database_error)?;
    if ids.len() as u64 > limit {
        return Ok(TombstoneWindow::Count(
            query.count(tx).await.map_err(database_error)?,
        ));
    }
    Ok(TombstoneWindow::Ids(ids))
}

impl StoredTombstone {
    pub fn cursor(&self) -> TombstoneCursor {
        TombstoneCursor {
            id: self.id,
            created_at: self.created_at,
        }
    }
}

impl TryFrom<tombstones::Model> for StoredTombstone {
    type Error = StorageError;

    fn try_from(row: tombstones::Model) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            created_at: row.created_at,
            tenant_id: row.tenant_id,
            covers_record_id: row.covers_record_id,
            scope: Scope {
                kind: scope_kind(&row.scope_kind)?,
                id: row.scope_id,
            },
            cause: ErasureCause::parse(&row.cause)?,
            class: PurgeClass::parse(&row.class)?,
        })
    }
}

/// Commits an exclusive scan cutoff before returning it, bounded by the oldest open erasure when busy.
pub async fn advance_tombstone_cutoff(
    database: &Database,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    let lag = database.write_time() + CLOCK_MARGIN;
    database
        .write_with_transaction_timeout(async |tx| {
            let Some(now) = sample_tombstone_clock(tx).await? else {
                return Ok(None);
            };
            let cutoff: DateTimeWithTimeZone =
                DateTimeUtc::from(SystemTime::from(now) - lag).into();
            raise_tombstone_cutoff(tx, cutoff).await?;
            Ok(Some(cutoff))
        })
        .await
        .map_err(StorageError::from)
}

/// Samples a commit-safe fence for later tombstones in the caller's write.
/// Returns `None` immediately when the Postgres order lock is busy; use a durable cursor instead.
pub async fn fence_tombstones(
    tx: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    let now = if tx.get_database_backend() == DbBackend::Postgres {
        let Some(now) = try_erasure_clock(tx).await? else {
            return Ok(None);
        };
        now
    } else {
        let row = tx
            .query_one(
                Query::select().expr(
                    Func::cust(Alias::new("strftime"))
                        .arg("%Y-%m-%dT%H:%M:%f+00:00")
                        .arg("now"),
                ),
            )
            .await
            .map_err(database_error)?
            .ok_or(StorageError::Corrupt)?;
        row.try_get_by_index(0).map_err(database_error)?
    };
    raise_tombstone_cutoff(tx, now).await?;
    Ok(Some(now))
}

async fn raise_tombstone_cutoff(
    tx: &impl ConnectionTrait,
    cutoff: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    mark::Entity::update_many()
        .filter(mark::Column::Id.eq(true))
        .filter(
            mark::Column::TombstoneCutoff
                .is_null()
                .or(mark::Column::TombstoneCutoff.lt(cutoff)),
        )
        .col_expr(mark::Column::TombstoneCutoff, Expr::val(cutoff))
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn erasure_time(tx: &impl ConnectionTrait) -> Result<DateTimeWithTimeZone, StorageError> {
    let postgres = tx.get_database_backend() == DbBackend::Postgres;
    if postgres {
        tx.query_one(Query::select().expr(
            Func::cust(Alias::new("pg_advisory_xact_lock_shared")).arg(TOMBSTONE_ORDER_LOCK),
        ))
        .await
        .map_err(database_error)?;
    }
    // A fresh snapshot after the shared lock sees every issued cutoff.
    let clock: Expr = if postgres {
        Func::cust(Alias::new("clock_timestamp")).into()
    } else {
        Expr::current_timestamp()
    };
    let row = tx
        .query_one(
            Query::select()
                .expr(clock)
                .column(mark::Column::TombstoneCutoff)
                .from(mark::Entity)
                .and_where(mark::Column::Id.eq(true)),
        )
        .await
        .map_err(database_error)?
        .ok_or(StorageError::Corrupt)?;
    let now: DateTimeWithTimeZone = row.try_get_by_index(0).map_err(database_error)?;
    let cutoff: Option<DateTimeWithTimeZone> = row.try_get_by_index(1).map_err(database_error)?;
    Ok(cutoff.map_or(now, |cutoff| Ord::max(now, cutoff)))
}

pub(super) async fn sample_tombstone_clock(
    tx: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    match try_erasure_clock(tx).await? {
        Some(now) => Ok(Some(now)),
        None => oldest_open_erasure(tx).await,
    }
}

async fn try_erasure_clock(
    tx: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    if tx.get_database_backend() != DbBackend::Postgres {
        return database_time(tx).await.map(Some);
    }
    let lock = Func::cust(Alias::new("pg_try_advisory_xact_lock")).arg(TOMBSTONE_ORDER_LOCK);
    let clock = Func::cust(Alias::new("clock_timestamp"));
    let row = tx
        .query_one(Query::select().expr_as(
            Expr::case(Expr::expr(lock), clock).finally(Expr::val(Option::<DateTimeUtc>::None)),
            Alias::new("now"),
        ))
        .await
        .map_err(database_error)?
        .ok_or(StorageError::Corrupt)?;
    row.try_get::<Option<DateTimeUtc>>("", "now")
        .map(|now| now.map(Into::into))
        .map_err(database_error)
}

// Work is bounded but commits are not, so an open erasure's start caps the cutoff.
async fn oldest_open_erasure(
    tx: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, StorageError> {
    let [a, b, c, d, e, f, g, h] = TOMBSTONE_ORDER_LOCK.to_be_bytes();
    let class = i64::from(u32::from_be_bytes([a, b, c, d]));
    let object = i64::from(u32::from_be_bytes([e, f, g, h]));
    let locks = Alias::new("l");
    let activity = Alias::new("a");
    let l = |column| Expr::col((locks.clone(), Alias::new(column)));
    let count = Expr::col(Asterisk).count();
    let current_db = Query::select()
        .column(Alias::new("oid"))
        .from(Alias::new("pg_database"))
        .and_where(Expr::col(Alias::new("datname")).eq(Func::cust(Alias::new("current_database"))))
        .to_owned();
    let least = Func::cust(Alias::new("LEAST")).args([
        Func::min(Expr::col((activity.clone(), Alias::new("xact_start")))).into(),
        Func::cust(Alias::new("clock_timestamp")).into(),
    ]);
    let mut query = Query::select();
    query
        .expr(least)
        .from_as(Alias::new("pg_locks"), locks.clone())
        .join_as(
            JoinType::LeftJoin,
            Alias::new("pg_stat_activity"),
            activity.clone(),
            Expr::col((activity.clone(), Alias::new("pid")))
                .equals((locks.clone(), Alias::new("pid"))),
        )
        .and_where(l("locktype").eq("advisory"))
        .and_where(l("granted").eq(true))
        .and_where(l("objsubid").eq(1))
        .and_where(l("classid").cast_as(Alias::new("bigint")).eq(class))
        .and_where(l("objid").cast_as(Alias::new("bigint")).eq(object))
        .and_where(l("database").in_subquery(current_db))
        .and_having(count.clone().gt(0_i64))
        .and_having(count.eq(Func::count(Expr::col((activity, Alias::new("xact_start"))))));
    let Some(row) = tx.query_one(&query).await.map_err(database_error)? else {
        return Ok(None);
    };
    row.try_get_by_index::<DateTimeWithTimeZone>(0)
        .map(Some)
        .map_err(database_error)
}

/// Finds the next committed tombstone older than the caller's cutoff.
pub async fn next_tombstone_before(
    tx: &impl ConnectionTrait,
    after: Option<TombstoneCursor>,
    before: DateTimeWithTimeZone,
) -> Result<Option<StoredTombstone>, StorageError> {
    use tombstones::{Column as T, Entity};
    let mut query = Entity::find().filter(T::CreatedAt.lt(before));
    if let Some(after) = after {
        query = query.filter(at_or_before(&tombstone_cols(), after).not());
    }
    query
        .order_by_asc(T::CreatedAt)
        .order_by_asc(T::Id)
        .one(tx)
        .await
        .map_err(database_error)?
        .map(StoredTombstone::try_from)
        .transpose()
}

/// Qualified columns for a caller's correlated tombstone predicate.
pub struct TombstoneCols {
    pub id: Expr,
    pub tenant_id: Expr,
    pub covers_record_id: Expr,
    pub scope_kind: Expr,
    pub scope_id: Expr,
    pub created_at: Expr,
}

fn tombstone_cols() -> TombstoneCols {
    use tombstones::{Column as T, Entity};
    TombstoneCols {
        id: Expr::col((Entity, T::Id)),
        tenant_id: Expr::col((Entity, T::TenantId)),
        covers_record_id: Expr::col((Entity, T::CoversRecordId)),
        scope_kind: Expr::col((Entity, T::ScopeKind)),
        scope_id: Expr::col((Entity, T::ScopeId)),
        created_at: Expr::col((Entity, T::CreatedAt)),
    }
}

fn at_or_before(cols: &TombstoneCols, cursor: TombstoneCursor) -> Expr {
    cols.created_at.clone().lt(cursor.created_at).or(cols
        .created_at
        .clone()
        .eq(cursor.created_at)
        .and(cols.id.clone().lte(cursor.id)))
}

/// Tests a tenant's tombstones against an additional, possibly correlated predicate.
pub fn matching_tombstone_exists(
    tenant_id: Expr,
    since: Expr,
    extra: impl FnOnce(TombstoneCols) -> Expr,
) -> Expr {
    let cols = tombstone_cols();
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(tombstones::Entity)
            .and_where(cols.tenant_id.clone().eq(tenant_id))
            .and_where(cols.created_at.clone().gte(since))
            .and_where(extra(cols))
            .to_owned(),
    )
}

/// Finds the first matching tombstone, optionally stopping at the given position, inclusive.
pub async fn matching_tombstone_up_to(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    since: DateTimeWithTimeZone,
    up_to: Option<TombstoneCursor>,
    extra: impl FnOnce(TombstoneCols) -> Expr,
) -> Result<Option<StoredTombstone>, StorageError> {
    use tombstones::{Column as T, Entity};
    let cols = tombstone_cols();
    let mut query = Entity::find()
        .filter(T::TenantId.eq(tenant_id))
        .filter(T::CreatedAt.gte(since));
    if let Some(up_to) = up_to {
        query = query.filter(at_or_before(&cols, up_to));
    }
    query
        .filter(extra(cols))
        .order_by_asc(T::CreatedAt)
        .order_by_asc(T::Id)
        .one(tx)
        .await
        .map_err(database_error)?
        .map(StoredTombstone::try_from)
        .transpose()
}

/// Erases the export leaf keys in ID order, including for builds that have yet to make a key.
pub async fn erase_export_keys(
    tx: &impl ConnectionTrait,
    exports: &[(Uuid, Uuid, Option<Uuid>)],
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    let mut exports = exports.to_vec();
    exports.sort_unstable_by_key(|(id, _, _)| *id);
    let rows = exports.into_iter().map(|(id, tenant, space)| {
        erased_key(
            Scope {
                kind: ScopeKind::Export,
                id,
            },
            Some(tenant),
            space,
            now,
        )
    });
    erase_key_rows(tx, rows).await
}
