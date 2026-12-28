use std::collections::HashMap;

use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

/// The Host's time zones for people, read in the caller's open transaction.
pub trait PersonTimeZones: Send + Sync {
    /// Missing people or unset zones are omitted; Core uses UTC for them.
    fn time_zones<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        tenant: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, anyhow::Result<HashMap<Uuid, String>>>;
}
