use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, QueryFilter, QuerySelect, Set,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::journal::check_entry_size;
use super::purge_rows::new_row;
use super::{database_error, database_time, scope_kind};
use crate::entity::{erasure_entries, erasure_tombstones as tombstones, purge_rows, scope_keys};
use crate::{
    Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry, PurgeClass, Scope,
    ScopeChain, ScopeKind, StorageError, Tombstone,
};

const PURGE_DELAY: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TombstoneStamp {
    pub(super) id: Uuid,
    pub(super) created_at: DateTimeWithTimeZone,
}

/// Records permanent tombstones and purges in the caller's write; unregistered parts or pairs return `InvalidScope`.
/// `TooLarge` when the journal entry's upper bound exceeds `JOURNAL_ENTRY_MAX_BYTES`; roll back on error.
pub async fn erase<C: ConnectionTrait>(
    tx: &C,
    registry: &ErasureRegistry,
    erasures: &[Erasure],
    parts: &ErasureParts,
) -> Result<ErasureRecord, StorageError> {
    validate(erasures, registry, parts)?;
    let now = database_time(tx).await?;
    let entry_id = Uuid::now_v7();
    erasure_entries::Entity::insert(erasure_entries::ActiveModel {
        id: Set(entry_id),
        parts: Set(serde_json::to_value(parts).map_err(anyhow::Error::from)?),
        journaled_at: Set(None),
        created_at: Set(now),
    })
    .exec(tx)
    .await
    .map_err(database_error)?;
    check_entry_size(tx, entry_id, now, erasures).await?;
    let mut ordered: Vec<_> = erasures.iter().collect();
    ordered.sort_by_key(|erasure| (lock_order(erasure.scope.kind), erasure.scope.id));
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
    use scope_keys::{Column as K, Entity as Keys};
    Keys::insert(scope_keys::ActiveModel {
        scope_kind: Set(erasure.scope.kind.as_str().to_owned()),
        scope_id: Set(erasure.scope.id),
        parent_kind: Set(None),
        parent_id: Set(None),
        tenant_id: Set(erasure.tenant_id),
        space_id: Set(erasure.space_id),
        wrapped_key: Set(None),
        master_key_id: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    })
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
) -> Result<Uuid, StorageError> {
    use tombstones::{Column as T, Entity as Tombstones};
    Tombstones::insert(tombstones::ActiveModel {
        id: Set(stamp.id),
        entry_id: Set(entry_id),
        tenant_id: Set(erasure.tenant_id),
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
        Set(DateTimeUtc::from(SystemTime::from(tombstone.created_at) + PURGE_DELAY).into());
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
    if erasures.is_empty()
        || erasures
            .iter()
            .any(|erasure| erasure.scope.kind == ScopeKind::Export)
    {
        return Err(StorageError::InvalidScope(
            "erasure requires tenant, account, space, record, file, version or personal_context scopes"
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
