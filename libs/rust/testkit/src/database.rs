use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

use crate::container::Lease;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// A fresh database that keeps the test Postgres container running while held.
pub struct PostgresDatabase {
    name: String,
    server_url: String,
    lease: Lease,
}

/// A path for a new SQLite file in a temporary folder, which drop removes.
#[derive(Debug)]
pub struct SqliteFile {
    _directory: TempDir,
    path: PathBuf,
}

impl PostgresDatabase {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Drops the database, closes its open connections, and releases its container lease.
    pub async fn remove(self) -> Result<()> {
        let admin = connect_admin(&self.server_url).await?;
        let dropped =
            database_command(&admin, format!("DROP DATABASE {} WITH (FORCE)", self.name)).await;
        let closed = admin.close().await;
        dropped.with_context(|| format!("could not drop test database {}", self.name))?;
        closed?;
        self.lease.release()
    }

    pub fn url(&self) -> String {
        format!("{}/{}", self.server_url, self.name)
    }
}

impl Debug for PostgresDatabase {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("PostgresDatabase")
            .field("name", &self.name)
            .finish()
    }
}

impl SqliteFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Creates a fresh database in the test process's Postgres container, starting it on demand.
pub async fn postgres() -> Result<PostgresDatabase> {
    let (lease, server_url) = Lease::acquire().await?;
    let admin = connect_admin(&server_url).await?;
    // Scenarios check that errors naming the database never show the password, `lorebay_test`.
    let name = format!("scenario_{}", Uuid::now_v7().simple());
    let created = database_command(&admin, format!("CREATE DATABASE {name}")).await;
    let closed = admin.close().await;
    created.with_context(|| format!("could not create test database {name}"))?;
    closed?;
    Ok(PostgresDatabase {
        name,
        server_url,
        lease,
    })
}

/// Returns a path for a fresh SQLite file; connecting with `mode=rwc` creates it.
pub fn sqlite() -> io::Result<SqliteFile> {
    let directory = tempdir()?;
    let path = directory.path().join("lorebay.sqlite3");
    Ok(SqliteFile {
        _directory: directory,
        path,
    })
}

async fn connect_admin(server_url: &str) -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(format!("{server_url}/postgres"));
    options
        .max_connections(1)
        .connect_timeout(CONNECT_TIMEOUT)
        .sqlx_logging(false);
    Database::connect(options)
        .await
        .context("could not reach the test Postgres container")
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no CREATE/DROP DATABASE builder; names are generated UUID identifiers"
)]
async fn database_command(connection: &DatabaseConnection, sql: String) -> Result<()> {
    connection
        .execute_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await?;
    Ok(())
}
