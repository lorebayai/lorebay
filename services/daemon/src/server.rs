use std::fmt;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::Router;
use axum::extract::{FromRef, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use lorebay_auth::{
    AuthState, ConsentPages, FileUserStore, Identity, MCP_SURFACE, UserStore, WEB_API_SURFACE,
    caller_resolver, sync_people,
};
use lorebay_core::{CallerResolver, LibraryState};
use lorebay_core_migration::Migrator as LibraryMigrator;
use lorebay_daemon_migration::Migrator as ProductMigrator;
use lorebay_database::DATABASE_FILE;
use lorebay_http::{Envelope, MemoryRateLimitStore, RateLimitStore, serve};
use lorebay_server::local_files::LocalDirectory;
use lorebay_server::{create_data_directory, library_settings, library_state};
use lorebay_types::public_url::PublicUrl;
use lorebay_types::{Clock, Parts, SystemClock};
use lorebay_web_api::{LocalFiles, WebApiState, files};
use sea_orm::sea_query::{Alias, DynIden, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend};
use sea_orm_migration::{MigratorTrait, SchemaManager, seaql_migrations};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;

use crate::domain::initialize_tenant;
use crate::pages::EmbeddedConsentPages;
use crate::{Config, fallback, worker};

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ServerState {
    pub database: DatabaseConnection,
    pub storage: Arc<LocalDirectory>,
    auth: AuthState,
    caller: Arc<dyn CallerResolver>,
    config: Config,
    pub library: LibraryState,
    ready: Arc<AtomicBool>,
}

/// Applies pending database migrations before serving; the caller owns binding and shutdown signals.
pub async fn run(
    config: Config,
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    config.validate()?;
    create_data_directory(&config.data_directory).with_context(|| {
        format!(
            "could not create data_directory {}",
            config.data_directory.display()
        )
    })?;
    let database = open_database(&config).await?;
    let result = async {
        let users_path = config
            .users_file
            .as_deref()
            .context("users_file path is required")?;
        let users: Arc<dyn UserStore> = Arc::new(FileUserStore::load(users_path).await?);
        let server_config = config.server_config();
        let rate_limits: Arc<dyn RateLimitStore> = Arc::new(MemoryRateLimitStore::default());
        let identity = Arc::new(Identity::new(
            &server_config.auth,
            &server_config.public_url,
            &config.data_directory,
            users.clone(),
            rate_limits.clone(),
        )?);
        let mut parts = Parts::default();
        parts.insert(database.clone());
        parts.insert(identity);
        parts.insert(rate_limits);
        parts.insert(server_config.auth.clone());
        parts.insert(PublicUrl(server_config.public_url.clone()));
        parts.insert::<Arc<dyn Clock>>(Arc::new(SystemClock));
        parts.insert::<Arc<dyn ConsentPages>>(Arc::new(EmbeddedConsentPages));
        let settings = library_settings(&server_config, MCP_SERVER_NAME);
        let storage =
            Arc::new(LocalDirectory::open(&server_config, settings.upload_size_limit).await?);
        let library = library_state(
            settings,
            &database,
            caller_resolver(&parts, MCP_SURFACE)?,
            storage.clone(),
        )?;
        parts.insert(library.clone());
        let auth = lorebay_auth::state(&parts)?;
        let caller = caller_resolver(&parts, WEB_API_SURFACE)?;
        sync_accounts(&auth, users.as_ref(), &config.tenant_slug).await?;
        let state = ServerState::builder()
            .library(library)
            .storage(storage)
            .auth(auth)
            .caller(caller)
            .config(config)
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
const MCP_SERVER_NAME: &str = "lorebayd";
const HEALTH_PATH: &str = "/healthz";
const READINESS_PATH: &str = "/readyz";
const API_PREFIX: &str = "/api/v1";
const EARLIER_LIBRARY_MIGRATIONS: &[&str] = &["m20261118_000001_create_space_tables"];
const EARLIER_PRODUCT_MIGRATIONS: &[&str] = &[
    "m20261116_000001_create_tables",
    "m20261118_000001_create_product_tables",
];
const EARLIER_FILE_TABLE: &str = "space_artifact";
const TENANT_TABLE: &str = "space_tenant";

impl fmt::Debug for ServerState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerState")
            .finish_non_exhaustive()
    }
}

impl WebApiState for ServerState {
    fn library(&self) -> &LibraryState {
        &self.library
    }

    fn caller_resolver(&self) -> &dyn CallerResolver {
        self.caller.as_ref()
    }

    fn local_files(&self) -> &dyn LocalFiles {
        self.storage.as_ref()
    }
}

impl FromRef<ServerState> for AuthState {
    fn from_ref(state: &ServerState) -> Self {
        state.auth.clone()
    }
}

async fn sync_accounts(state: &AuthState, users: &dyn UserStore, slug: &str) -> Result<()> {
    sync_people(state, users, async |creator| {
        initialize_tenant(&state.library, &state.database, slug, creator).await
    })
    .await
}

async fn open_database(config: &Config) -> Result<DatabaseConnection> {
    let database =
        lorebay_database::open_database(config.database_url.as_deref(), &config.data_directory)
            .await?;
    if let Err(error) = migrate_database(&database, &config.data_directory).await {
        database.close().await.with_context(|| {
            format!("could not close database after startup failure: {error:#}")
        })?;
        return Err(error);
    }
    Ok(database)
}

async fn migrate_database(database: &DatabaseConnection, directory: &Path) -> Result<()> {
    lorebay_database::migrate_database(database, async |transaction| {
        reject_earlier_data_directory(transaction, directory).await?;
        ProductMigrator::up_in_transaction(transaction)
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
    })
    .await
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
    let router = router(state.clone())?;
    let server = async move {
        tracing::info!(listen_address = %listener.local_addr()?, "lorebayd listening");
        serve(listener, router, stopped).await
    };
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
    let config = &state.config;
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
    let mcp = lorebay_mcp::router_with_display_name(state.library.clone(), "Lorebay")?;
    Ok(Router::new()
        .route(HEALTH_PATH, get(health))
        .route(READINESS_PATH, get(readiness))
        .nest(
            API_PREFIX,
            lorebay_web_api::routes().merge(lorebay_auth::routes()),
        )
        .merge(lorebay_auth::oauth_routes())
        .merge(files::routes())
        .with_state(state)
        .merge(mcp)
        .fallback(fallback::not_found)
        .method_not_allowed_fallback(fallback::method_not_allowed))
}

async fn health() -> Envelope<&'static str> {
    Envelope::builder().data("ok").build()
}

async fn readiness(State(state): State<ServerState>) -> Response {
    if state.ready.load(Ordering::Acquire) {
        health().await.into_response()
    } else {
        fallback::unavailable().into_response()
    }
}
