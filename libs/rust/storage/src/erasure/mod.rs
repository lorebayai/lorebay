use std::collections::BTreeMap;

use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

pub use jobs::*;
pub use journal::{
    journal_entry, reapply_journal, record_replay_erasures, unjournaled_entries_for_tenant,
    unjournaled_entry_for_scope,
};
pub use orphans::*;
pub use purge_rows::{queue_erased_bytes, record_bytes, record_bytes_many, take_bytes};
pub use registry::*;
pub use tombstones::{
    StoredTombstone, TombstoneCols, TombstoneCursor, TombstoneWindow, advance_tombstone_cutoff,
    covering_tombstones, erase, erase_export_keys, fence_tombstones, guard_tombstones,
    lock_scope_for_publish, matching_tombstone_exists, matching_tombstone_up_to,
    next_tombstone_before, non_removal_tombstones, read_tombstone_window, scope_has_tombstone,
    tombstone_window_start,
};
pub(crate) use tombstones::{key_tombstones, refuse_tombstones};

use crate::{Scope, ScopeKind, StorageError};

mod jobs;
mod journal;
mod key_rows;
mod orphans;
mod purge_rows;
mod registry;
mod tombstones;

pub(crate) const BYTES: &str = "bytes";
const LOCATION: &str = "location";

/// Each registered part's replay input, keyed by its purge function's name; IDs only, never text.
pub type ErasureParts = BTreeMap<String, Value>;

/// Replay data for an erasing write.
#[derive(Clone, Debug)]
pub enum ErasureEntryParts<'a> {
    New(&'a ErasureParts),
    /// A parts-only entry whose ID the caller reuses with the same parts on retry.
    Replay {
        id: Uuid,
        parts: &'a ErasureParts,
    },
}

impl<'a> From<&'a ErasureParts> for ErasureEntryParts<'a> {
    fn from(parts: &'a ErasureParts) -> Self {
        Self::New(parts)
    }
}

/// Each cause records a separate permanent tombstone for the same scope.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ErasureCause {
    Deletion,
    Erasure,
    Removal,
}

/// Hour targets finish within an hour; day targets within a day of the source commit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PurgeClass {
    Day,
    Hour,
}

/// Removes only the named scope's key; the tombstone also covers its descendants.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Erasure {
    pub scope: Scope,
    /// Absent for an account; used when an erased key needs a placeholder row.
    pub tenant_id: Option<Uuid>,
    /// The containing space, when the erased scope belongs to one.
    pub space_id: Option<Uuid>,
    /// Record whose contents this removal invalidates in earlier exports.
    #[builder(default = None)]
    pub covers_record: Option<Uuid>,
    pub cause: ErasureCause,
    pub class: PurgeClass,
}

/// Tombstone IDs follow input order, including repeated scopes and already recorded tombstones.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ErasureRecord {
    pub entry_id: Uuid,
    pub tombstone_ids: Vec<Uuid>,
}

/// Permanent scope coverage contains IDs and policy alone, never removed content.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Tombstone {
    pub id: Uuid,
    pub scope: Scope,
    pub cause: ErasureCause,
    pub class: PurgeClass,
    pub created_at: DateTimeWithTimeZone,
}

impl ErasureCause {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Deletion => "deletion",
            Self::Erasure => "erasure",
            Self::Removal => "removal",
        }
    }

    pub(super) fn parse(value: &str) -> Result<Self, StorageError> {
        match value {
            "deletion" => Ok(Self::Deletion),
            "erasure" => Ok(Self::Erasure),
            "removal" => Ok(Self::Removal),
            _ => Err(StorageError::Corrupt),
        }
    }
}

impl PurgeClass {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Hour => "hour",
        }
    }

    pub(super) fn parse(value: &str) -> Result<Self, StorageError> {
        match value {
            "day" => Ok(Self::Day),
            "hour" => Ok(Self::Hour),
            _ => Err(StorageError::Corrupt),
        }
    }
}

fn database_error(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}

async fn database_time<C: ConnectionTrait>(db: &C) -> Result<DateTimeWithTimeZone, StorageError> {
    database_now(db).await.map_err(database_error)
}

pub(crate) async fn database_now<C: ConnectionTrait>(
    db: &C,
) -> Result<DateTimeWithTimeZone, DbErr> {
    let row = db
        .query_one(Query::select().expr_as(Expr::current_timestamp(), Alias::new("now")))
        .await?
        .ok_or_else(|| DbErr::Custom("database clock returned no row".to_owned()))?;
    let now: DateTimeUtc = row.try_get("", "now")?;
    Ok(now.into())
}

fn scope_kind(value: &str) -> Result<ScopeKind, StorageError> {
    match value {
        "account" => Ok(ScopeKind::Account),
        "file" => Ok(ScopeKind::File),
        "personal_context" => Ok(ScopeKind::PersonalContext),
        "record" => Ok(ScopeKind::Record),
        "space" => Ok(ScopeKind::Space),
        "tenant" => Ok(ScopeKind::Tenant),
        "version" => Ok(ScopeKind::Version),
        _ => Err(StorageError::Corrupt),
    }
}
