use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, EntityName, Statement};
use typed_builder::TypedBuilder;

use crate::entity::space;
use crate::{Caller, WriteOperation, WriteRecord};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WriteScope {
    /// Runs exactly one operation, allowing other single-operation writers on Postgres.
    Operation,
    /// Allows multiple operations and serializes with all library writers until commit or rollback.
    Transaction,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperationWriteRecord {
    pub operation: WriteOperation,
    pub caller: Option<Caller>,
    pub space_id: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PendingFileDeletions {
    pub(crate) locations: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteOutcome<T> {
    pub value: T,
    pub records: Vec<OperationWriteRecord>,
    pub pending_deletions: PendingFileDeletions,
}

impl OperationWriteRecord {
    pub fn as_record(&self) -> WriteRecord<'_> {
        WriteRecord {
            operation: self.operation,
            caller: self.caller.as_ref(),
            space_id: self.space_id.clone(),
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "sea-query has no LOCK TABLE builder"
)]
pub(crate) async fn lock_write_entry(
    transaction: &DatabaseTransaction,
    scope: WriteScope,
) -> anyhow::Result<()> {
    if transaction.get_database_backend() != DbBackend::Postgres {
        return Ok(());
    }
    let mode = match scope {
        WriteScope::Operation => "ROW EXCLUSIVE",
        WriteScope::Transaction => "SHARE ROW EXCLUSIVE",
    };
    // Transaction-wide composition must serialize before any operation takes row locks.
    transaction
        .execute_raw(Statement::from_string(
            DbBackend::Postgres,
            format!(
                "LOCK TABLE \"{}\" IN {mode} MODE",
                space::Entity.table_name()
            ),
        ))
        .await?;
    Ok(())
}
