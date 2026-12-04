use std::future::Future;
use std::mem::take;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Error, Result};
use axum::Router;
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountStore, AuthState, BotCheck, ConsentPages, FileUserStore, Identity, MCP_SURFACE,
    SignInMethod, SignUpPolicy, TokenVerifier, UserStore, caller_resolver, default_account_store,
    default_bot_check, default_consent_pages, default_sign_in_methods, default_sign_up_policy,
    default_token_verifier, sync_people,
};
use lorebay_core::{ChangeConsumer, Entitlements, default_entitlements};
use lorebay_database::{DATABASE_FILE, HostMigrations, migrate};
use lorebay_http::{RateLimitStore, default_rate_limit_store, serve};
use lorebay_jobs::{Job, JobLeases, default_job_leases};
use lorebay_live::{LiveBus, default_live_bus};
use lorebay_mcp::McpTool;
use lorebay_notifications::{NotificationType, Notifier, default_notifier};
use lorebay_renderer::{PreviewRenderer, default_preview_renderer};
use lorebay_storage::{BlobStore, KeyProvider, default_blob_store, default_key_provider};
use lorebay_types::{Clock, Parts, PublicUrl, Surface, SystemClock};
use sea_orm::DatabaseConnection;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::bootstrap::initialize_tenant;
use crate::consumers::oss_consumers;
use crate::data_directory::create_data_directory;
use crate::jobs::oss_jobs;
use crate::library::{library_settings, library_state};
use crate::router::router;
use crate::{
    AppState, HostRoute, LocalDirectory, MigrationRefusal, OrgDirectory, OssMigrator, ReleaseGates,
    ServerConfig, default_org_directory, default_release_gates, fallback, health,
};

// TODO(#347): replace host worker loops with registered jobs.
/// Starts one host loop from the opened parts; it returns once `stopped` turns true.
pub type WorkerStart =
    Box<dyn FnOnce(&Parts, watch::Receiver<bool>) -> Result<BoxFuture<'static, ()>> + Send>;

/// Where every host builds its server.
pub struct Server;

/// Holds one adapter per port, each its crate's default until set, and the host's registries.
pub struct ServerBuilder {
    config: ServerConfig,
    parts: Parts,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    jobs: Vec<Arc<dyn Job>>,
    mcp_tools: Vec<McpTool>,
    mcp_server_name: String,
    workers: Vec<WorkerStart>,
    migrations: HostMigrations,
    notification_types: Vec<NotificationType>,
    routes: Vec<HostRoute>,
    surfaces: &'static [Surface],
}

impl Server {
    pub fn builder(config: ServerConfig) -> ServerBuilder {
        let mut parts = Parts::default();
        parts.insert(default_account_store(&config.auth));
        parts.insert(default_blob_store(&config.storage));
        parts.insert(default_bot_check(&config.auth));
        parts.insert(default_entitlements(&config.core));
        parts.insert(default_job_leases(&config.jobs));
        parts.insert(default_key_provider(&config.storage));
        parts.insert(default_live_bus(&config.live));
        parts.insert(default_notifier(&config.notifications));
        parts.insert(default_org_directory(&config.server));
        parts.insert(default_preview_renderer(&config.renderer));
        parts.insert(default_rate_limit_store(&config.http));
        parts.insert(default_release_gates(&config.server));
        parts.insert(default_sign_in_methods(&config.auth));
        parts.insert(default_sign_up_policy(&config.auth));
        parts.insert(default_token_verifier(&config.auth));
        parts.insert::<Arc<dyn Clock>>(Arc::new(SystemClock));
        insert_sections(&mut parts, &config);
        ServerBuilder {
            config,
            parts,
            consumers: Vec::new(),
            jobs: Vec::new(),
            mcp_tools: Vec::new(),
            mcp_server_name: DEFAULT_MCP_SERVER_NAME.to_owned(),
            workers: Vec::new(),
            migrations: HostMigrations::default(),
            notification_types: Vec::new(),
            routes: Vec::new(),
            surfaces: &[],
        }
    }
}

impl ServerBuilder {
    pub fn account_store(mut self, account_store: Arc<dyn AccountStore>) -> Self {
        self.parts.insert(account_store);
        self
    }

