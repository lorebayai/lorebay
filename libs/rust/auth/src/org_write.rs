use lorebay_database::Database;
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, DbErr};

/// Begins a bounded write serializing org bootstrap and person creation per database.
pub async fn begin_org_write(database: &Database) -> Result<DatabaseTransaction, DbErr> {
    let transaction = database.begin_write().await?;
    if transaction.get_database_backend() == DbBackend::Postgres {
        let locked = transaction
            .execute(
                &Query::select()
                    .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(ORG_WRITE_LOCK))
                    .to_owned(),
            )
            .await;
        if let Err(error) = locked {
            if let Err(rollback_error) = transaction.rollback().await {
                tracing::warn!(%rollback_error, "could not roll back failed org lock acquisition");
            }
            return Err(error);
        }
    }
    Ok(transaction)
}

const ORG_WRITE_LOCK: i64 = 0x6f72_675f_7772_6974;
