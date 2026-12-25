use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::StorageOrigin;
use lorebay_core::{
    Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject, Preview,
    StoreAsk, Unlimited, WriteAsk, WriteOperation, WriteSubject, person_by_id,
};
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use uuid::Uuid;

pub(crate) struct DaemonEntitlements(pub(crate) Unlimited);

impl Entitlements for DaemonEntitlements {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        self.0.allow(transaction, ask)
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        self.0.audit_enabled(connection, tenant_id, at)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        self.0.capabilities()
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        self.0.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        Box::pin(async move {
            let mut preview = self.0.preview(connection, ask).await?;
            let person = match ask.subject {
                Some(WriteSubject::Person(id)) => Some(id),
                Some(
                    WriteSubject::Account(_)
                    | WriteSubject::AddPerson(_)
                    | WriteSubject::ControlOperation { .. }
                    | WriteSubject::PersonChange { .. }
                    | WriteSubject::SpaceRoleCap { .. }
                    | WriteSubject::SpaceVisibility(_)
                    | WriteSubject::Tenant(_),
                )
                | None => None,
            };
            if let (WriteOperation::RemovePerson, Some(id), Some(caller)) =
                (ask.operation, person, ask.caller)
            {
                let connection = match connection {
                    DatabaseExecutor::Connection(connection) => {
                        DatabaseExecutor::Connection(connection)
                    }
                    DatabaseExecutor::Transaction(transaction) => {
                        DatabaseExecutor::Transaction(transaction)
                    }
                    DatabaseExecutor::OwnedTransaction(transaction) => {
                        DatabaseExecutor::Transaction(transaction)
                    }
                };
                if let Some(person) = person_by_id(connection, &caller.tenant_id, id).await?
                    && person.removed_at.is_none()
                {
                    let line = format!(
                        "{}'s account {} stops: its password and any setup link stop working.",
                        person.name, person.username
                    );
                    preview.lines.push(line.into());
                }
            }
            Ok(preview)
        })
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        self.0.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.0.settle_store(transaction, store_id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.0.free_bytes(transaction, freed, origin)
    }
}