    pub fn blob_store(mut self, blob_store: Arc<dyn BlobStore>) -> Self {
        self.parts.insert(blob_store);
        self
    }

    pub fn bot_check(mut self, bot_check: Arc<dyn BotCheck>) -> Self {
        self.parts.insert(bot_check);
        self
    }

    /// Creates the data directory, opens stores and builds routes;
    /// starts no workers and leaves the database open.
    /// With a users file configured, also bootstraps or renames the tenant
    /// and synchronizes people, removing absent people's credentials and
    /// memberships.
    pub async fn build(mut self) -> Result<Router> {
        let (router, _, _) = self.assemble().await?;
        Ok(router)
    }

    // TODO(#353): remove this hook when the shared web host serves consent.
    /// Replaces the default 501 page responses with the host's complete responses.
    pub fn consent_pages(mut self, pages: Arc<dyn ConsentPages>) -> Self {
        self.parts.insert(pages);
        self
    }

    pub fn entitlements(mut self, entitlements: Arc<dyn Entitlements>) -> Self {
        self.parts.insert(entitlements);
        self
    }

    pub fn job_leases(mut self, job_leases: Arc<dyn JobLeases>) -> Self {
        self.parts.insert(job_leases);
        self
    }

    /// Adds the host's own jobs to the OSS crates' jobs.
    pub fn jobs(mut self, jobs: Vec<Arc<dyn Job>>) -> Self {
        self.jobs = jobs;
        self
    }

    pub fn key_provider(mut self, key_provider: Arc<dyn KeyProvider>) -> Self {
        self.parts.insert(key_provider);
        self
    }

    pub fn live_bus(mut self, live_bus: Arc<dyn LiveBus>) -> Self {
        self.parts.insert(live_bus);
        self
    }

    /// Names the server in MCP's serverInfo; Lorebay unless set.
    pub fn mcp_server_name(mut self, name: impl Into<String>) -> Self {
        self.mcp_server_name = name.into();
        self
    }

    /// Adds the host's own MCP tools to Core's.
    pub fn mcp_tools(mut self, mcp_tools: Vec<McpTool>) -> Self {
        self.mcp_tools = mcp_tools;
        self
    }

    /// Sets the host's own migrations, which run after every OSS migration.
    pub fn migrations(mut self, migrations: HostMigrations) -> Self {
        self.migrations = migrations;
        self
    }

    /// Adds the host's own notification types to the OSS crates' types.
    pub fn notification_types(mut self, notification_types: Vec<NotificationType>) -> Self {
        self.notification_types = notification_types;
        self
    }

