use std::fmt::Debug;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use typed_builder::TypedBuilder;

use crate::{Config, InProcessLeases, LeaseKey};

/// Grants each lease key to one session at a time.
pub trait JobLeases: Debug + Send + Sync {
    fn capabilities(&self) -> JobLeasesCapabilities;

    /// Opens a lease session. Every key it holds is freed when the session ends.
    fn open(&self) -> BoxFuture<'_, Result<Box<dyn LeaseSession>>>;
}

pub trait LeaseSession: Send {
    /// Tries available keys in one call and answers the requested keys it holds, once per key.
    /// An empty batch still reaches the session.
    fn try_take<'a>(&'a mut self, keys: &'a [LeaseKey]) -> BoxFuture<'a, Result<Vec<LeaseKey>>>;

    /// Frees the key, or returns false if this session did not hold it.
    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>>;

    /// Returns an error once the session and its leases are lost.
    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>>;

    /// Frees all held keys and closes the session.
    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JobLeasesCapabilities {
    /// Whether leases hold across processes.
    pub multi_replica: bool,
}

/// Supplies in-process leases. A server using Postgres leases builds its adapter from the database URL.
pub fn default_job_leases(_config: &Config) -> Arc<dyn JobLeases> {
    Arc::new(InProcessLeases::default())
}
