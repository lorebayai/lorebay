use std::mem::take;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use lorebay_auth::{
    AccountStore, BotCheck, ConsentPages, FileUserStore, Identity, MCP_SURFACE, SignInMethod,
    SignUpPolicy, TokenVerifier, UserStore, caller_resolver, default_account_store,
    default_bot_check, default_consent_pages, default_sign_in_methods, default_sign_up_policy,
    default_token_verifier,
};
use lorebay_core::{ChangeConsumer, Entitlements, default_entitlements};
use lorebay_http::{RateLimitStore, default_rate_limit_store};
use lorebay_jobs::{Job, JobLeases, default_job_leases};
use lorebay_live::{LiveBus, default_live_bus};
use lorebay_mcp::McpTool;
use lorebay_notifications::{NotificationType, Notifier, default_notifier};
use lorebay_renderer::{PreviewRenderer, default_preview_renderer};
use lorebay_storage::{BlobStore, KeyProvider, default_blob_store, default_key_provider};
use lorebay_types::public_url::PublicUrl;
use lorebay_types::{Clock, Parts, Surface, SystemClock};
use sea_orm::DatabaseConnection;
use sea_orm_migration::MigrationTrait;
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::consumers::oss_consumers;
use crate::jobs::oss_jobs;
use crate::local_files::LocalDirectory;
use crate::router::router;
use crate::{
    AppState, HostRoute, OrgDirectory, ReleaseGates, ServerConfig, default_org_directory,
    default_release_gates,
};
use crate::{create_data_directory, library_settings, library_state};

/// Where every host builds its server.
pub struct Server;

/// Holds one adapter per port, each its crate's default until set, and the host's registries.
pub struct ServerBuilder {
    config: ServerConfig,
    parts: Parts,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    jobs: Vec<Arc<dyn Job>>,
    mcp_tools: Vec<McpTool>,
    // TODO(#341): run the OSS migrations, then these, under one lock.
    migrations: Vec<Box<dyn MigrationTrait>>,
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
            migrations: Vec::new(),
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

    /// Creates the data directory and opens the database and local stores before constructing the router.
    pub async fn build(mut self) -> Result<Router> {
        self.parts
            .insert([oss_consumers(&self.config), take(&mut self.consumers)].concat());
        self.parts
            .insert([oss_jobs(&self.config), take(&mut self.jobs)].concat());
        self.parts.insert(take(&mut self.mcp_tools));
        self.parts.insert(take(&mut self.notification_types));
        self.parts.insert(self.surfaces);
        // TODO(#347): insert the surface bases.
        let state = self.open_parts().await?;
        Ok(router(state, self.routes))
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

    /// Adds the host's own MCP tools to Core's.
    pub fn mcp_tools(mut self, mcp_tools: Vec<McpTool>) -> Self {
        self.mcp_tools = mcp_tools;
        self
    }

    /// Sets the host's own migrations, which run after every OSS migration.
    pub fn migrations(mut self, migrations: Vec<Box<dyn MigrationTrait>>) -> Self {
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

    /// Serves on `server.bind` until the process stops; returns only on bind or build errors.
    pub async fn run(self) -> Result<()> {
        let bind = self.config.server.bind;
        let listener = TcpListener::bind(bind)
            .await
            .with_context(|| format!("cannot bind the public listener to {bind}"))?;
        // Dropping the sender would stop `serve` immediately.
        let (_shutdown, stopped) = watch::channel(false);
        lorebay_http::serve(listener, self.build().await?, stopped)
            .await
            .context("the public listener stopped")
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

    async fn open_parts(&mut self) -> Result<AppState> {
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
            self.open_library(&database).await?;
            AppState::new(&self.parts)
        }
        .await;
        match result {
            Ok(state) => Ok(state),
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
        let settings = library_settings(&self.config, DEFAULT_MCP_SERVER_NAME);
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
