use lorebay_core::{LibraryState, OperationWriteRecord, WriteOutcome};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreparedWrite<T> {
    pub value: T,
    #[builder(default = Vec::new())]
    pub records: Vec<OperationWriteRecord>,
}

impl<T> PreparedWrite<T> {
    pub(crate) fn empty(value: T) -> Self {
        Self {
            value,
            records: Vec::new(),
        }
    }

    pub(crate) fn records(value: T, records: Vec<OperationWriteRecord>) -> Self {
        Self { value, records }
    }

    pub(super) fn with_value<U>(self, value: U) -> PreparedWrite<U> {
        PreparedWrite {
            value,
            records: self.records,
        }
    }
}

impl<T> From<WriteOutcome<T>> for PreparedWrite<T> {
    fn from(outcome: WriteOutcome<T>) -> Self {
        Self {
            value: outcome.value,
            records: outcome.records,
        }
    }
}

pub(crate) async fn finish_write<T, E>(
    library: &LibraryState,
    transaction: DatabaseTransaction,
    result: Result<PreparedWrite<T>, E>,
    operation: &str,
) -> Result<T, E>
where
    E: From<anyhow::Error>,
{
    match result {
        Ok(prepared) => {
            library.finish_write(transaction, &prepared.records).await?;
            Ok(prepared.value)
        }
        Err(error) => {
            rollback(transaction, operation).await;
            Err(error)
        }
    }
}

pub(super) async fn finish_optional_write<T, E>(
    library: &LibraryState,
    transaction: DatabaseTransaction,
    result: Result<Option<PreparedWrite<T>>, E>,
    operation: &str,
) -> Result<Option<T>, E>
where
    E: From<anyhow::Error>,
{
    match result {
        Ok(Some(prepared)) => finish_write(library, transaction, Ok(prepared), operation)
            .await
            .map(Some),
        Ok(None) => {
            rollback(transaction, operation).await;
            Ok(None)
        }
        Err(error) => {
            rollback(transaction, operation).await;
            Err(error)
        }
    }
}

async fn rollback(transaction: DatabaseTransaction, operation: &str) {
    if let Err(error) = transaction.rollback().await {
        tracing::warn!(%error, operation, "could not roll back write transaction");
    }
}
