use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, Database, WriteError};
use lorebay_types::Clock;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, DatabaseTransaction, DbErr, EntityTrait, QuerySelect,
};

use super::{Counter, check_wait, utc_time};
use crate::entity::rate_limit::{ActiveModel, Column, Entity, Model};
use crate::{AttemptLimit, Decision, RateLimitCapabilities, RateLimitStore, TransactionHit};

/// Every process connected to the database sees the same counts and waits.
#[derive(Clone)]
pub struct DatabaseRateLimitStore {
    database: Database,
    clock: Arc<dyn Clock>,
}

impl Debug for DatabaseRateLimitStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("DatabaseRateLimitStore")
    }
}

impl DatabaseRateLimitStore {
    /// Uses the database's migrated rate-limit table and the supplied clock.
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Self { database, clock }
    }

    async fn count(
        &self,
        transaction: &DatabaseTransaction,
        key: &str,
        window: Duration,
        limit: &AttemptLimit,
    ) -> Result<Decision, DbErr> {
        let row = self.lock_counter(transaction, key).await?;
        let counter = Counter::builder()
            .attempts(u64::try_from(row.attempts).map_err(|error| DbErr::Type(error.to_string()))?)
            .window_started_at(row.window_started_at.to_utc())
            .wait_until(row.wait_until.map(|time| time.to_utc()))
            .expires_at(row.expires_at.to_utc())
            .build();
        let (counter, decision) = counter.hit(utc_time(self.clock.now())?, window, limit)?;
        active_counter(row.key, counter)?
            .update(transaction)
            .await?;
        Ok(decision)
    }

    async fn lock_counter(
        &self,
        transaction: &DatabaseTransaction,
        key: &str,
    ) -> Result<Model, DbErr> {
        loop {
            let fresh = Counter::fresh(utc_time(self.clock.now())?);
            Entity::insert(active_counter(key.to_owned(), fresh)?)
                .on_conflict(OnConflict::column(Column::Key).do_nothing().to_owned())
                .exec_without_returning(transaction)
                .await?;
            let row = Entity::find_by_id(key);
            let row = match self.database.backend() {
                Backend::Postgres => row.lock_exclusive(),
                Backend::Sqlite => row,
            };
            if let Some(row) = row.one(transaction).await? {
                return Ok(row);
            }
            // A reset or retention can remove the conflicting row before the lock.
        }
    }
}

impl RateLimitStore for DatabaseRateLimitStore {
    fn capabilities(&self) -> RateLimitCapabilities {
        RateLimitCapabilities { shared: true }
    }

    fn check<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Decision>> {
        Box::pin(async move {
            let row = Entity::find_by_id(key)
                .one(self.database.connection())
                .await?;
            let wait_until = row.and_then(|row| row.wait_until).map(|time| time.to_utc());
            Ok(check_wait(wait_until, utc_time(self.clock.now())?)?)
        })
    }

    fn hit<'a>(
        &'a self,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> BoxFuture<'a, Result<Decision>> {
        Box::pin(async move {
            self.database
                .write(async |transaction| self.count(transaction, key, window, limit).await)
                .await
                .map_err(write_error)
        })
    }

    fn hit_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> Option<BoxFuture<'a, Result<TransactionHit>>> {
        Some(Box::pin(async move {
            let decision = self.count(transaction, key, window, limit).await?;
            Ok(TransactionHit::builder().decision(decision).build())
        }))
    }

    fn reset<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.database
                .write(async |transaction| {
                    Entity::delete_by_id(key)
                        .exec(transaction)
                        .await
                        .map(|_| ())
                })
                .await
                .map_err(write_error)
        })
    }
}

fn active_counter(key: String, counter: Counter) -> Result<ActiveModel, DbErr> {
    Ok(ActiveModel {
        key: Set(key),
        attempts: Set(
            i32::try_from(counter.attempts).map_err(|error| DbErr::Type(error.to_string()))?
        ),
        window_started_at: Set(counter.window_started_at.fixed_offset()),
        wait_until: Set(counter.wait_until.map(|time| time.fixed_offset())),
        expires_at: Set(counter.expires_at.fixed_offset()),
    })
}

fn write_error(error: WriteError<DbErr>) -> anyhow::Error {
    match error {
        WriteError::Operation(error) => error.into(),
        error => error.into(),
    }
}
