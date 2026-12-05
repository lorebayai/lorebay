use futures_util::future::BoxFuture;
use lorebay_core::{DatabaseTransactions, WriteRecord};
use lorebay_database::{Database, begin_read};
use sea_orm::DatabaseTransaction;

pub(super) struct Transactions(pub Database);

impl DatabaseTransactions for Transactions {
    fn begin_read(&self) -> BoxFuture<'_, anyhow::Result<DatabaseTransaction>> {
        Box::pin(async { Ok(begin_read(self.0.connection()).await?) })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, anyhow::Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, anyhow::Result<DatabaseTransaction>> {
        Box::pin(async { Ok(self.0.begin_write().await?) })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        _record: Option<WriteRecord<'a>>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move { Ok(self.0.commit_write(transaction).await?) })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, anyhow::Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}
