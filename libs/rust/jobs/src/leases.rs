use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

use crate::Config;

/// Grants each job key to one process at a time.
pub trait JobLeases: Send + Sync {
    /// Returns the lease, or `None` while another process holds `key`.
    fn acquire<'a>(&'a self, key: &'a str, ttl: Duration) -> BoxFuture<'a, Result<Option<Lease>>>;

    fn capabilities(&self) -> JobLeasesCapabilities;

    fn release(&self, lease: Lease) -> BoxFuture<'_, Result<()>>;

    /// Extends the lease, or returns `false` when it was lost.
    fn renew<'a>(&'a self, lease: &'a Lease) -> BoxFuture<'a, Result<bool>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JobLeasesCapabilities {
    /// Whether leases hold across processes.
    pub multi_replica: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Lease {
    pub key: String,
}

// TODO(#342): replace with the in-process leases.
pub struct RefusingLeases;

impl JobLeases for RefusingLeases {
    fn acquire<'a>(
        &'a self,
        _key: &'a str,
        _ttl: Duration,
    ) -> BoxFuture<'a, Result<Option<Lease>>> {
        refuse()
    }

    fn capabilities(&self) -> JobLeasesCapabilities {
        JobLeasesCapabilities {
            multi_replica: false,
        }
    }

    fn release(&self, _lease: Lease) -> BoxFuture<'_, Result<()>> {
        refuse()
    }

    fn renew<'a>(&'a self, _lease: &'a Lease) -> BoxFuture<'a, Result<bool>> {
        refuse()
    }
}

pub fn default_job_leases(_config: &Config) -> Arc<dyn JobLeases> {
    Arc::new(RefusingLeases)
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("job leases").into())).boxed()
}
