#[cfg(feature = "sqlite")]
use std::fs::Permissions;
#[cfg(feature = "sqlite")]
use std::io::{ErrorKind, Result as IoResult};
#[cfg(feature = "sqlite")]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use sea_orm::{ConnectOptions, Database, DatabaseConnection};
#[cfg(feature = "sqlite")]
use tokio::fs;

pub const DATABASE_FILE: &str = "lorebay.sqlite3";

/// Creates missing SQLite files with mode `0600`; choosing SQLite requires the `sqlite` feature.
// TODO(#347): the server opens through Database, and open_database goes.
pub async fn open_database(
    database_url: Option<&str>,
    directory: &Path,
) -> Result<DatabaseConnection> {
    let options = if let Some(url) = database_url {
        let mut options = ConnectOptions::new(url);
        options
            .max_connections(POSTGRES_MAX_CONNECTIONS)
            .sqlx_logging(false)
            .connect_timeout(DATABASE_CONNECT_TIMEOUT)
            .acquire_timeout(DATABASE_CONNECT_TIMEOUT);
        options
    } else {
        sqlite_options(directory).await?
    };
    let database = Database::connect(options).await.with_context(|| {
        if database_url.is_some() {
            "could not open database selected by database_url".to_owned()
        } else {
            format!(
                "could not open database {}",
                directory.join(DATABASE_FILE).display()
            )
        }
    })?;
    Ok(database)
}

#[cfg(feature = "sqlite")]
const DATABASE_MODE: u32 = 0o600;
#[cfg(feature = "sqlite")]
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const DATABASE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const POSTGRES_MAX_CONNECTIONS: u32 = 5;

#[cfg(feature = "sqlite")]
pub(crate) async fn create_database(path: &Path) -> IoResult<()> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(DATABASE_MODE)
        .open(path)
        .await
    {
        Ok(file) => {
            file.set_permissions(Permissions::from_mode(DATABASE_MODE))
                .await
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(feature = "sqlite")]
async fn sqlite_options(directory: &Path) -> Result<ConnectOptions> {
    let path = directory.join(DATABASE_FILE);
    create_database(&path)
        .await
        .with_context(|| format!("could not create database {}", path.display()))?;
    let filename = path.clone();
    let mut options = ConnectOptions::new("sqlite://");
    options
        .max_connections(1)
        .sqlx_logging(false)
        .map_sqlx_sqlite_opts(move |options| {
            options
                .filename(&filename)
                .create_if_missing(false)
                .foreign_keys(true)
                .busy_timeout(SQLITE_BUSY_TIMEOUT)
        });
    Ok(options)
}

#[cfg(not(feature = "sqlite"))]
async fn sqlite_options(_directory: &Path) -> Result<ConnectOptions> {
    anyhow::bail!("SQLite database backend is disabled; enable lorebay-database's sqlite feature")
}
