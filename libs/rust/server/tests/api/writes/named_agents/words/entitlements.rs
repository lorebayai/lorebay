use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    AllowAll, Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject,
    Preview, Refusal, StoreAsk, WriteAsk,
};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use std::sync::Mutex;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct ConfirmedCreate {
    pub refusal: Mutex<Option<Refusal>>,
    pub preview_refusal: Mutex<Option<Refusal>>,
}

impl Entitlements for ConfirmedCreate {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if ask.operation == lorebay_core::WriteOperation::CreateSpace
            && let Some(refusal) = self.refusal.lock().unwrap().clone()
        {
            return ready(Ok(Allowance::Refused(refusal))).boxed();
        }
        Entitlements::allow(&AllowAll, transaction, ask)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[lorebay_core::WriteOperation::CreateSpace],
        }
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        if ask.operation == lorebay_core::WriteOperation::CreateSpace
            && let Some(refusal) = self.preview_refusal.lock().unwrap().clone()
        {
            return ready(Ok(Preview::builder().refusal(Some(refusal)).build())).boxed();
        }
        AllowAll.preview(connection, ask)
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(transaction, store_id, size)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(transaction, freed)
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTimeUtc,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(connection, tenant_id, at)
    }
}
