use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{
    Allowance, Caller, Entitlements, EntitlementsCapabilities, FreedBytes, StoreAsk, WriteAsk,
    WriteOperation,
};

/// Allows or refuses each call before Core locks a row.
/// It answers from rows only: it locks and writes nothing and makes no outside call.
pub trait CallerPolicy: Send + Sync {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>>;
}

/// Allows every call; as Entitlements it rules on no operation and allows every store.
pub struct AllowAll;

/// A call as Core resolves it. The caller's tenant is the call's tenant.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CallContext<'a> {
    pub caller: &'a Caller,
    pub operation: CallOperation,
    // TODO(#531): carry the call's target, so a Host finds the space of a call that names only an item.
    /// The space the call names, by slug or ID, if it names one.
    pub space: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallOperation {
    /// A read's catalog name, such as `list_tasks`.
    Read(&'static str),
    Write(WriteOperation),
}

impl CallerPolicy for AllowAll {
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }
}

impl Entitlements for AllowAll {
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    fn audit_enabled<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(false)).boxed()
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[],
        }
    }

    fn check_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    fn settle_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store_id: Uuid,
        _size: Option<u64>,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _freed: &'a [FreedBytes],
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }
}

impl From<&'static str> for CallOperation {
    fn from(name: &'static str) -> Self {
        Self::Read(name)
    }
}

impl From<WriteOperation> for CallOperation {
    fn from(operation: WriteOperation) -> Self {
        Self::Write(operation)
    }
}
