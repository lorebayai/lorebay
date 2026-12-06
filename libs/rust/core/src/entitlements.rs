use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use typed_builder::TypedBuilder;

use crate::Config;

/// Allows or refuses each operation for its owning tenant, before Core takes any lock.
pub trait Entitlements: Send + Sync {
    fn allow<'a>(
        &'a self,
        operation: &'a str,
        tenant_id: &'a str,
        kind: TenantKind,
    ) -> BoxFuture<'a, Result<Allowance>>;

    fn capabilities(&self) -> EntitlementsCapabilities;

    /// Returns the limits to show for the tenant.
    fn limits<'a>(&'a self, tenant_id: &'a str) -> BoxFuture<'a, Result<Vec<Limit>>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Allowance {
    Allowed,
    Refused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TenantKind {
    Org,
    Personal,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EntitlementsCapabilities {
    pub limits_shown: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Limit {
    pub name: String,
    pub used: u64,
    pub max: u64,
}

pub struct Unlimited;

impl Entitlements for Unlimited {
    fn allow<'a>(
        &'a self,
        _operation: &'a str,
        _tenant_id: &'a str,
        _kind: TenantKind,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
        }
    }

    fn limits<'a>(&'a self, _tenant_id: &'a str) -> BoxFuture<'a, Result<Vec<Limit>>> {
        ready(Ok(Vec::new())).boxed()
    }
}

pub fn default_entitlements(_config: &Config) -> Arc<dyn Entitlements> {
    Arc::new(Unlimited)
}
