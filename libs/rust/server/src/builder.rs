use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Router;
use lorebay_auth::{
    AccountStore, BotCheck, SignInMethod, SignUpPolicy, TokenVerifier, default_account_store,
    default_bot_check, default_sign_in_methods, default_sign_up_policy, default_token_verifier,
};
use lorebay_core::{ChangeConsumer, Entitlements, default_entitlements};
use lorebay_http::{RateLimitStore, default_rate_limit_store};
use lorebay_jobs::{Job, JobLeases, default_job_leases};
use lorebay_live::{LiveBus, default_live_bus};
use lorebay_mcp::McpTool;
use lorebay_notifications::{NotificationType, Notifier, default_notifier};
use lorebay_renderer::{PreviewRenderer, default_preview_renderer};
use lorebay_storage::{BlobStore, KeyProvider, default_blob_store, default_key_provider};
use lorebay_types::{Clock, SystemClock};
use lorebay_types::{Parts, Surface};
use sea_orm_migration::MigrationTrait;
use tokio::net::TcpListener;

use crate::consumers::oss_consumers;
use crate::jobs::oss_jobs;
use crate::router::router;
use crate::{
    AppState, HostRoute, OrgDirectory, ReleaseGates, ServerConfig, default_org_directory,
    default_release_gates,
};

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

    /// Returns the router that serves every OSS crate's routes and the host's public routes.
    pub fn build(mut self) -> Router {
        self.parts
            .insert([oss_consumers(&self.config), self.consumers].concat());
        self.parts
            .insert([oss_jobs(&self.config), self.jobs].concat());
        self.parts.insert(self.mcp_tools);
        self.parts.insert(self.notification_types);
        self.parts.insert(self.surfaces);
        // TODO(#341): insert the database connection.
        // TODO(#347): insert the surface bases.
        router(AppState::new(&self.parts), self.routes)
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

    /// Serves the built router on the public listener until the listener fails.
    pub async fn run(self) -> Result<()> {
        let bind = self.config.server.bind;
        let listener = TcpListener::bind(bind)
            .await
            .with_context(|| format!("cannot bind the public listener to {bind}"))?;
        axum::serve(listener, self.build())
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
}

fn insert_sections(parts: &mut Parts, config: &ServerConfig) {
    parts.insert(config.audit.clone());
    parts.insert(config.auth.clone());
    parts.insert(config.core.clone());
    parts.insert(config.http.clone());
    parts.insert(config.jobs.clone());
    parts.insert(config.live.clone());
    parts.insert(config.notifications.clone());
    parts.insert(config.renderer.clone());
    parts.insert(config.server.clone());
    parts.insert(config.storage.clone());
}
