use std::time::Duration;

use lorebay_types::Secret;
use sea_orm::{
    ConnectOptions, DatabaseConnection, DbErr, SqlxPostgresConnector, SqlxSqliteConnector,
};
use thiserror::Error;
use tracing::Dispatch;
use tracing::instrument::WithSubscriber;

use crate::WRITE_BOUND;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Postgres,
    Sqlite,
}

/// How the server connects, from `database_url`.
#[derive(Clone, Debug)]
pub struct DatabaseOptions {
    url: Secret<String>,
    backend: Backend,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error(transparent)]
    Connect(#[from] DbErr),
    #[error("database_url must start with postgres://, postgresql:// or sqlite:, not {scheme}")]
    UnknownScheme { scheme: String },
}

impl DatabaseOptions {
    /// Validates the database URL scheme without exposing the rest of the URL.
    pub fn from_url(url: Secret<String>) -> Result<Self, DatabaseError> {
        let value = url.expose();
        let backend = if value.starts_with("postgres://") || value.starts_with("postgresql://") {
            Backend::Postgres
        } else if value.starts_with("sqlite:") {
            Backend::Sqlite
        } else {
            return Err(DatabaseError::UnknownScheme {
                scheme: safe_scheme(value).to_owned(),
            });
        };
        Ok(Self { url, backend })
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// A read-write connection with no write bound, for migrations alone.
    pub async fn connect_for_migrations(&self) -> Result<DatabaseConnection, DatabaseError> {
        self.connect(PoolMode::Migrations).await
    }

    pub(crate) async fn connect_runtime(&self) -> Result<DatabaseConnection, DatabaseError> {
        self.connect(PoolMode::Runtime).await
    }

    async fn connect(&self, mode: PoolMode) -> Result<DatabaseConnection, DatabaseError> {
        let mut options = ConnectOptions::new(self.url.expose().clone());
        options.sqlx_logging(false);

        // The driver connector spans record the full URL in ConnectOptions.
        let dispatch = Dispatch::none();
        // SeaORM's generic connector puts malformed URLs in its errors.
        match self.backend {
            Backend::Postgres => {
                let max_connections = match mode {
                    PoolMode::Migrations => 1,
                    PoolMode::Runtime => POSTGRES_MAX_CONNECTIONS,
                };
                options
                    .max_connections(max_connections)
                    .connect_timeout(CONNECT_TIMEOUT);
                if let PoolMode::Runtime = mode {
                    options.map_sqlx_postgres_opts(|options| {
                        options.options([("default_transaction_read_only", "on")])
                    });
                }
                Ok(SqlxPostgresConnector::connect(options)
                    .with_subscriber(dispatch)
                    .await?)
            }
            Backend::Sqlite => {
                options
                    .max_connections(1)
                    .acquire_timeout(CONNECT_TIMEOUT)
                    .map_sqlx_sqlite_opts(|options| {
                        options
                            .create_if_missing(true)
                            .foreign_keys(true)
                            .busy_timeout(WRITE_BOUND)
                    });
                Ok(SqlxSqliteConnector::connect(options)
                    .with_subscriber(dispatch)
                    .await?)
            }
        }
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const POSTGRES_MAX_CONNECTIONS: u32 = 10;

enum PoolMode {
    Migrations,
    Runtime,
}

fn safe_scheme(url: &str) -> &str {
    url.split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| {
            (1..=16).contains(&scheme.len())
                && scheme
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        })
        .unwrap_or("an unknown scheme")
}
