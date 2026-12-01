use std::fs::{DirBuilder, Permissions, set_permissions};
use std::future::Future;
use std::io::{ErrorKind, Result as IoResult};
use std::num::NonZeroU32;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use lorebay_base::{RateLimiter, SystemClock};
use lorebay_lib_core::LibraryState;
use lorebay_lib_migration::{MIGRATION_LOCK, Migrator as LibraryMigrator};
use lorebayd_migration::Migrator as ProductMigrator;
use sea_orm::sea_query::{Alias, DynIden, Expr, ExprTrait, Func, Query};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DatabaseTransaction, DbBackend,
    SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigratorTrait, SchemaManager, seaql_migrations};
use tokio::fs;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;

use crate::Config;
use crate::api::{self, ApiError, Envelope};
use crate::domain::account;
use crate::domain::initialize_tenant;
use crate::domain::person_sign_in::Identity;
use crate::domain::token::TokenSigner;
use crate::domain::user_store::UserStore;
use crate::domain::users::FileUserStore;
use crate::oauth::{self, OAuthState};
use crate::storage::LocalDirectory;
use crate::time::now_millis;
use crate::{files, library, worker};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServerState {
    pub database: DatabaseConnection,
    pub storage: Arc<LocalDirectory>,
    pub identity: Arc<Identity>,
    pub library: LibraryState,
    ready: Arc<AtomicBool>,
    oauth: OAuthState,
}

/// Applies pending database migrations before serving; the caller owns binding and shutdown signals.
pub async fn run(
    config: Config,
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    config.validate()?;
    let users_path = config
        .users_file
        .as_deref()
        .context("users_file path is required")?;
    let users: Arc<dyn UserStore> = Arc::new(FileUserStore::load(users_path).await?);
    create_data_directory(&config.data_directory).with_context(|| {
        format!(
            "could not create data_directory {}",
            config.data_directory.display()
        )
    })?;
    let database = open_database(&config).await?;
    let result = async {
        account::sync(&database, users.as_ref(), now_millis()?).await?;
        let identity = Arc::new(identity(config.clone(), users)?);
        let settings = library::settings(&config);
        let storage = Arc::new(LocalDirectory::open(&config, settings.upload_size_limit).await?);
        let library = library::state(settings, &database, identity.clone(), storage.clone())?;
        initialize_tenant(&library, &database).await?;
        let state = ServerState::builder()
            .library(library)
            .storage(storage)
            .oauth(OAuthState::new(
                &config,
                database.clone(),
                identity.clone(),
            )?)
            .identity(identity)
            .database(database.clone())
            .ready(Arc::new(AtomicBool::new(true)))
            .build();
        serve_until_shutdown(listener, state, shutdown).await
    }
    .await;
    database.close().await.context("could not close database")?;
    result
}

/// Readiness remains observable for one second before connections stop being accepted.
const READINESS_PROPAGATION: Duration = Duration::from_secs(1);
/// Total shutdown budget, including readiness propagation, measured from the signal.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);
const HEALTH_PATH: &str = "/healthz";
const READINESS_PATH: &str = "/readyz";
const API_PREFIX: &str = "/api/v1";
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
const DATABASE_FILE: &str = "lorebay.sqlite3";
const DATA_DIRECTORY_MODE: u32 = 0o700;
const DATABASE_MODE: u32 = 0o600;
const EARLIER_LIBRARY_MIGRATIONS: &[&str] = &["m20261118_000001_create_space_tables"];
const EARLIER_PRODUCT_MIGRATIONS: &[&str] = &[
    "m20261116_000001_create_tables",
    "m20261118_000001_create_product_tables",
];
const EARLIER_FILE_TABLE: &str = "space_artifact";
const TENANT_TABLE: &str = "space_tenant";
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const DATABASE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const POSTGRES_MAX_CONNECTIONS: u32 = 5;

fn identity(config: Config, users: Arc<dyn UserStore>) -> Result<Identity> {
    let limit =
        NonZeroU32::new(config.login_rate_limit).context("login_rate_limit must be positive")?;
    Ok(Identity::builder()
        .user_store(users)
        .signer(TokenSigner::load(
            &config.data_directory,
            &config.public_url,
        )?)
        .limiter(RateLimiter::new(
            limit,
            Duration::from_secs(config.login_rate_window_seconds),
            Arc::new(SystemClock),
        ))
        .device_limiter(RateLimiter::new(
            NonZeroU32::new(config.device_rate_limit)
                .context("device_rate_limit must be positive")?,
            Duration::from_secs(config.device_rate_window_seconds),
            Arc::new(SystemClock),
        ))
        .device_verification_limiter(RateLimiter::new(
            NonZeroU32::new(config.device_verification_rate_limit)
                .context("device_verification_rate_limit must be positive")?,
            Duration::from_secs(config.device_verification_rate_window_seconds),
            Arc::new(SystemClock),
        ))
        .config(config)
        .build())
}

