use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use lorebay_database::DEFAULT_WRITE_TIME;
use sea_orm::DatabaseTransaction;
use serde_json::Value;
use typed_builder::TypedBuilder;

use super::key_rows::KeyPurge;
use super::tombstones::CLOCK_MARGIN;
use crate::{ErasureCause, PurgeClass, Scope, ScopeKind, StorageError};

/// Keys order as byte strings; exclusive at `from`, inclusive at `to`, with `None` unbounded.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KeyRange {
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Purges a stable key interval; progress resumes strictly after `from`.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PurgeRequest<'a> {
    /// From `capacity.advanced.batches.purge_step`.
    pub step_rows: u64,
    pub scope: &'a Scope,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    /// Freed locations get bytes rows due immediately in this class.
    pub class: PurgeClass,
    /// This function's own entry in `erasure_entries.parts`, if present.
    #[builder(default = None)]
    pub part: Option<&'a Value>,
}

impl PurgeRequest<'_> {
    /// Row ceiling for space purges, bounded by the purge transaction contract.
    pub fn row_ceiling(&self) -> u64 {
        self.step_rows.saturating_mul(4).min(1_000)
    }
}

/// A step that isn't done returns a `last_key` past `from`; otherwise the row waits for the next round.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PurgeStep {
    pub done: bool,
    pub last_key: Option<String>,
}

/// A table's indexed purge and its extra replay state; names stay stable across processes.
pub trait PurgeFunction: Send + Sync {
    fn name(&self) -> &'static str;
    fn scope_kind(&self) -> ScopeKind;
    fn cause(&self) -> ErasureCause;

    /// Returns disjoint ranges of at most `limit` keys, ordered as byte strings; empty when no split is needed.
    /// An unbounded upper end finishes the split; otherwise the next call resumes after the last upper key.
    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>>;

    /// Removes at most 1,000 rows, recording bytes rows for their locations in this transaction.
    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>>;

    /// Re-applies this part inside the replay's write, bounded by the write time; functions
    /// registered under one name share this replay.
    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>>;
}

/// A crate whose rows name locations; all reads use the scan's snapshot.
pub trait LocationOwner: Send + Sync {
    /// Returns the subset of `locations` named by this owner's rows.
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>>;
}

/// Runs each pair's functions in name order and retains every location owner.
#[derive(Clone)]
pub struct ErasureRegistry {
    pub(super) functions:
        HashMap<(ScopeKind, ErasureCause), BTreeMap<String, Arc<dyn PurgeFunction>>>,
    pub(super) owners: Vec<Arc<dyn LocationOwner>>,
    replays: BTreeMap<String, Arc<dyn PurgeFunction>>,
    personal_context: Option<&'static str>,
    purge_delay: Duration,
}

impl ErasureRegistry {
    /// Refuses a duplicate name within one scope-kind/cause pair and reserves `personal_context`.
    pub fn new(
        functions: Vec<Arc<dyn PurgeFunction>>,
        owners: Vec<Arc<dyn LocationOwner>>,
    ) -> Result<Self, StorageError> {
        let mut registered: HashMap<_, BTreeMap<_, _>> = HashMap::new();
        let mut replays = BTreeMap::new();
        for function in functions {
            let key = (function.scope_kind(), function.cause());
            let name = function.name().to_owned();
            if key.0 == ScopeKind::PersonalContext {
                return Err(StorageError::InvalidScope(format!(
                    "personal_context is reserved for Core: {name}"
                )));
            }
            replays
                .entry(name.clone())
                .or_insert_with(|| function.clone());
            if registered
                .entry(key)
                .or_default()
                .insert(name.clone(), function)
                .is_some()
            {
                return Err(StorageError::DuplicatePurgeFunction {
                    scope_kind: key.0,
                    cause: key.1,
                    name,
                });
            }
        }
        Ok(Self {
            functions: registered,
            owners,
            replays,
            personal_context: None,
            purge_delay: purge_delay(DEFAULT_WRITE_TIME),
        })
    }

    /// Sets the server's `database.write_time`, which the wait before a purge follows.
    pub fn with_write_time(mut self, write_time: Duration) -> Self {
        self.purge_delay = purge_delay(write_time);
        self
    }

    /// Registers Core's reserved `personal_context` purge function once.
    pub fn with_personal_context(
        mut self,
        function: Arc<dyn PurgeFunction>,
    ) -> Result<Self, StorageError> {
        if self.personal_context.is_some() {
            return Err(StorageError::InvalidScope(
                "personal_context already has a registered function".to_owned(),
            ));
        }
        let static_name = function.name();
        if function.scope_kind() != ScopeKind::PersonalContext
            || function.cause() != ErasureCause::Erasure
        {
            return Err(StorageError::InvalidScope(format!(
                "personal_context requires PersonalContext/Erasure: {static_name}"
            )));
        }
        if self.replays.contains_key(static_name) {
            return Err(StorageError::InvalidScope(format!(
                "personal_context name collides with an existing registration: {static_name}"
            )));
        }
        let name = static_name.to_owned();
        self.replays.insert(name.clone(), function.clone());
        self.functions
            .entry((ScopeKind::PersonalContext, ErasureCause::Erasure))
            .or_default()
            .insert(name, function);
        self.personal_context = Some(static_name);
        Ok(self)
    }

    pub(super) fn functions(
        &self,
        scope: &Scope,
        cause: ErasureCause,
    ) -> Option<&BTreeMap<String, Arc<dyn PurgeFunction>>> {
        self.functions.get(&(scope.kind, cause))
    }

    pub(super) fn purge_delay(&self) -> Duration {
        self.purge_delay
    }

    pub(super) fn personal_context_name(&self) -> Option<&'static str> {
        self.personal_context
    }

    pub(super) fn replay(&self, name: &str) -> Option<&Arc<dyn PurgeFunction>> {
        self.replays.get(name)
    }
}

// A purge waits out the erasing write and a write that raced it, on servers whose clocks differ.
fn purge_delay(write_time: Duration) -> Duration {
    write_time * 2 + CLOCK_MARGIN
}

/// Storage's key-row purges, registered alongside consumers' functions for each pair.
pub fn purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [
        ScopeKind::Account,
        ScopeKind::File,
        ScopeKind::Record,
        ScopeKind::Space,
        ScopeKind::Tenant,
        ScopeKind::Version,
    ]
    .into_iter()
    .flat_map(|kind| {
        [
            ErasureCause::Deletion,
            ErasureCause::Erasure,
            ErasureCause::Removal,
        ]
        .into_iter()
        .map(move |cause| Arc::new(KeyPurge { kind, cause }) as Arc<dyn PurgeFunction>)
    })
    .collect()
}
