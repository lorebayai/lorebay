use std::env;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use serde_json::json;
use tempfile::{TempDir, tempdir};
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell};
use tokio::time::timeout;
use uuid::Uuid;

use crate::container::Lease;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const DAEMON_MIGRATION_TIMEOUT: Duration = Duration::from_secs(120);
const FIXTURE_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A fresh database on the configured test server or the shared test container.
pub struct PostgresDatabase {
    name: String,
    server_url: String,
    lease: Option<Lease>,
}

/// A migration snapshot scoped to the current test container.
#[derive(Default)]
pub struct PostgresTemplate(Mutex<Option<(Uuid, String)>>);

/// A migration snapshot whose database was closed before copying.
#[derive(Default)]
pub struct SqliteTemplate(OnceCell<Vec<u8>>);

/// A path for a new SQLite file in a scratch folder, which drop removes.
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
        self.lease.map_or(Ok(()), Lease::release)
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

impl PostgresTemplate {
    pub const fn new() -> Self {
        Self(Mutex::const_new(None))
    }

    /// Clones a migrated database in the test container. An external server migrates each database.
    pub async fn copy(
        &self,
        migrate: impl AsyncFn(&str) -> Result<()>,
    ) -> Result<PostgresDatabase> {
        let (lease, server_url, generation) = postgres_server().await?;
        let Some(generation) = generation else {
            let database = create_postgres(lease, server_url, None).await?;
            return migrate_postgres(database, &migrate).await;
        };

        let mut cached = self.0.lock().await;
        let name = match cached.as_ref() {
            Some((current, name)) if *current == generation => name.clone(),
            _ => {
                let template = create_postgres(None, server_url.clone(), None).await?;
                let template = migrate_postgres(template, &migrate).await?;
                let name = template.name;
                // The container removes its template when the last scenario releases its lease.
                *cached = Some((generation, name.clone()));
                name
            }
        };
        drop(cached);
        create_postgres(lease, server_url, Some(&name)).await
    }
}

impl SqliteTemplate {
    pub const fn new() -> Self {
        Self(OnceCell::const_new())
    }

    /// Copies the closed, migrated database into a file owned by the caller.
    pub async fn copy(&self, migrate: impl AsyncFnOnce(&Path) -> Result<()>) -> Result<SqliteFile> {
        let file = sqlite()?;
        self.copy_to(file.path(), migrate).await?;
        Ok(file)
    }

    async fn copy_to(
        &self,
        destination: &Path,
        migrate: impl AsyncFnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let contents = self
            .0
            .get_or_try_init(async || {
                let template = sqlite()?;
                migrate(template.path()).await?;
                Ok::<_, anyhow::Error>(fs::read(template.path())?)
            })
            .await?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(destination)?
            .write_all(contents)?;
        Ok(())
    }
}

impl SqliteFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Clones the daemon's schema in the fixture's test container.
pub async fn daemon_postgres(binary: &Path) -> Result<PostgresDatabase> {
    static TEMPLATE: PostgresTemplate = PostgresTemplate::new();
    TEMPLATE
        .copy(async |url| migrate_daemon(binary, url).await)
        .await
}

/// Creates a directory holding a copy of the daemon's SQLite schema on first startup.
pub async fn daemon_sqlite(binary: &Path, directory: &Path) -> Result<()> {
    static TEMPLATE: SqliteTemplate = SqliteTemplate::new();
    if directory.try_exists()? {
        return Ok(());
    }
    fs::DirBuilder::new().mode(0o700).create(directory)?;
    TEMPLATE
        .copy_to(&directory.join("lorebay.sqlite3"), async |path| {
            migrate_daemon(binary, &format!("sqlite:{}", path.display())).await
        })
        .await
}

/// Creates a fresh database on `LOREBAY_TEST_POSTGRES_SERVER` or starts the test container on demand.
/// The server URL ends after the authority and its role can create and drop test databases.
pub async fn postgres() -> Result<PostgresDatabase> {
    let (lease, server_url, _) = postgres_server().await?;
    create_postgres(lease, server_url, None).await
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

async fn migrate_daemon(binary: &Path, url: &str) -> Result<()> {
    let directory = tempdir()?;
    let config = directory.path().join("config.json");
    fs::write(
        &config,
        json!({
            "data_directory": directory.path().join("data"),
            "database_url": url,
            "identity": {"hash_key": FIXTURE_HASH_KEY}
        })
        .to_string(),
    )?;
    // Removing an absent address runs startup migrations before tenant and key creation.
    let output = timeout(
        DAEMON_MIGRATION_TIMEOUT,
        Command::new(binary)
            .arg("--config")
            .arg(config)
            .args(["allowlist", "remove", "fixture@example.test"])
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(
        output.status.success(),
        "could not migrate the daemon fixture: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

async fn postgres_server() -> Result<(Option<Lease>, String, Option<Uuid>)> {
    match env::var("LOREBAY_TEST_POSTGRES_SERVER") {
        Ok(url) => Ok((None, url, None)),
        Err(env::VarError::NotPresent) => {
            let (lease, url, generation) = Lease::acquire().await?;
            Ok((Some(lease), url, Some(generation)))
        }
        Err(error) => Err(error.into()),
    }
}

async fn create_postgres(
    lease: Option<Lease>,
    server_url: String,
    template: Option<&str>,
) -> Result<PostgresDatabase> {
    let admin = connect_admin(&server_url).await?;
    // Scenarios check that errors naming the database never show the password, `lorebay_test`.
    let name = format!("scenario_{}", Uuid::now_v7().simple());
    let mut create = format!("CREATE DATABASE {name}");
    if let Some(template) = template {
        create.push_str(&format!(" TEMPLATE {template}"));
    }
    let created = database_command(&admin, create).await;
    let closed = admin.close().await;
    created.with_context(|| format!("could not create test database {name}"))?;
    closed?;
    Ok(PostgresDatabase {
        name,
        server_url,
        lease,
    })
}

async fn migrate_postgres(
    database: PostgresDatabase,
    migrate: &impl AsyncFn(&str) -> Result<()>,
) -> Result<PostgresDatabase> {
    if let Err(error) = migrate(&database.url()).await {
        database.remove().await?;
        return Err(error);
    }
    Ok(database)
}

async fn connect_admin(server_url: &str) -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(format!("{server_url}/postgres"));
    options
        .max_connections(1)
        .connect_timeout(CONNECT_TIMEOUT)
        .sqlx_logging(false);
    Database::connect(options)
        .await
        .context("could not reach the test Postgres server")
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
