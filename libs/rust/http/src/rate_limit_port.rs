use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use typed_builder::TypedBuilder;

use crate::{Config, MemoryRateLimitStore};

/// Counts attempts per key within a window.
pub trait RateLimitStore: Send + Sync {
    fn capabilities(&self) -> RateLimitCapabilities;

    /// Counts one attempt for `key` and decides whether it stays within `window`'s limit.
    fn hit<'a>(&'a self, key: &'a str, window: &'a RateWindow) -> BoxFuture<'a, Result<Decision>>;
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RateWindow {
    pub length: Duration,
    pub limit: u32,
}

pub fn default_rate_limit_store(_config: &Config) -> Arc<dyn RateLimitStore> {
    Arc::new(MemoryRateLimitStore::default())
}