fn create_data_directory(directory: &Path) -> IoResult<()> {
    match DirBuilder::new()
        .mode(DATA_DIRECTORY_MODE)
        .create(directory)
    {
        // The umask can clear owner bits, so set the exact mode after creation.
        Ok(()) => set_permissions(directory, Permissions::from_mode(DATA_DIRECTORY_MODE)),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let parent = directory
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .ok_or(error)?;
            create_data_directory(parent)?;
            create_data_directory(directory)
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists && directory.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

async fn create_database(path: &Path) -> IoResult<()> {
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

async fn open_database(config: &Config) -> Result<DatabaseConnection> {
    let options = if let Some(url) = &config.database_url {
        let mut options = ConnectOptions::new(url);
        options
            .max_connections(POSTGRES_MAX_CONNECTIONS)
            .sqlx_logging(false)
            .connect_timeout(DATABASE_CONNECT_TIMEOUT)
            .acquire_timeout(DATABASE_CONNECT_TIMEOUT);
        options
    } else {
        sqlite_options(&config.data_directory).await?
    };
    let database = Database::connect(options).await.with_context(|| {
        if config.database_url.is_some() {
            "could not open database selected by database_url".to_owned()
        } else {
            format!(
                "could not open database {}",
                config.data_directory.join(DATABASE_FILE).display()
            )
        }
    })?;
    if let Err(error) = migrate_database(&database, &config.data_directory).await {
        database.close().await.with_context(|| {
            format!("could not close database after startup failure: {error:#}")
        })?;
        return Err(error);
    }
    Ok(database)
}

async fn migrate_database(database: &DatabaseConnection, directory: &Path) -> Result<()> {
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .context("could not begin database migration transaction")?;
    let result = async {
        if database.get_database_backend() == DbBackend::Postgres {
            transaction
                .query_one(
                    Query::select()
                        .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(MIGRATION_LOCK)),
                )
                .await
                .context("could not acquire database_url startup lock")?;
        }
        reject_earlier_data_directory(&transaction, directory).await?;
        ProductMigrator::up_in_transaction(&transaction)
            .await
            .with_context(|| {
                if database.get_database_backend() == DbBackend::Postgres {
                    "could not migrate database selected by database_url".to_owned()
                } else {
                    format!(
                        "could not migrate database {}",
                        directory.join(DATABASE_FILE).display()
                    )
                }
            })
    }
    .await;
    if let Err(error) = result {
        // SQLx queues rollback on drop, so startup failure must await it before process exit.
        transaction.rollback().await.with_context(|| {
            format!("could not roll back database after startup failure: {error:#}")
        })?;
        return Err(error);
    }
    transaction
        .commit()
        .await
        .context("could not commit database migrations")
}

async fn reject_earlier_data_directory(
    transaction: &DatabaseTransaction,
    directory: &Path,
) -> Result<()> {
    let manager = SchemaManager::new(transaction);
    if has_earlier_schema_migration(
        transaction,
        LibraryMigrator::migration_table_name(),
        EARLIER_LIBRARY_MIGRATIONS,
    )
    .await?
        || has_earlier_schema_migration(
            transaction,
            ProductMigrator::migration_table_name(),
            EARLIER_PRODUCT_MIGRATIONS,
        )
        .await?
        || manager.has_table(EARLIER_FILE_TABLE).await?
        || (manager
            .has_table(LibraryMigrator::migration_table_name().to_string())
            .await?
            && !manager.has_table(TENANT_TABLE).await?)
    {
        if transaction.get_database_backend() == DbBackend::Postgres {
            let database: String = transaction
                .query_one(Query::select().expr(Func::cust(Alias::new("current_database"))))
                .await?
                .context("Postgres did not return its current database")?
                .try_get_by_index(0)?;
            anyhow::bail!(
                "Postgres database {database} was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts."
            );
        }
        anyhow::bail!(
            "Data directory {} was written by an earlier release. Delete it and restart with an empty data directory; the users file recreates the accounts.",
            directory.display()
        );
    }
    Ok(())
}

async fn has_earlier_schema_migration(
    transaction: &DatabaseTransaction,
    history: DynIden,
    migrations: &[&str],
) -> Result<bool> {
    if !SchemaManager::new(transaction)
        .has_table(history.to_string())
        .await?
    {
        return Ok(false);
    }
    Ok(transaction
        .query_one(
            Query::select()
                .column(seaql_migrations::Column::Version)
                .from(history)
                .and_where(
                    Expr::col(seaql_migrations::Column::Version).is_in(migrations.iter().copied()),
                )
                .limit(1),
        )
        .await?
        .is_some())
}

async fn serve_until_shutdown(
    listener: TcpListener,
    state: ServerState,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    let (stop, stopped) = watch::channel(false);
    let (stop_workers, workers_stopped) = watch::channel(false);
    let mut workers = start_workers(&state, workers_stopped);
    let server = serve(listener, router(state.clone())?, stopped);
    tokio::pin!(server);
    tracing::info!("lorebayd ready");
    tokio::select! {
        biased;
        () = shutdown => {},
        result = &mut server => return result,
    }
    let _ = stop_workers.send(true);
    state.ready.store(false, Ordering::Release);
    tracing::info!("shutdown begun; readiness disabled");
    let drain = async {
        let drain_server = async {
            tokio::select! {
                result = &mut server => return result,
                () = sleep(READINESS_PROPAGATION) => {},
            }
            let _ = stop.send(true);
            server.await
        };
        let (result, ()) = tokio::join!(drain_server, finish_workers(&mut workers));
        result
    };
    match timeout(SHUTDOWN_TIMEOUT, drain).await {
        Ok(result) => result?,
        Err(_) => {
            tracing::warn!("shutdown deadline reached; closing remaining connections and workers");
            workers.abort_all();
            finish_workers(&mut workers).await;
        }
    }
    tracing::info!("lorebayd stopped");
    Ok(())
}

fn start_workers(state: &ServerState, stopped: watch::Receiver<bool>) -> JoinSet<()> {
    let config = &state.identity.config;
    let mut workers = JoinSet::new();
    workers.spawn(worker::remove_expired_credentials(
        state.database.clone(),
        Duration::from_secs(config.credential_cleanup_interval_seconds),
        Duration::from_secs(config.unused_client_lifetime_seconds),
        stopped.clone(),
    ));
    let interval = Duration::from_secs(config.file_cleanup_interval_seconds);
    workers.spawn(worker::remove_abandoned_agent_files(
        state.library.clone(),
        interval,
        stopped.clone(),
    ));
    workers.spawn(worker::remove_orphaned_files(
        state.library.clone(),
        interval,
        stopped.clone(),
    ));
    workers.spawn(worker::remove_local_leftovers(
        state.storage.clone(),
        interval,
        Duration::from_secs(config.orphaned_file_lifetime_seconds),
        stopped,
    ));
    workers
}

async fn finish_workers(workers: &mut JoinSet<()>) {
    while let Some(result) = workers.join_next().await {
        if let Err(error) = result
            && !error.is_cancelled()
        {
            tracing::error!(%error, "background job task failed");
        }
    }
}

fn router(state: ServerState) -> Result<Router> {
    let oauth = oauth::router(state.oauth.clone());
    let mcp = lorebay_lib_mcp::router_with_display_name(state.library.clone(), "Lorebay")?;
    Ok(Router::new()
        .route(HEALTH_PATH, get(health))
        .route(READINESS_PATH, get(readiness))
        .nest(API_PREFIX, api::router())
        .merge(files::router())
        .with_state(state)
        .merge(oauth)
        .merge(mcp)
        .fallback(api::not_found)
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed }))
}

