use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;

use crate::{Config, MemoryRateLimitStore};

/// Counts attempts per key within a window.
pub trait RateLimitStore: Send + Sync {
    /// Describes whether all processes share the limiter's state.
    fn capabilities(&self) -> RateLimitCapabilities;

    /// Reports whether `key` waits, and for how long, without counting an attempt.
    fn check<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Decision>>;

    /// Counts one attempt for `key` within `window` and decides it against `limit`.
    fn hit<'a>(
        &'a self,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> BoxFuture<'a, Result<Decision>>;

    /// Counts one attempt inside an existing write transaction when supported by this store.
    fn hit_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _key: &'a str,
        _window: Duration,
        _limit: &'a AttemptLimit,
    ) -> Option<BoxFuture<'a, Result<Decision>>> {
        None
    }

    /// Clears `key`'s count and wait.
    fn reset<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    Allowed,
    Limited { retry_after: Duration },
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RateLimitCapabilities {
    /// Whether every process sees the same counts.
    pub shared: bool,
}

/// The attempt threshold and optional doubling wait for a key.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AttemptLimit {
    pub attempts: NonZeroU32,
    #[builder(default = None)]
    pub wait: Option<DoublingWait>,
}

/// A wait that starts at `first` and doubles up to `cap`.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DoublingWait {
    pub first: Duration,
    pub cap: Duration,
}

pub fn default_rate_limit_store(_config: &Config) -> Arc<dyn RateLimitStore> {
    Arc::new(MemoryRateLimitStore::default())
}
