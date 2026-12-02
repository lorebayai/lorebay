use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

/// The test Postgres server, without a database name.
pub const POSTGRES_URL: &str = "postgres://lorebay_test:lorebay_test@127.0.0.1:55432";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const START_POSTGRES: &str = "docker run --rm -d --name lorebay-test-postgres --tmpfs /var/lib/postgresql -e POSTGRES_USER=lorebay_test -e POSTGRES_PASSWORD=lorebay_test -e POSTGRES_DB=postgres -p 127.0.0.1:55432:5432 postgres:18.7@sha256:2ea8630df176ad090ec92136dee850397c5af8781e4bcf2e4162593691c61bbc -c fsync=off -c synchronous_commit=off -c full_page_writes=off";

/// A database of its own on the test Postgres server; `remove` drops it.
#[derive(Debug)]
pub struct PostgresDatabase {
    name: String,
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

    /// Drops the database, closing any connection still open to it.
    pub async fn remove(self) -> Result<()> {
        let admin = connect_admin().await?;
        let dropped =
            database_command(&admin, format!("DROP DATABASE {} WITH (FORCE)", self.name)).await;
        let closed = admin.close().await;
        dropped.with_context(|| format!("could not drop test database {}", self.name))?;
        Ok(closed?)
    }

    pub fn url(&self) -> String {
        format!("{POSTGRES_URL}/{}", self.name)
    }
}

impl SqliteFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Creates a fresh database on the test Postgres server at [`POSTGRES_URL`].
pub async fn postgres() -> Result<PostgresDatabase> {
    let admin = connect_admin().await?;
    // Scenarios check that errors naming the database never show the password, `lorebay_test`.
    let name = format!("scenario_{}", Uuid::now_v7().simple());
    let created = database_command(&admin, format!("CREATE DATABASE {name}")).await;
    let closed = admin.close().await;
    created.with_context(|| format!("could not create test database {name}"))?;
    closed?;
    Ok(PostgresDatabase { name })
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

async fn connect_admin() -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(format!("{POSTGRES_URL}/postgres"));
    options
        .max_connections(1)
        .connect_timeout(CONNECT_TIMEOUT)
        .sqlx_logging(false);
    Database::connect(options).await.with_context(|| {
        format!("Postgres is required at 127.0.0.1:55432. Start it with: {START_POSTGRES}")
    })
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