async fn health() -> Envelope<&'static str> {
    Envelope::builder().data("ok").build()
}

async fn readiness(State(state): State<ServerState>) -> Response {
    if state.ready.load(Ordering::Acquire) {
        health().await.into_response()
    } else {
        ApiError::Unavailable.into_response()
    }
}

async fn serve(
    listener: TcpListener,
    router: Router,
    mut stopped: watch::Receiver<bool>,
) -> Result<()> {
    let mut connections = JoinSet::new();
    tracing::info!(listen_address = %listener.local_addr()?, "lorebayd listening");
    loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::error!(%error, "HTTP connection task failed");
                }
            },
            result = listener.accept() => {
                match result {
                    Ok((stream, peer)) => {
                        let connection_router = router.clone().layer(Extension(peer));
                        connections.spawn(serve_connection(stream, connection_router, stopped.clone()));
                    },
                    Err(error) => {
                        tracing::error!(%error, "could not accept HTTP connection");
                        sleep(ACCEPT_RETRY_DELAY).await;
                    },
                }
            },
        }
    }
    drop(listener);
    while let Some(result) = connections.join_next().await {
        if let Err(error) = result {
            tracing::error!(%error, "HTTP connection task failed during shutdown");
        }
    }
    Ok(())
}

async fn serve_connection(stream: TcpStream, router: Router, mut stopped: watch::Receiver<bool>) {
    let connection = http1::Builder::new()
        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(router));
    tokio::pin!(connection);
    let result = tokio::select! {
        result = &mut connection => result,
        _ = stopped.changed() => {
            connection.as_mut().graceful_shutdown();
            connection.await
        },
    };
    if result.is_err() {
        tracing::debug!("HTTP connection closed before completing its exchange");
    }
}
