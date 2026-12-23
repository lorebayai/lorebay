use lorebay_core::{
    AgentWriteReservation, ErasureRecord, LibraryState, OperationWriteRecord, WriteOutcome,
};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;

#[derive(Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreparedWrite<T> {
    #[builder(default = Vec::new())]
    pub erasure_records: Vec<ErasureRecord>,
    #[builder(default = None)]
    pub rate_limit_reservation: Option<AgentWriteReservation>,
    pub value: T,
    #[builder(default = Vec::new())]
    pub records: Vec<OperationWriteRecord>,
}

impl<T> PreparedWrite<T> {
    pub(crate) fn empty(value: T) -> Self {
        Self {
            value,
            erasure_records: Vec::new(),
            records: Vec::new(),
            rate_limit_reservation: None,
        }
    }

    pub(crate) fn records(value: T, records: Vec<OperationWriteRecord>) -> Self {
        Self {
            value,
            erasure_records: Vec::new(),
            records,
            rate_limit_reservation: None,
        }
    }

    pub(crate) fn into_outcome(self) -> WriteOutcome<T> {
        WriteOutcome {
            value: self.value,
            erasure_records: self.erasure_records,
            records: self.records,
            rate_limit_reservation: self.rate_limit_reservation,
        }
    }

    pub(crate) fn with_value<U>(self, value: U) -> PreparedWrite<U> {
        PreparedWrite {
            value,
            erasure_records: self.erasure_records,
            records: self.records,
            rate_limit_reservation: self.rate_limit_reservation,
        }
    }
}

impl<T> From<WriteOutcome<T>> for PreparedWrite<T> {
    fn from(outcome: WriteOutcome<T>) -> Self {
        Self {
            value: outcome.value,
            erasure_records: outcome.erasure_records,
            records: outcome.records,
            rate_limit_reservation: outcome.rate_limit_reservation,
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
            library
                .finish_write_with_erasures(
                    transaction,
                    &prepared.records,
                    &prepared.erasure_records,
                    prepared.rate_limit_reservation,
                )
                .await?;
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

pub(super) async fn rollback(transaction: DatabaseTransaction, operation: &str) {
    if let Err(error) = transaction.rollback().await {
        tracing::warn!(%error, operation, "could not roll back write transaction");
    }
}
