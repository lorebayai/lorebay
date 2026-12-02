use sea_orm::DatabaseConnection;

/// Removes idempotency records past their expiry.
pub async fn purge_expired_idempotency(_database: &DatabaseConnection) -> anyhow::Result<()> {
    // TODO(#342): delete the expired `idempotency_run` and `idempotency_item` rows.
    Ok(())
}