    pub fn notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.parts.insert(notifier);
        self
    }

    /// Adds the host's own change consumers to the OSS crates' consumers.
    pub fn on_change(mut self, consumers: Vec<Arc<dyn ChangeConsumer>>) -> Self {
        self.consumers = consumers;
        self
    }

    pub fn org_directory(mut self, org_directory: Arc<dyn OrgDirectory>) -> Self {
        self.parts.insert(org_directory);
        self
    }

    pub fn preview_renderer(mut self, preview_renderer: Arc<dyn PreviewRenderer>) -> Self {
        self.parts.insert(preview_renderer);
        self
    }

    pub fn rate_limit_store(mut self, rate_limit_store: Arc<dyn RateLimitStore>) -> Self {
        self.parts.insert(rate_limit_store);
        self
    }

    /// Sets the host's own surfaces, gated beside Core's.
    pub fn release(mut self, surfaces: &'static [Surface]) -> Self {
        self.surfaces = surfaces;
        self
    }

    pub fn release_gates(mut self, release_gates: Arc<dyn ReleaseGates>) -> Self {
        self.parts.insert(release_gates);
        self
    }

    /// Adds the host's own routes beside the OSS crates' routes.
    pub fn routes(mut self, routes: Vec<HostRoute>) -> Self {
        self.routes = routes;
        self
    }

    /// Serves on `server.bind` until SIGINT or SIGTERM, then drains and closes the database.
    pub async fn run(self) -> Result<()> {
        let bind = self.config.server.bind;
        let listener = TcpListener::bind(bind)
            .await
            .with_context(|| format!("cannot bind the public listener to {bind}"))?;
        let mut interrupt = signal(SignalKind::interrupt()).context("cannot watch SIGINT")?;
        let mut terminate = signal(SignalKind::terminate()).context("cannot watch SIGTERM")?;
        self.serve(listener, async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
        })
        .await
    }

    /// Builds, starts workers and serves until shutdown, then drains for at most
    /// ten seconds before closing the database.
    pub async fn serve(
        mut self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()> + Send,
    ) -> Result<()> {
        let (router, ready, database) = self.assemble().await?;
        let result = async {
            let (stop_workers, workers_stopped) = watch::channel(false);
            let pending = self
                .workers
                .into_iter()
                .map(|start| start(&self.parts, workers_stopped.clone()))
                .collect::<Result<Vec<_>>>()?;
            let mut workers = JoinSet::new();
            for worker in pending {
                workers.spawn(worker);
            }
            serve_until_shutdown(
                listener,
                router,
                (ready, stop_workers),
                &mut workers,
                shutdown,
            )
            .await
        }
        .await;
        let closed = database.close().await.context("could not close database");
        match (result, closed) {
            (Err(error), Err(close)) => Err(error.context(format!("{close:#}"))),
            (Err(error), Ok(())) => Err(error),
            (Ok(()), closed) => closed,
        }
    }

    pub fn sign_in_methods(mut self, sign_in_methods: Vec<Arc<dyn SignInMethod>>) -> Self {
        self.parts.insert(sign_in_methods);
        self
    }

    pub fn sign_up_policy(mut self, sign_up_policy: Arc<dyn SignUpPolicy>) -> Self {
        self.parts.insert(sign_up_policy);
        self
    }

    pub fn token_verifier(mut self, token_verifier: Arc<dyn TokenVerifier>) -> Self {
        self.parts.insert(token_verifier);
        self
    }

    // TODO(#347): replace host worker loops with registered jobs.
    /// Registers host loops started by `serve` and `run` and stopped during
    /// shutdown.
    pub fn workers(mut self, workers: Vec<WorkerStart>) -> Self {
        self.workers = workers;
        self
    }

    async fn assemble(&mut self) -> Result<(Router, Arc<AtomicBool>, DatabaseConnection)> {
        self.parts
            .insert([oss_consumers(&self.config), take(&mut self.consumers)].concat());
        self.parts
            .insert([oss_jobs(&self.config), take(&mut self.jobs)].concat());
        self.parts.insert(take(&mut self.mcp_tools));
        self.parts.insert(take(&mut self.notification_types));
        self.parts.insert(self.surfaces);
        // TODO(#347): insert the surface bases.
        let (state, database) = self.open_parts().await?;
        let ready = Arc::new(AtomicBool::new(true));
        let router = router(state, take(&mut self.routes))
            .merge(health::routes(ready.clone()))
            .fallback(fallback::not_found)
            .method_not_allowed_fallback(fallback::method_not_allowed);
        Ok((router, ready, database))
    }

    async fn open_parts(&mut self) -> Result<(AppState, DatabaseConnection)> {
        create_data_directory(&self.config.data_directory).with_context(|| {
            format!(
                "could not create data_directory {}",
                self.config.data_directory.display()
            )
        })?;
        let database = lorebay_database::open_database(
            self.config.database_url.as_deref(),
            &self.config.data_directory,
        )
        .await?;
        self.parts.insert(database.clone());
        let result = async {
            migrate(&database, OssMigrator, take(&mut self.migrations))
                .await
                .map_err(|error| migration_failure(&self.config, error))?;
            self.open_library(&database).await?;
            let state = AppState::new(&self.parts)?;
            if self.config.users_file.is_some() {
                let auth = AuthState::from_ref(&state);
                let users = self
                    .parts
                    .get::<Arc<dyn UserStore>>()
                    .context("missing UserStore")?;
                sync_people(&auth, users.as_ref(), async |creator| {
                    initialize_tenant(&auth.library, &database, &self.config.tenant_slug, creator)
                        .await
                })
                .await?;
            }
            Ok(state)
        }
        .await;
        match result {
            Ok(state) => Ok((state, database)),
            Err(error) => {
                database.close().await.with_context(|| {
                    format!("could not close database after startup failure: {error:#}")
                })?;
                Err(error)
            }
        }
    }

    async fn open_library(&mut self, database: &DatabaseConnection) -> Result<()> {
        let users: Arc<dyn UserStore> = if let Some(path) = &self.config.users_file {
            Arc::new(FileUserStore::load(path).await?)
        } else {
            Arc::new(EmptyUsers)
        };
        let rate_limits = self
            .parts
            .get::<Arc<dyn RateLimitStore>>()
            .context("missing RateLimitStore")?;
        let identity = Arc::new(Identity::new(
            &self.config.auth,
            &self.config.public_url,
            &self.config.data_directory,
            users.clone(),
            rate_limits,
        )?);
        self.parts.insert(users);
        self.parts.insert(identity);
        if self.parts.get::<Arc<dyn ConsentPages>>().is_none() {
            self.parts.insert(default_consent_pages());
        }
        let settings = library_settings(&self.config, &self.mcp_server_name);
        let storage = Arc::new(
            LocalDirectory::open(&self.config, settings.upload_size_limit)
                .await
                .with_context(|| {
                    format!(
                        "could not open the local file store in {}",
                        self.config.data_directory.display()
                    )
                })?,
        );
        let library = library_state(
            settings,
            database,
            caller_resolver(&self.parts, MCP_SURFACE)?,
            storage.clone(),
        )?;
        self.parts.insert(storage);
        self.parts.insert(library);
        Ok(())
    }
}

