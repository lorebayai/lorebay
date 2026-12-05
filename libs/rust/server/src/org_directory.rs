use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::DatabaseTransaction;

use crate::OrgConfig;

/// Creates the server's first org at its first start.
pub trait OrgDirectory: Send + Sync {
    fn bootstrap<'a>(&'a self, transaction: &'a DatabaseTransaction) -> BoxFuture<'a, Result<()>>;
}

/// Creates no org.
pub struct NoBootstrapOrg;

impl OrgDirectory for NoBootstrapOrg {
    fn bootstrap<'a>(&'a self, _transaction: &'a DatabaseTransaction) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }
}

pub fn default_org_directory(_config: &OrgConfig) -> Arc<dyn OrgDirectory> {
    Arc::new(NoBootstrapOrg)
}
