use std::env;
#[cfg(feature = "postgres")]
use std::future::poll_fn;
#[cfg(feature = "postgres")]
use std::pin::Pin;
#[cfg(feature = "postgres")]
use std::str::from_utf8;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
#[cfg(feature = "postgres")]
use axum::body::{Body, HttpBody};
use futures_util::StreamExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_core::{Hint, LiveBus, LiveMessage, Scope};
use lorebay_database::{Backend, Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_jobs::{InProcessLeases, JobLeases, PostgresLeases, ProcessRole, RunnerSettings};
#[cfg(feature = "postgres")]
use lorebay_live::PostgresLiveBus;
use lorebay_live::{Frame, InProcessLiveBus, LiveStream, ScopeCheck};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteFile, SqliteTemplate};
use lorebay_types::Secret;
use sea_orm::DatabaseConnection;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use thiserror::Error;
use tokio::time::timeout;

pub const WAIT: Duration = Duration::from_secs(60);

pub struct AllowAll;

impl ScopeCheck for AllowAll {
    fn check<'a>(&'a self, scopes: &'a [Scope]) -> BoxFuture<'a, Result<Vec<bool>>> {
        Box::pin(ready(Ok(vec![true; scopes.len()])))
    }
}

pub struct TestDatabase {
    pub database: Database,
    pub url: Secret<String>,
    leases: Arc<dyn JobLeases>,
    _guard: DatabaseGuard,
}

impl TestDatabase {
    pub fn bus(&self) -> Arc<dyn LiveBus> {
        #[cfg(feature = "postgres")]
        if self.database.backend() == Backend::Postgres {
            return Arc::new(PostgresLiveBus::new(
                self.database.clone(),
                self.url.clone(),
                100,
            ));
        }
        Arc::new(InProcessLiveBus::new(100))
    }

    pub async fn connect_observer(&self) -> Result<DatabaseConnection> {
        Ok(DatabaseOptions::from_url(self.url.clone())?
            .connect_for_migrations()
            .await?)
    }

    pub fn runner_settings(&self) -> RunnerSettings {
        let mut parts = lorebay_types::Parts::default();
        parts.insert(lorebay_core::Settings::default());
        RunnerSettings::builder()
            .parts(Arc::new(parts))
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

#[derive(Debug, Error)]
pub enum PublishError {
    #[error(transparent)]
    Publish(#[from] anyhow::Error),
}

pub fn backend() -> Backend {
    static BACKEND: OnceLock<Backend> = OnceLock::new();
    *BACKEND.get_or_init(|| match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("postgres") => Backend::Postgres,
        _ => Backend::Sqlite,
    })
}

pub async fn commit(database: &Database, bus: &dyn LiveBus, hints: &[Hint]) -> Result<()> {
    database
        .write(async |transaction| {
            bus.publish(transaction, hints).await?;
            Ok::<_, PublishError>(())
        })
        .await?;
    Ok(())
}

pub async fn message(stream: &mut BoxStream<'static, LiveMessage>) -> Result<LiveMessage> {
    timeout(WAIT, stream.next())
        .await?
        .context("the live subscription closed before the next message")
}

#[expect(
    clippy::expect_used,
    reason = "The shared deadline and EOF diagnostics identify a failed scenario"
)]
pub async fn next_frame(stream: &mut LiveStream) -> Frame {
    timeout(WAIT, stream.next())
        .await
        .expect("the page did not receive a frame in time")
        .expect("the live stream closed before the next frame")
}

#[cfg(feature = "postgres")]
pub async fn sse_event(body: &mut Body) -> Result<(String, serde_json::Value)> {
    let wire = sse_frame(body)
        .await?
        .context("the SSE response ended before the next event")?;
    let (event, data) = wire
        .split_once('\n')
        .context("the SSE event has no data line")?;
    let event = event
        .strip_prefix("event: ")
        .context("the SSE frame has no event name")?;
    let data = data
        .strip_prefix("data: ")
        .context("the SSE event has no data field")?;
    Ok((event.to_owned(), serde_json::from_str(data)?))
}

#[cfg(feature = "postgres")]
pub async fn sse_frame(body: &mut Body) -> Result<Option<String>> {
    let Some(frame) = timeout(WAIT, poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx))).await?
    else {
        return Ok(None);
    };
    let bytes = frame?
        .into_data()
        .ok()
        .context("the next SSE frame has no data")?;
    Ok(Some(from_utf8(&bytes)?.to_owned()))
}

pub async fn test_database() -> Result<TestDatabase> {
    static POSTGRES: PostgresTemplate = PostgresTemplate::new();
    static SQLITE: SqliteTemplate = SqliteTemplate::new();
    let (url, guard) = match backend() {
        Backend::Postgres => {
            let database = POSTGRES.copy(migrate_schema).await?;
            (
                database.url(),
                DatabaseGuard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = SQLITE
                .copy(async |path| migrate_schema(&format!("sqlite://{}", path.display())).await)
                .await?;
            (
                format!("sqlite://{}", file.path().display()),
                DatabaseGuard::Sqlite { _file: file },
            )
        }
    };
    let url = Secret::from(url);
    let options = DatabaseOptions::from_url(url.clone())?;
    let database = Database::connect(&options).await?;
    let leases: Arc<dyn JobLeases> = match backend() {
        Backend::Postgres => Arc::new(PostgresLeases::new(url.clone())),
        Backend::Sqlite => Arc::new(InProcessLeases::default()),
    };
    Ok(TestDatabase {
        database,
        url,
        leases,
        _guard: guard,
    })
}

async fn migrate_schema(url: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(Secret::from(url.to_owned()))?;
    let admin = options.connect_for_migrations().await?;
    let migrated = migrate(&admin, Migrator, HostMigrations::default()).await;
    admin.close().await?;
    migrated?;
    Ok(())
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        [
            lorebay_core::migrations(),
            lorebay_jobs::migrations(),
            lorebay_live::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