fn insert_sections(parts: &mut Parts, config: &ServerConfig) {
    parts.insert(config.audit.clone());
    parts.insert(config.auth.clone());
    parts.insert(PublicUrl(config.public_url.clone()));
    parts.insert(config.core.clone());
    parts.insert(config.http.clone());
    parts.insert(config.jobs.clone());
    parts.insert(config.live.clone());
    parts.insert(config.notifications.clone());
    parts.insert(config.renderer.clone());
    parts.insert(config.server.clone());
    parts.insert(config.storage.clone());
}

#[derive(Debug)]
struct EmptyUsers;

impl UserStore for EmptyUsers {
    fn usernames(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn verify(&self, _username: &str, _password: &str) -> Result<bool> {
        Ok(false)
    }
}

const DEFAULT_MCP_SERVER_NAME: &str = "Lorebay";

async fn serve_until_shutdown(
    listener: TcpListener,
    router: Router,
    control: (Arc<AtomicBool>, watch::Sender<bool>),
    workers: &mut JoinSet<()>,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    let (ready, stop_workers) = control;
    let (stop, stopped) = watch::channel(false);
    let server = async move {
        tracing::info!(listen_address = %listener.local_addr()?, "listening");
        serve(listener, router, stopped).await
    };
    tokio::pin!(server);
    tracing::info!("ready");
    tokio::select! {
        biased;
        () = shutdown => {},
        result = &mut server => return result,
    }
    let _ = stop_workers.send(true);
    ready.store(false, Ordering::Release);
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
        let (result, ()) = tokio::join!(drain_server, finish_workers(workers));
        result
    };
    match timeout(SHUTDOWN_TIMEOUT, drain).await {
        Ok(result) => result?,
        Err(_) => {
            tracing::warn!("shutdown deadline reached; closing remaining connections and workers");
            workers.abort_all();
            finish_workers(workers).await;
        }
    }
    tracing::info!("stopped");
    Ok(())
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

fn migration_failure(config: &ServerConfig, error: Error) -> Error {
    if error.downcast_ref::<MigrationRefusal>().is_some() {
        return error;
    }
    error.context(if config.database_url.is_some() {
        "could not migrate database selected by database_url".to_owned()
    } else {
        format!(
            "could not migrate database {}",
            config.data_directory.join(DATABASE_FILE).display()
        )
    })
}

/// Readiness remains observable for one second before connections stop being accepted.
const READINESS_PROPAGATION: Duration = Duration::from_secs(1);
/// Total shutdown budget, including readiness propagation, measured from the signal.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);
