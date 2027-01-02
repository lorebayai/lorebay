use lorebay_renderer::PreviewRenderer;
use std::env;
use std::future::{Future, ready};
use std::io::{self, Write};
use std::mem::take;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Error, Result, anyhow};
use axum::Router;
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountStore, AllowlistChange, AllowlistError, AuthState, ConfirmLinkEmail, DatabaseAccounts,
    Identity, OrgTenant, PeopleSource, SetupLinkUsedCallback, SignInMethod, SignUpPolicy,
    UsersFileAccountMap, UsersFileAccounts, account_purge_functions, change_allowlist_in,
    default_account_store, default_bot_check, default_sign_in_methods, default_sign_up_policy,
    rotate_signing_key, space_purge_functions, token_verifier,
};
use lorebay_config::{Checks, SectionsError};
use lorebay_core::{
    AllowAll, AuditLog, CallerPolicy, ChangeConsumer, ConsumerLagJob, DecisionPages, Entitlements,
    EventLog, EventWake, EventWakeJob, FileStreams, HostRequestKind, INBOX_SURFACE,
    LibrarySettings, LibraryState, LiveBus, RequestKinds, SHORT_LINKS_SURFACE, STEP_UP_SURFACE,
    ServerWordPlace, ServerWords, TenantSlug, WidgetKindEntry, WidgetKinds,
    comment_purge_functions, default_entitlements, export_location_owners, export_purge_functions,
    file_location_owners, file_purge_functions, home_purge_functions, log_jobs,
    moment_fact_purge_functions, personal_context_purge_function, pin_purge_functions,
    record_deletion_purge_functions, register_positions, render_job_location_owners,
    render_job_purge_functions, space_layout_purge_functions, view_choice_purge_functions,
};
use lorebay_database::{Backend, Database, DatabaseOptions, HostMigrations, MigrateError, migrate};
use lorebay_http::{
    DatabaseRateLimitStore, HttpSettings, MemoryRateLimitStore, ProblemSettings, RateLimitStore,
    default_rate_limit_store,
};
use lorebay_jobs::{
    InProcessLeases, Job, JobLeases, JobLimits, JobRunner, LeaseBackend, PostgresLeases,
    ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_live::{Hub, LiveBusBackend, LiveOutboxJob, default_live_bus};
use lorebay_mcp::McpTool;
use lorebay_messages::{Catalogs, HostCatalogs, Value, message};
use lorebay_notifications::{
    EmailClass, EmailSettings, NotificationType, Notifier, RecipientDirectory, TypeRegistry,
    UnsubscribeKeys, confirm_link_type, core_types, default_notifier, notification_instances,
};
use lorebay_problem::{ErrorCode, ExitCodes};
use lorebay_renderer::default_preview_renderer;
use lorebay_storage::{
    BlobStore, BlobStoreKind, DeletionLate, ErasureRegistry, KeyProvider, LocalKeyFile,
    PurgeFunction, Root, ScopeKeys, Settings as StorageSettings, StorageError, check_restore,
    default_blob_store, purge_functions, reapply_journal,
};
use lorebay_telemetry::LogFormat;
use lorebay_types::{Bases, Clock, HashKey, Parts, Released, Surface, SystemClock};
use sea_orm::{DatabaseConnection, DbBackend};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::{EnvFilter, fmt, registry};
use utoipa::openapi::OpenApi;
use uuid::Uuid;

use crate::FeedToolLimits;
use crate::account_mail::ServerAccountMail;
use crate::agent_tools;
use crate::bases::resolve as resolve_bases;
use crate::capacity::ServerLimits;
use crate::config::parse_docs_url;
use crate::confirm_link::ServerConfirmLinkReader;
use crate::consumers::{NotificationHandlerVersion, notification_consumers, oss_consumers};
use crate::data_directory::create_data_directory;
use crate::history::RestoreMarkEvery;
use crate::jobs::{notification_jobs, oss_jobs};
use crate::library::{library_settings, library_state};
use crate::listeners::BoundAddresses;
use crate::notification_directory::ServerNotificationDirectory;
use crate::openapi;
use crate::operator::{
    self, ActDecideCommand, CloseCommand, CloseDeps, ExportCommand, ExportDeps, FinishDeps,
    MessageCommand, MessageDeps, OperatorHooks, OperatorLimits, PreparedMessage,
};
use crate::preview_grants::{PreviewGrantKeys, preview_grant_purge_functions};
use crate::refusals::{
    check_catalogs, check_problem_codes, check_public_routes, check_request_kinds, check_routes,
    check_server_jobs, check_widget_kinds,
};
use crate::release_gates::released;
use crate::restore::{self, RestoreBlock};
use crate::router::Routers;
use crate::{
    AccountAction, ActAction, AllowlistAction, AppState, EmailAction, HostExtension, HostRoute,
    MessageAction, MigrationRefusal, OrgAction, OrgDirectory, OssMigrator, RecordAction,
    ServerCommand, ServerConfig, ServerError, ServerListeners, catalogs, default_org_directory,
};
use crate::{discovery, email_test, server_setting};
use crate::{messages, server_admins};

/// Where every host builds its server.
pub struct Server;

/// Holds one adapter per port, each its crate's default until set, and the host's registries.
pub struct ServerBuilder {
    config: ServerConfig,
    command: Option<ServerCommand>,
    parts: Parts,
    local_key_file: Option<Arc<LocalKeyFile>>,
    host_catalogs: Option<HostCatalogs>,
    custom_account_store: bool,
    users_file_accounts: Option<Arc<dyn UsersFileAccountMap>>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
    edition: String,
    jobs: Vec<Arc<dyn Job>>,
    initialize: Option<Initializer>,
    library_hook: Option<LibraryHook>,
    accounts_hook: Option<AccountsHook>,
    operator_hooks: OperatorHooks,
    mcp_tools: Vec<McpTool>,
    mcp_server_name: String,
    migrations: HostMigrations,
    notification_handler_version: i32,
    notification_types: Vec<NotificationType>,
    problem_codes: Vec<ErrorCode>,
    request_kinds: Vec<Arc<dyn HostRequestKind>>,
    widget_kinds: Vec<WidgetKindEntry>,
    purge_functions: Vec<Arc<dyn PurgeFunction>>,
    routes: Vec<HostRoute>,
    openapi: Option<OpenApi>,
    surfaces: &'static [Surface],
    serves_pages: bool,
    /// The path and value of each number the configuration sets.
    numbers_set: Vec<(String, String)>,
}

impl Server {
    pub fn builder(mut config: ServerConfig) -> ServerBuilder {
        if config.storage.key_file.is_none() {
            config.storage.key_file = Some(config.data_directory.join("keys"));
        }
        if config.storage.path.is_none() {
            config.storage.path = Some(config.data_directory.join("blobs"));
        }
        let mut parts = Parts::default();
        parts.insert(default_entitlements(AuditLog::from(config.audit)));
        parts.insert(default_org_directory(&config.org));
        parts.insert(default_rate_limit_store());
        parts.insert(default_sign_up_policy(&config.identity));
        parts.insert(default_server_words(&config));
        parts.insert(default_sign_in_methods());
        parts.insert(if config.users_file.is_some() {
            PeopleSource::UsersFile
        } else {
            PeopleSource::Accounts
        });
        parts.insert::<Arc<dyn Clock>>(Arc::new(SystemClock));
        parts.insert::<Arc<dyn CallerPolicy>>(Arc::new(AllowAll));
        insert_sections(&mut parts, &config);
        ServerBuilder {
            config,
            command: None,
            parts,
            local_key_file: None,
            host_catalogs: None,
            custom_account_store: false,
            users_file_accounts: None,
            consumers: Vec::new(),
            edition: DEFAULT_EDITION.to_owned(),
            jobs: Vec::new(),
            initialize: None,
            library_hook: None,
            accounts_hook: None,
            operator_hooks: OperatorHooks::default(),
            mcp_tools: Vec::new(),
            mcp_server_name: DEFAULT_MCP_SERVER_NAME.to_owned(),
            migrations: HostMigrations::default(),
            notification_handler_version: 0,
            notification_types: Vec::new(),
            problem_codes: Vec::new(),
            request_kinds: Vec::new(),
            widget_kinds: Vec::new(),
            purge_functions: Vec::new(),
            routes: Vec::new(),
            openapi: None,
            surfaces: &[],
            serves_pages: true,
            numbers_set: Vec::new(),
        }
    }
}

impl ServerBuilder {
    pub fn account_store(mut self, account_store: Arc<dyn AccountStore>) -> Self {
        self.custom_account_store = true;
        self.parts.insert(account_store);
        self
    }

    /// Runs host setup once Core's library opens, before org bootstrap and users-file sync.
    pub fn on_library(
        mut self,
        hook: impl FnOnce(&Arc<LibraryState>) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.library_hook = Some(Box::new(hook));
        self
    }

    /// Sets optional Host hooks for operator commands.
    pub fn operator(mut self, hooks: OperatorHooks) -> Self {
        self.operator_hooks = hooks;
        self
    }

    /// Replaces the clock used by this server (defaults to the system clock).
    pub fn clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.parts.insert(clock);
        self
    }

    /// Runs host setup once the org, the users file's people and the Server admins are in place:
    /// before `initialize`, jobs and requests, in every process role and with `org.bootstrap` off,
    /// but in no maintenance command. A returned error refuses startup and closes the database.
    pub fn on_accounts(
        mut self,
        hook: impl FnOnce(AuthState) -> BoxFuture<'static, Result<()>> + Send + Sync + 'static,
    ) -> Self {
        self.accounts_hook = Some(Box::new(hook));
        self
    }

    /// Binds host adapters to opened state before either entry point serves requests.
    /// A returned error refuses startup and closes the opened database.
    pub fn initialize(
        mut self,
        initialize: impl FnOnce(&AppState) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.initialize = Some(Box::new(initialize));
        self
    }

    /// Supplies the host's persisted users-file name-to-account map.
    pub fn users_file_accounts(mut self, map: Arc<dyn UsersFileAccountMap>) -> Self {
        self.users_file_accounts = Some(map);
        self
    }

    /// Creates the data directory, opens stores, re-applies the erasure journal and
    /// returns the Public router; starts no jobs and leaves the database open.
    /// A restored database returns the held router before account setup.
    /// Bootstraps or renames the org and synchronizes users-file people,
    /// removing absent people's credentials and memberships.
    pub async fn build(mut self) -> Result<Router> {
        self.build_settings()?;
        let bases = self.validate_static()?;
        let (routers, ready, database, _, blocked) = Box::pin(self.assemble(bases)).await?;
        if matches!(blocked, Some(RestoreBlock::Waiting(_))) {
            database.close().await.context("could not close database")?;
            return Err(restore::retry_error());
        }
        ready.store(true, Ordering::Release);
        Ok(routers.public)
    }

    /// Replaces `AllowAll`, which allows every call.
    pub fn caller_policy(mut self, caller_policy: Arc<dyn CallerPolicy>) -> Self {
        self.parts.insert(caller_policy);
        self
    }

    /// Adds a Host's catalogs; answers then use only the languages the Host also offers.
    pub fn catalogs(mut self, catalogs: HostCatalogs) -> Self {
        self.host_catalogs = Some(catalogs);
        self
    }

    /// Bypasses process argument parsing in `run` with the host's parsed command.
    pub fn command(mut self, command: ServerCommand) -> Self {
        self.command = Some(command);
        self
    }

    /// Registers host kinds; duplicate names refuse startup.
    pub fn request_kinds(mut self, kinds: Vec<Arc<dyn HostRequestKind>>) -> Self {
        self.request_kinds = kinds;
        self
    }

    /// Registers host widget kinds for Home, each named `<prefix>.<name>`; duplicates refuse startup.
    pub fn widget_kinds(mut self, kinds: Vec<WidgetKindEntry>) -> Self {
        self.widget_kinds = kinds;
        self
    }

    /// Replaces Core's words at the host's named agent instruction places.
    pub fn server_words(mut self, words: ServerWords) -> Self {
        self.parts.insert(words);
        self
    }

    /// Sets the display label discovery answers as `edition`; `self-hosted` unless set.
    pub fn edition(mut self, edition: impl Into<String>) -> Self {
        self.edition = edition.into();
        self
    }

    /// Adds the host's extensions to discovery and the rendered agent skill.
    pub fn extensions(mut self, extensions: Vec<HostExtension>) -> Self {
        self.parts.insert(extensions);
        self
    }

    pub fn entitlements(mut self, entitlements: Arc<dyn Entitlements>) -> Self {
        self.parts.insert(entitlements);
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

    /// Sets the host's part of the notifications handler version (0 or greater).
    ///
    /// Raise it whenever host notification types are added or change what the consumer writes, and
    /// never lower it. Once a server with a higher version has started turning events into
    /// notifications, a server with a lower version no longer does.
    pub fn notification_handler_version(mut self, version: i32) -> Self {
        self.notification_handler_version = version;
        self
    }

    /// Adds the host's own notification types to the OSS crates' types.
    pub fn notification_types(mut self, notification_types: Vec<NotificationType>) -> Self {
        self.notification_types = notification_types;
        self
    }

    /// Adds the host's own change consumers to the OSS crates' consumers.
    pub fn on_change(mut self, consumers: Vec<Arc<dyn ChangeConsumer>>) -> Self {
        self.consumers = consumers;
        self
    }

    /// Runs the host's callback inside every fresh acceptance that uses a setup link.
    pub fn on_setup_link_used(mut self, callback: Arc<dyn SetupLinkUsedCallback>) -> Self {
        self.parts.insert(callback);
        self
    }

    /// Declares the problem codes the host's own operations answer, each once and outside
    /// Core's categories; a breach refuses startup, naming the code.
    pub fn problem_codes(mut self, codes: Vec<ErrorCode>) -> Self {
        self.problem_codes = codes;
        self
    }

    /// Adds the host's purge functions; duplicate names within a scope kind and cause refuse startup.
    pub fn purge_functions(mut self, functions: Vec<Arc<dyn PurgeFunction>>) -> Self {
        self.purge_functions = functions;
        self
    }

    /// Sets the host's own surfaces, gated beside Core's.
    pub fn release(mut self, surfaces: &'static [Surface]) -> Self {
        self.surfaces = surfaces;
        self
    }

    /// Adds the host's document, with full logical paths under its registered route prefixes.
    pub fn openapi(mut self, document: OpenApi) -> Self {
        self.openapi = Some(document);
        self
    }

    /// Adds the host's own routes beside the OSS crates' routes.
    pub fn routes(mut self, routes: Vec<HostRoute>) -> Self {
        self.routes = routes;
        self
    }

    /// Says whether web pages reach people through this server's host; true unless it says
    /// otherwise. With none, an ask for an Approval is refused, since a click on a page is all that
    /// approves one.
    pub fn serves_pages(mut self, serves_pages: bool) -> Self {
        self.serves_pages = serves_pages;
        self
    }

    /// Replaces the default password and device-code sign-in methods listed in discovery.
    pub fn sign_in_methods(mut self, methods: Vec<Arc<dyn SignInMethod>>) -> Self {
        self.parts.insert(methods);
        self
    }

    /// Replaces `default_sign_up_policy`, which a host may build from the same identity
    /// configuration and wrap. Existing accounts sign in without asking it.
    pub fn sign_up_policy(mut self, policy: Arc<dyn SignUpPolicy>) -> Self {
        self.parts.insert(policy);
        self
    }

    /// Parses process arguments unless `command` is set; omission selects `Serve`.
    /// Uses clap's help/error exits. Serves until SIGINT or SIGTERM, then drains
    /// and closes stores. Maintenance commands run once and exit.
    pub async fn run(mut self) -> Result<()> {
        let command = self.command.take().unwrap_or_else(|| {
            ServerCommand::try_parse_from(env::args_os()).unwrap_or_else(|error| error.exit())
        });
        if matches!(command, ServerCommand::Serve) {
            return self.run_server().await;
        }
        if let ServerCommand::Email {
            action: EmailAction::Test { to },
        } = command
        {
            return self.run_email_test(&to).await;
        }
        let filter = EnvFilter::builder().parse_lossy(&self.config.telemetry.log_filter);
        let logs = fmt::layer().with_writer(io::stderr);
        let logs = match self.config.telemetry.log_format {
            LogFormat::Json => logs.json().boxed(),
            LogFormat::Text => logs.boxed(),
        };
        self.run_command(command)
            .with_subscriber(registry().with(filter).with(logs))
            .await
    }

    async fn run_email_test(mut self, to: &str) -> Result<()> {
        self.build_settings()?;
        let emails = self
            .parts
            .get::<EmailSettings>()
            .context("missing EmailSettings")?;
        let catalogs = catalogs(self.host_catalogs).with_default(&self.config.default_language);
        let message = email_test::run(&self.config, &emails, &catalogs, to).await?;
        writeln!(io::stdout().lock(), "{message}").context("could not write email test result")
    }

    async fn run_command(mut self, command: ServerCommand) -> Result<()> {
        self.build_settings()?;
        let prechecked = self.precheck_operator_command(&command)?;
        create_data_directory(&self.config.data_directory).with_context(|| {
            format!(
                "could not create data_directory {}",
                self.config.data_directory.display()
            )
        })?;
        let options = self.migrate().await?;
        let database = Database::connect(&options).await?;
        let outcome = self.execute_command(&database, command, prechecked).await;
        let closed = database
            .connection()
            .clone()
            .close()
            .await
            .context("could not close database");
        let message = outcome?;
        closed?;
        writeln!(io::stdout().lock(), "{message}").context("could not write command result")
    }

    fn precheck_operator_command(&mut self, command: &ServerCommand) -> Result<Option<Prechecked>> {
        let limits = self
            .parts
            .get::<OperatorLimits>()
            .context("missing OperatorLimits")?;
        match command {
            ServerCommand::Account {
                action:
                    AccountAction::Close {
                        by, reason, proofs, ..
                    },
            } => {
                let cmd = CloseCommand::builder()
                    .by(by)
                    .reason(reason)
                    .proofs(proofs.clone())
                    .build();
                self.precheck_waiting_command(false, limits, &cmd)
            }
            ServerCommand::Org { action } => self.precheck_org_command(limits, action),
            ServerCommand::Message {
                action:
                    MessageAction::Send {
                        subject,
                        body,
                        by,
                        reason,
                        confirm,
                    },
            } => {
                let cmd = MessageCommand {
                    subject: subject.clone(),
                    body: body.clone(),
                    by: by.clone(),
                    reason: reason.clone(),
                    confirm: *confirm,
                };
                self.precheck_message(limits, cmd)
            }
            ServerCommand::Act {
                action:
                    ActAction::Cancel { act, by, reason } | ActAction::Finish { act, by, reason },
            } => {
                let cmd = ActDecideCommand::builder()
                    .act(act)
                    .by(by)
                    .reason(reason)
                    .build();
                Ok(Some(Prechecked::Decide(operator::validate_decide_args(
                    limits, &cmd,
                )?)))
            }
            _ => Ok(None),
        }
    }

    fn precheck_org_command(
        &mut self,
        limits: OperatorLimits,
        action: &OrgAction,
    ) -> Result<Option<Prechecked>> {
        match action {
            OrgAction::Owner {
                by, reason, proofs, ..
            } => {
                let cmd = CloseCommand::builder()
                    .by(by)
                    .reason(reason)
                    .proofs(proofs.clone())
                    .build();
                self.precheck_waiting_command(true, limits, &cmd)
            }
            OrgAction::Delete { by, reason, .. } => {
                let args = operator::validate_org_delete_args(limits, by, reason)?;
                let (help_email, notifier) = self.precheck_waiting_notice()?;
                Ok(Some(Prechecked::OrgDelete {
                    args,
                    help_email,
                    notifier,
                }))
            }
        }
    }

    fn precheck_waiting_command(
        &mut self,
        is_org_owner: bool,
        limits: OperatorLimits,
        cmd: &CloseCommand,
    ) -> Result<Option<Prechecked>> {
        let args = operator::validate_close_args(limits, cmd)?;
        let (help_email, notifier) = self.precheck_waiting_notice()?;
        Ok(Some(if is_org_owner {
            Prechecked::OrgOwner {
                args,
                help_email,
                notifier,
            }
        } else {
            Prechecked::Close {
                args,
                help_email,
                notifier,
            }
        }))
    }

    fn precheck_waiting_notice(&mut self) -> Result<(String, Arc<dyn Notifier>)> {
        let help_email = self
            .config
            .help_email
            .clone()
            .context("help_email must be configured for a waiting operator act")?;
        self.load_email()?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        anyhow::ensure!(
            notifier.capabilities().offers_email(EmailClass::Security),
            "Security email notifier must be configured for a waiting operator act"
        );
        Ok((help_email, notifier))
    }

    fn precheck_message(
        &mut self,
        limits: OperatorLimits,
        cmd: MessageCommand,
    ) -> Result<Option<Prechecked>> {
        let args = operator::validate_message_args(limits, cmd)?;
        let help_email = self
            .config
            .help_email
            .clone()
            .context("help_email must be configured to send a message")?;
        anyhow::ensure!(
            !help_email.trim().is_empty() && !help_email.contains(['\r', '\n', '\0']),
            "help_email must be a non-empty single address"
        );
        self.load_email()?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        anyhow::ensure!(
            notifier
                .capabilities()
                .offers_email(EmailClass::Transactional),
            "Transactional email notifier must be configured to send a message"
        );
        Ok(Some(Prechecked::Message {
            args,
            help_email,
            notifier,
        }))
    }

    async fn run_record_erase(
        &mut self,
        database: &Database,
        cmd: operator::RecordEraseCommand,
    ) -> Result<String> {
        let limits = self
            .parts
            .get::<OperatorLimits>()
            .context("missing OperatorLimits")?;
        operator::validate_record_args(limits, &cmd)?;
        let bases = self.prepare_operator_parts(database).await?;
        let library = self
            .parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        let blobs = self
            .parts
            .get::<Arc<dyn BlobStore>>()
            .context("missing BlobStore")?;
        let storage = self
            .parts
            .get::<lorebay_storage::Settings>()
            .context("missing storage Settings")?;
        operator::erase_record(
            operator::RecordEraseDeps {
                database,
                library: &library,
                clock: clock.as_ref(),
                notifier: notifier.as_ref(),
                web_base: &bases.web,
                catalogs: catalogs.as_ref(),
                blobs: blobs.as_ref(),
                storage: &storage,
                help_email: self.config.help_email.as_deref(),
            },
            cmd,
        )
        .await
    }

    async fn run_message(
        &mut self,
        database: &Database,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        let Some(Prechecked::Message {
            args,
            help_email,
            notifier,
        }) = prechecked
        else {
            return Err(anyhow!("missing validated message command"));
        };
        let bases = self.prepare_operator_parts(database).await?;
        let library = self
            .parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        let emails = self
            .parts
            .get::<EmailSettings>()
            .context("missing EmailSettings")?;
        let deps = MessageDeps {
            database,
            library: &library,
            clock: clock.as_ref(),
            notifier: notifier.as_ref(),
            help_email: &help_email,
            provider_timeout: emails.provider_timeout,
            web_base: &bases.web,
            catalogs: catalogs.as_ref(),
        };
        operator::send_message(deps, args).await
    }

    async fn execute_command(
        &mut self,
        database: &Database,
        command: ServerCommand,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        match command {
            ServerCommand::Account { .. }
            | ServerCommand::Act { .. }
            | ServerCommand::Message { .. }
            | ServerCommand::Record { .. }
            | ServerCommand::Org { .. } => {
                self.operator_command(database, command, prechecked).await
            }
            ServerCommand::Allowlist { action } => {
                let (change, address) = match action {
                    AllowlistAction::Add { address } => (AllowlistChange::Add, address),
                    AllowlistAction::Remove { address } => (AllowlistChange::Remove, address),
                };
                let changed =
                    change_allowlist_in(database, &self.config.identity, change, &address)
                        .await
                        .map_err(|error| match error {
                            AllowlistError::Internal(error) => error,
                            AllowlistError::NotAnAddress => {
                                anyhow!("{address} is not an email address")
                            }
                        })?;
                Ok(allowlist_message(change, changed, &address))
            }
            ServerCommand::RotateSigningKey => {
                let keys = self
                    .parts
                    .get::<Arc<dyn KeyProvider>>()
                    .context("missing KeyProvider")?;
                let clock = self
                    .parts
                    .get::<Arc<dyn Clock>>()
                    .context("missing Clock")?;
                let identity = self
                    .parts
                    .get::<lorebay_auth::Settings>()
                    .context("missing auth Settings")?;
                rotate_signing_key(database, keys.as_ref(), &identity, clock.as_ref()).await?;
                Ok("Replaced the signing key. Running servers sign with the new key in about a minute. Tokens the old key signed work until they expire.".to_owned())
            }
            ServerCommand::Restore { action } => {
                restore::command(&self.config, &self.parts, database, action).await
            }
            ServerCommand::Email { .. } | ServerCommand::Serve => {
                Err(anyhow!("unexpected early command"))
            }
        }
    }

    async fn operator_command(
        &mut self,
        database: &Database,
        command: ServerCommand,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        match command {
            ServerCommand::Account { action } => {
                self.account_command(database, action, prechecked).await
            }
            ServerCommand::Org { action } => self.org_command(database, action, prechecked).await,
            ServerCommand::Act { action } => self.act_command(database, action, prechecked).await,
            ServerCommand::Record {
                action:
                    RecordAction::Erase {
                        record,
                        field,
                        by,
                        reason,
                        confirm,
                    },
            } => {
                self.run_record_erase(
                    database,
                    operator::RecordEraseCommand {
                        record,
                        field,
                        by,
                        reason,
                        confirm,
                    },
                )
                .await
            }
            ServerCommand::Message { .. } => self.run_message(database, prechecked).await,
            _ => Err(anyhow!("unexpected operator command")),
        }
    }

    async fn org_command(
        &mut self,
        database: &Database,
        action: OrgAction,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        match action {
            OrgAction::Delete { org, .. } => {
                let Some(Prechecked::OrgDelete {
                    args,
                    help_email,
                    notifier,
                }) = prechecked
                else {
                    return Err(anyhow!("missing validated org delete command"));
                };
                self.parts.insert(notifier);
                self.run_org_delete(database, &org, args, help_email).await
            }
            OrgAction::Owner { org, account, .. } => {
                let Some(Prechecked::OrgOwner {
                    args,
                    help_email,
                    notifier,
                }) = prechecked
                else {
                    return Err(anyhow!("missing validated org owner command"));
                };
                self.parts.insert(notifier);
                self.run_org_owner(database, (&org, &account), args, help_email)
                    .await
            }
        }
    }

    async fn account_command(
        &mut self,
        database: &Database,
        action: AccountAction,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        match action {
            AccountAction::Close { account, .. } => {
                let Some(Prechecked::Close {
                    args,
                    help_email,
                    notifier,
                }) = prechecked
                else {
                    return Err(anyhow!("missing validated close command"));
                };
                self.run_account_close(database, &account, (args, help_email, notifier))
                    .await
            }
            AccountAction::Export {
                account,
                to,
                by,
                reason,
                proofs,
            } => {
                let cmd = ExportCommand::builder()
                    .account(account)
                    .to(to)
                    .by(by)
                    .reason(reason)
                    .proofs(proofs)
                    .build();
                self.run_account_export(database, cmd).await
            }
        }
    }

    async fn act_command(
        &mut self,
        database: &Database,
        action: ActAction,
        prechecked: Option<Prechecked>,
    ) -> Result<String> {
        match action {
            ActAction::Cancel { .. } => {
                let Some(Prechecked::Decide(args)) = prechecked else {
                    return Err(anyhow!("missing validated cancel command"));
                };
                self.prepare_operator_base(database).await?;
                restore::ensure_not_held(&self.config.storage, &self.parts, database).await?;
                self.parts.insert(OrgTenant::default());
                self.open_library(database).await?;
                let library = self
                    .parts
                    .get::<LibraryState>()
                    .context("missing LibraryState")?;
                let clock = self
                    .parts
                    .get::<Arc<dyn Clock>>()
                    .context("missing Clock")?;
                operator::cancel_act(database, &library, clock.as_ref(), args).await
            }
            ActAction::Finish { .. } => {
                let Some(Prechecked::Decide(args)) = prechecked else {
                    return Err(anyhow!("missing validated finish command"));
                };
                self.run_act_finish(database, args).await
            }
            ActAction::List { by, reason } => {
                restore::ensure_not_held(&self.config.storage, &self.parts, database).await?;
                let limits = self
                    .parts
                    .get::<OperatorLimits>()
                    .context("missing OperatorLimits")?;
                operator::list_acts(database, limits, &by, &reason).await
            }
        }
    }

    /// Runs every static startup check without binding ports, opening the database or creating directories.
    pub async fn check(mut self) -> Result<()> {
        self.build_settings()?;
        self.validate_static()?;
        self.check_listeners()?;
        if let Some(render) = self.config.render_listen_address {
            self.config.fill_render_source(render)?;
        }
        Root::new(&self.config.storage.root).context("invalid storage.root")?;
        for admin in &self.config.server_admins {
            // Without the database, an existing mapped ID-shaped username cannot be told from a new one; startup refuses new ones.
            TenantSlug::stored(admin.username.clone()).with_context(|| {
                format!(
                    "invalid username for Server admin {} ({})",
                    admin.name, admin.username
                )
            })?;
        }
        if let Some(path) = &self.config.users_file {
            self.check_users_file_wiring()?;
            self.load_users_file_accounts(path).await?;
        }
        Ok(())
    }

    async fn run_server(mut self) -> Result<()> {
        self.build_settings()?;
        self.validate_static()?;
        self.check_listeners()?;
        let listeners = ServerListeners::bind(&self.config).await?;
        let mut interrupt = signal(SignalKind::interrupt()).context("cannot watch SIGINT")?;
        let mut terminate = signal(SignalKind::terminate()).context("cannot watch SIGTERM")?;
        self.serve(listeners, async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
        })
        .await
    }

    fn check_listeners(&self) -> Result<()> {
        let mut listener_checks = Checks::new(Vec::new());
        self.config.check_listeners(&mut listener_checks.root());
        listener_checks.finish()?;
        Ok(())
    }

    /// Serves on pre-bound listeners until shutdown, then drains for at most
    /// `capacity.advanced.shutdown.time` and closes stores.
    ///
    /// Requires Public for `Serve`, Internal for either role, and Render for `Work`.
    /// Refuses missing or extra listeners before creating the data directory or opening stores.
    /// Binds no ports, ignores `command`, loads no config from process arguments or environment variables,
    /// and registers no signal handler.
    pub async fn serve(
        mut self,
        listeners: ServerListeners,
        shutdown: impl Future<Output = ()> + Send,
    ) -> Result<()> {
        self.build_settings()?;
        listeners.validate(&self.config.roles)?;
        let addresses = listeners.addresses()?;
        if let Some(render) = addresses.render {
            self.config.fill_render_source(render)?;
        }
        let bases = self.validate_static()?;
        tokio::pin!(shutdown);
        if shutdown_ready(shutdown.as_mut()).await {
            return Ok(());
        }
        let (routers, ready, database, hub_stop, blocked) = Box::pin(self.assemble(bases)).await?;
        let result = async {
            if shutdown_ready(shutdown.as_mut()).await {
                return Ok(());
            }
            let server = self
                .parts
                .get::<ServerLimits>()
                .context("missing ServerLimits")?;
            let http = self.http_settings()?;
            let jobs = if blocked.is_none() {
                let limits = self.parts.get::<JobLimits>().context("missing JobLimits")?;
                let settings = RunnerSettings::builder()
                    .database(self.parts.get::<Database>().context("missing Database")?)
                    .leases(job_leases(&self.config, &limits)?)
                    .limits(limits)
                    .roles(self.config.roles)
                    .parts(Arc::new(self.parts))
                    .build();
                Some(JobRunner::start(settings, self.jobs).await?)
            } else {
                None
            };
            if shutdown_ready(shutdown.as_mut()).await {
                stop_jobs(jobs, server.shutdown_time).await;
                return Ok(());
            }
            let is_ready = !matches!(blocked, Some(RestoreBlock::Waiting(_)));
            ready.store(is_ready, Ordering::Release);
            let shutdown = restore::shutdown(shutdown, blocked);
            serve_until_shutdown(
                (listeners, addresses),
                routers,
                ready,
                jobs,
                (shutdown, hub_stop.clone(), server, http),
            )
            .await
        }
        .await;
        hub_stop.cancel();
        let closed = database.close().await.context("could not close database");
        match (result, closed) {
            (Err(error), Err(close)) => Err(error.context(format!("{close:#}"))),
            (Err(error), Ok(())) => Err(error),
            (Ok(()), closed) => closed,
        }
    }

    /// Refuses a configuration with problems, and puts each crate's built settings in `parts`.
    fn build_settings(&mut self) -> Result<(), SectionsError> {
        let mut checks = Checks::new(Vec::new());
        // A Host may offer fewer languages than Core, so its catalogs decide `default_language`.
        let catalogs = catalogs(self.host_catalogs);
        let built = self.config.check_parts(&mut checks.root(), &catalogs);
        self.numbers_set = checks.finish()?;
        built.insert_into(&mut self.parts);
        // The key file's limit is a checked number, so the default provider waits for it.
        if self.parts.get::<Arc<dyn KeyProvider>>().is_none() {
            let limit = self
                .parts
                .get::<lorebay_storage::Settings>()
                .unwrap_or_default()
                .key_file_limit;
            let keys = Arc::new(
                LocalKeyFile::new(self.config.storage.key_file.clone()).with_file_limit(limit),
            );
            self.local_key_file = Some(keys.clone());
            self.parts.insert(keys as Arc<dyn KeyProvider>);
        }
        Ok(())
    }

    fn validate_static(&self) -> Result<Bases> {
        check_routes(&self.routes)?;
        openapi::check_openapi(&self.routes, self.openapi.as_ref())?;
        let bases = resolve_bases(&self.config.bases)?;
        check_public_routes(&self.routes, &bases)?;
        check_problem_codes(&self.problem_codes)?;
        check_catalogs(&catalogs(self.host_catalogs))?;
        check_request_kinds(&self.request_kinds)?;
        check_widget_kinds(&self.widget_kinds)?;
        if self.notification_handler_version < 0 {
            return Err(ServerError::InvalidNotificationHandlerVersion {
                version: self.notification_handler_version,
            }
            .into());
        }
        Ok(bases)
    }

    async fn assemble(
        &mut self,
        bases: Bases,
    ) -> Result<(
        Routers,
        Arc<AtomicBool>,
        DatabaseConnection,
        CancellationToken,
        Option<RestoreBlock>,
    )> {
        self.build_initial_jobs()?;
        let (released, surfaces) = released(&self.config, self.surfaces);
        self.register_notification_types(&released)?;
        self.parts.insert(take(&mut self.mcp_tools));
        self.parts.insert(Arc::new(openapi::documents(
            &released,
            &self.routes,
            self.openapi.as_ref(),
            self.parts.get::<ServerWords>().is_some_and(|words| {
                words.offers_message(lorebay_core::PersonWordPlace::AccountJoinPrompt, &released)
            }),
        )));
        self.parts.insert(released);
        let catalogs = catalogs(self.host_catalogs).with_default(&self.config.default_language);
        self.parts.insert(Arc::new(catalogs));
        if self.config.bases.web.is_none() {
            tracing::info!("bases.web is not set; using the default http://127.0.0.1:8080");
        }
        self.log_numbers_set();
        self.log_startup_summary();
        self.load_bot_check()?;
        self.load_email()?;
        self.parts
            .insert(PreviewGrantKeys::from_config(&self.config.previews)?);
        self.parts
            .insert(default_preview_renderer(&self.config.previews)?);
        self.parts.insert(bases);
        self.check_users_file_wiring()?;
        let root = Root::new(&self.config.storage.root).context("invalid storage.root")?;
        create_data_directory(&self.config.data_directory).with_context(|| {
            format!(
                "could not create data_directory {}",
                self.config.data_directory.display()
            )
        })?;
        let options = self.migrate().await?;
        self.load_account_store().await?;
        self.load_discovery(&surfaces)?;
        let (state, database, hub_stop) = self.open_parts(options, root).await?;
        let ready = Arc::new(AtomicBool::new(false));
        let blocked = state.as_ref().err().copied();
        let routers = match state {
            Ok(state) => Routers::new(
                state,
                take(&mut self.routes),
                ready.clone(),
                (&self.config.http, &self.http_settings()?),
                &self.config.roles,
            ),
            Err(blocked) => self.restore_routers(ready.clone(), blocked)?,
        };
        Ok((routers, ready, database, hub_stop, blocked))
    }

    fn restore_routers(&self, ready: Arc<AtomicBool>, blocked: RestoreBlock) -> Result<Routers> {
        let storage = self
            .parts
            .get::<StorageSettings>()
            .context("missing storage Settings")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        let problems = ProblemSettings::builder()
            .host(self.mcp_server_name.clone())
            .catalogs(catalogs)
            .exit_codes(ExitCodes::Include)
            .accept_language_entries(self.config.http.accept_language_entries())
            .limits(self.http_settings()?.limits)
            .build();
        Ok(restore::routers(
            ready,
            blocked,
            storage.retry_outage,
            problems,
            self.config.http.trusted_proxies.clone().into(),
        ))
    }

    fn http_settings(&self) -> Result<HttpSettings> {
        self.parts
            .get::<HttpSettings>()
            .context("missing HttpSettings")
    }

    fn register_notification_types(&mut self, released: &Released) -> Result<()> {
        let key = self
            .config
            .identity
            .hash_key
            .as_ref()
            .context("missing identity.hash_key")?;
        let key = HashKey::from_hex(key.expose())?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let pages = self
            .routes
            .iter()
            .filter(|route| {
                route
                    .surface
                    .is_none_or(|surface| released.contains(surface))
            })
            .filter_map(|route| route.confirm_link_page.clone())
            .collect();
        let reader = Arc::new(ServerConfirmLinkReader::new(key, clock, pages));
        let mut types = core_types();
        types.push(confirm_link_type(reader.clone()));
        types.append(&mut self.notification_types);
        let types = TypeRegistry::new(types).map_err(ServerError::NotificationType)?;
        self.parts.insert(reader);
        self.parts.insert(NotificationHandlerVersion(
            self.notification_handler_version,
        ));
        self.parts.insert(Arc::new(types));
        Ok(())
    }

    fn load_bot_check(&mut self) -> Result<()> {
        let settings = self
            .parts
            .get::<lorebay_auth::Settings>()
            .context("missing auth Settings")?;
        let check = default_bot_check(&self.config.bot_check, &settings.provider);
        self.parts.insert(check);
        Ok(())
    }

    fn load_email(&mut self) -> Result<()> {
        let emails = self
            .parts
            .get::<EmailSettings>()
            .context("missing EmailSettings")?;
        self.parts
            .insert(default_notifier(&self.config.notifier, &emails));
        let unsubscribe_keys = match UnsubscribeKeys::from_config(&self.config.notifications) {
            Ok(keys) => keys,
            Err(error) => {
                tracing::error!(
                    %error,
                    "could not load notification unsubscribe keys; category unsubscribes are disabled"
                );
                None
            }
        };
        self.parts.insert(unsubscribe_keys);
        Ok(())
    }

    fn load_discovery(&mut self, surfaces: &[Surface]) -> Result<()> {
        let (answer, skill) = discovery::build(
            &self.parts,
            &self.routes,
            surfaces,
            &self.edition,
            &self.config,
        )?;
        self.parts.insert(answer);
        self.parts.insert(skill);
        Ok(())
    }

    /// Registers every change consumer and the wake they share; returns the log consumers' jobs and the wake's.
    async fn register_consumers(
        &mut self,
        bus: &Arc<dyn LiveBus>,
        database: &Database,
        directory: &Arc<dyn RecipientDirectory>,
    ) -> Result<Vec<Arc<dyn Job>>> {
        let entitlements = self
            .parts
            .get::<Arc<dyn Entitlements>>()
            .context("missing Entitlements")?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let instances = notification_instances(database.connection()).await?;
        let notification_log_consumers =
            notification_consumers(&self.parts, bus, directory, &instances)?;
        let mut consumers = [
            oss_consumers(
                &self.parts,
                bus,
                &entitlements,
                &clock,
                &self
                    .parts
                    .get::<Arc<dyn PreviewRenderer>>()
                    .context("missing PreviewRenderer")?
                    .kinds(),
            )?,
            notification_log_consumers,
            take(&mut self.consumers),
        ]
        .concat();
        let core = self
            .parts
            .get::<lorebay_core::Settings>()
            .context("missing Core Settings")?;
        let wake = EventWake::default()
            .with_paces(core.paces.event_wake, core.paces.event_wake_window)
            .with_bus(bus.clone());
        consumers.push(lorebay_auth::personal_token_consumer(
            EventLog::new(consumers.clone(), wake.clone()),
            clock.clone(),
        ));
        let mut jobs = log_jobs(&consumers, &wake)?;
        self.push_event_jobs(&mut jobs, &consumers, &wake, &clock)?;
        self.parts
            .insert(EventLog::new(consumers.clone(), wake.clone()));
        self.parts.insert(consumers);
        self.parts.insert(wake);
        Ok(jobs)
    }

    fn push_event_jobs(
        &self,
        jobs: &mut Vec<Arc<dyn Job>>,
        consumers: &[Arc<dyn ChangeConsumer>],
        wake: &EventWake,
        clock: &Arc<dyn Clock>,
    ) -> Result<()> {
        if self.config.telemetry.otlp_endpoint.is_some() {
            let mut checks = Checks::new(Vec::new());
            let interval = self
                .config
                .telemetry
                .export_every(&mut checks.root().group("telemetry"));
            checks.finish()?;
            jobs.push(Arc::new(ConsumerLagJob::new(
                consumers,
                interval,
                clock.clone(),
            )));
        }
        // Every process sends the bus wakes for its own writes, so the wake takes a role this process runs.
        let role = if self.config.roles.contains(&ProcessRole::Work) {
            ProcessRole::Work
        } else {
            ProcessRole::Serve
        };
        jobs.push(Arc::new(EventWakeJob::new(wake.clone(), role)));
        jobs.push(Arc::new(
            LiveOutboxJob::new(
                self.parts
                    .get::<Arc<dyn LiveBus>>()
                    .context("missing LiveBus")?,
            )
            .with_check(
                self.parts
                    .get::<lorebay_live::Settings>()
                    .context("missing live Settings")?
                    .outbox_check,
            ),
        ));
        Ok(())
    }

    fn log_numbers_set(&self) {
        if self.numbers_set.is_empty() {
            return;
        }
        let numbers = self
            .numbers_set
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join(", ");
        tracing::info!("numbers set in the configuration: {numbers}");
    }

    fn log_startup_summary(&self) {
        let roles = self
            .config
            .roles
            .iter()
            .map(|role| match role {
                ProcessRole::Serve => "serve",
                ProcessRole::Work => "work",
            })
            .collect::<Vec<_>>()
            .join(",");
        let database = self
            .parts
            .get::<DatabaseOptions>()
            .map(|options| match options.backend() {
                Backend::Postgres => "postgres",
                Backend::Sqlite => "sqlite",
            });
        let blob_store = match self.config.storage.blob_store {
            BlobStoreKind::Local => "local",
            BlobStoreKind::S3 => "s3",
        };
        let live_bus = match self.config.live.bus {
            LiveBusBackend::InProcess => "in_process",
            LiveBusBackend::Postgres => "postgres",
        };
        let leases = match self.config.jobs.leases {
            LeaseBackend::InProcess => "in_process",
            LeaseBackend::Postgres => "postgres",
        };
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            roles,
            database,
            blob_store,
            live_bus,
            leases,
            otlp = self.config.telemetry.otlp_endpoint.is_some(),
            renderer = self.config.previews.renderer_url.is_some(),
            "starting"
        );
    }

    fn register_erasure(&mut self) -> Result<()> {
        let bus = self
            .parts
            .get::<Arc<dyn LiveBus>>()
            .context("missing LiveBus")?;
        let entitlements = self
            .parts
            .get::<Arc<dyn Entitlements>>()
            .context("missing Entitlements")?;
        let events = self.parts.get::<EventLog>().context("missing EventLog")?;
        let core = self
            .parts
            .get::<lorebay_core::Settings>()
            .context("missing core Settings")?;
        let erasure = ErasureRegistry::new(
            [
                purge_functions(),
                account_purge_functions(events.clone()),
                space_purge_functions(),
                comment_purge_functions(),
                pin_purge_functions(),
                home_purge_functions(),
                view_choice_purge_functions(),
                space_layout_purge_functions(),
                render_job_purge_functions(),
                preview_grant_purge_functions(),
                file_purge_functions(entitlements.clone(), events),
                record_deletion_purge_functions(entitlements.clone()),
                lorebay_core::knowledge_erasure_purge_functions(
                    entitlements,
                    core.texts.rules as u64,
                ),
                lorebay_core::record_field_erasure_purge_functions(),
                lorebay_core::trim_purge_functions(),
                lorebay_core::space_rows_purge_functions(),
                lorebay_auth::tenant_purge_functions(),
                lorebay_core::tenant_purge_functions(),
                export_purge_functions(),
                moment_fact_purge_functions(),
                lorebay_core::catch_up_purge_functions(),
                lorebay_notifications::purge_functions(bus),
                take(&mut self.purge_functions),
            ]
            .concat(),
            [
                file_location_owners(),
                export_location_owners(),
                render_job_location_owners(),
            ]
            .concat(),
        )
        .and_then(|registry| registry.with_personal_context(personal_context_purge_function()))
        .map_err(purge_failure)?
        .with_write_time(core.write_time);
        self.parts.insert(erasure);
        Ok(())
    }

    async fn prepare_live(
        &mut self,
        database: &Database,
    ) -> Result<(Arc<dyn LiveBus>, lorebay_live::Settings)> {
        self.parts
            .get::<Arc<ServerConfirmLinkReader>>()
            .context("missing confirm link reader")?
            .bind(database.clone())?;
        let live = self
            .parts
            .get::<lorebay_live::Settings>()
            .context("missing live Settings")?;
        let bus = default_live_bus(
            &self.config.live,
            database.clone(),
            self.config.database_url.clone(),
            &live,
        )?;
        self.parts.insert(bus.clone());
        let web_base = self
            .parts
            .get::<Bases>()
            .context("missing Bases")?
            .web
            .clone();
        let policy = self
            .parts
            .get::<Arc<dyn CallerPolicy>>()
            .context("missing CallerPolicy")?;
        let short_links_released = self
            .parts
            .get::<lorebay_types::Released>()
            .is_some_and(|released| released.contains(lorebay_core::SHORT_LINKS_SURFACE));
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing message catalogs")?;
        let read_settings = self.configured_library_settings()?;
        self.parts.insert(read_settings.clone());
        let directory: Arc<dyn RecipientDirectory> = Arc::new(ServerNotificationDirectory::new(
            database.clone(),
            (web_base, short_links_released),
            (policy, catalogs),
            read_settings,
        ));
        self.parts.insert(directory.clone());
        let consumer_jobs = self.register_consumers(&bus, database, &directory).await?;
        self.jobs.extend(consumer_jobs);
        self.register_erasure()?;
        Ok((bus, live))
    }

    async fn open_parts(
        &mut self,
        options: DatabaseOptions,
        root: Root,
    ) -> Result<(
        Result<AppState, RestoreBlock>,
        DatabaseConnection,
        CancellationToken,
    )> {
        let storage = self
            .parts
            .get::<lorebay_storage::Settings>()
            .context("missing storage Settings")?;
        let blobs = default_blob_store(&self.config.storage, &storage)
            .await
            .context("could not open the blob store selected by storage.blob_store")?;
        self.parts.insert(blobs.clone());
        let database = Database::connect(&options).await?;
        let hub_stop = CancellationToken::new();
        let result = self
            .open_database_parts(&database, &blobs, root, &hub_stop)
            .await;
        match result {
            Ok(state) => Ok((state, database.connection().clone(), hub_stop)),
            Err(error) => {
                hub_stop.cancel();
                database
                    .connection()
                    .clone()
                    .close()
                    .await
                    .with_context(|| {
                        format!("could not close database after startup failure: {error:#}")
                    })?;
                Err(error)
            }
        }
    }

    async fn open_database_parts(
        &mut self,
        database: &Database,
        blobs: &Arc<dyn BlobStore>,
        root: Root,
        hub_stop: &CancellationToken,
    ) -> Result<Result<AppState, RestoreBlock>> {
        let (bus, live) = self.prepare_live(database).await?;
        if let Some(blocked) = self.open_storage(database, blobs, root.clone()).await? {
            return Ok(Err(blocked));
        }
        if let Some(keys) = &self.local_key_file {
            keys.open()
                .await
                .context("could not open the local key file")?;
        }
        let wake = self.parts.get::<EventWake>().context("missing EventWake")?;
        let revisions = Arc::new(database.clone());
        self.parts
            .insert(Hub::start_with_revisions(bus, wake, hub_stop.clone(), revisions, live).await?);

        self.parts.insert(database.clone());
        self.parts.insert(database.connection().clone());
        insert_rate_limit_store(&mut self.parts, database)?;
        if let Some(accounts) = self.parts.get::<Arc<DatabaseAccounts>>() {
            let clock = self
                .parts
                .get::<Arc<dyn Clock>>()
                .context("missing Clock")?;
            let settings = self
                .parts
                .get::<lorebay_auth::Settings>()
                .context("missing auth Settings")?;
            accounts
                .bind(
                    database.clone(),
                    &self.config.identity,
                    &settings,
                    (
                        clock,
                        self.parts
                            .get::<Arc<dyn RateLimitStore>>()
                            .context("missing RateLimitStore")?,
                    ),
                )
                .await?;
        }
        self.insert_file_streams(database, blobs.clone(), root)?;
        Ok(Ok(self.initialize_state(database).await?))
    }

    async fn initialize_state(&mut self, database: &Database) -> Result<AppState> {
        server_setting::initialize(database, &self.parts).await?;
        register_log_positions(&self.parts, database).await?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let emails = self
            .parts
            .get::<EmailSettings>()
            .context("missing EmailSettings")?;
        lorebay_notifications::backfill_digest_settings(database, &*clock, &emails)
            .await
            .context("could not backfill digest settings")?;
        let org_tenant = OrgTenant::default();
        self.parts.insert(org_tenant.clone());
        self.open_library(database).await?;
        self.build_notification_jobs()?;
        let directory = self
            .parts
            .get::<Arc<dyn OrgDirectory>>()
            .context("missing OrgDirectory")?;
        let library = self
            .parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        if let Some(id) = directory.bootstrap(&library, database).await? {
            org_tenant.set(id)?;
        }
        self.insert_agent_tools()?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        self.parts.insert(ConfirmLinkEmail(
            notifier.capabilities().offers_email(EmailClass::Activity),
        ));
        let state = AppState::new(&self.parts, &self.config)?;
        self.set_up_accounts(&state).await?;
        if let Some(initialize) = self.initialize.take() {
            initialize(&state)?;
        }
        Ok(state)
    }

    fn insert_agent_tools(&mut self) -> Result<()> {
        let mut tools = self.parts.get::<Vec<McpTool>>().unwrap_or_default();
        let feed_limits = self.parts.get::<FeedToolLimits>().unwrap_or_default();
        tools.extend(agent_tools::tools(
            lorebay_auth::state(&self.parts)?,
            feed_limits,
        ));
        self.parts.insert(tools);
        Ok(())
    }

    fn insert_file_streams(
        &mut self,
        database: &Database,
        blobs: Arc<dyn BlobStore>,
        root: Root,
    ) -> Result<()> {
        let provider = self
            .parts
            .get::<Arc<dyn KeyProvider>>()
            .context("missing KeyProvider")?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let storage = self
            .parts
            .get::<lorebay_storage::Settings>()
            .context("missing storage Settings")?;
        self.parts.insert(FileStreams::new(
            blobs,
            ScopeKeys::new(database.clone(), provider, clock, &storage),
            root,
        ));
        Ok(())
    }

    fn build_initial_jobs(&mut self) -> Result<()> {
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        self.jobs = [oss_jobs(&self.parts, clock)?, take(&mut self.jobs)].concat();
        check_server_jobs(&self.jobs)
    }

    async fn open_storage(
        &mut self,
        database: &Database,
        blobs: &Arc<dyn BlobStore>,
        root: Root,
    ) -> Result<Option<RestoreBlock>> {
        let erasure = self
            .parts
            .get::<ErasureRegistry>()
            .context("missing ErasureRegistry")?;
        reapply_journal(database, blobs.as_ref(), &erasure)
            .await
            .context("could not re-apply the erasure journal")?;
        let storage = self
            .parts
            .get::<StorageSettings>()
            .context("missing storage Settings")?;
        let marks = restore::marks(&self.config.storage, blobs.clone(), root.clone(), &storage);
        let latest = match &marks {
            Some(marks) => match marks.latest().await {
                Ok(latest) => latest,
                Err(error) => {
                    tracing::error!(%error, "startup paused because restore marks could not be listed");
                    return Ok(Some(RestoreBlock::Waiting(storage.retry_outage)));
                }
            },
            None => None,
        };
        if let Some(id) = check_restore(database, latest, None).await? {
            tracing::warn!(hold_id = %id, "database is held after a restore");
            return Ok(Some(RestoreBlock::Held));
        }
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let late = self
            .parts
            .get::<DeletionLate>()
            .context("missing DeletionLate")?;
        self.jobs.extend(lorebay_storage::jobs(
            blobs.clone(),
            erasure,
            root,
            clock.clone(),
            (&storage, late),
        ));
        if let Some(marks) = marks {
            let interval = self
                .parts
                .get::<RestoreMarkEvery>()
                .context("missing restore mark interval")?;
            self.jobs.push(marks.job(clock, interval.0));
        }
        check_server_jobs(&self.jobs)?;
        Ok(None)
    }

    /// Waits for the library, which the digest reads its requests from.
    fn build_notification_jobs(&mut self) -> Result<()> {
        let bus = self
            .parts
            .get::<Arc<dyn LiveBus>>()
            .context("missing LiveBus")?;
        let directory = self
            .parts
            .get::<Arc<dyn RecipientDirectory>>()
            .context("missing RecipientDirectory")?;
        self.jobs
            .extend(notification_jobs(&self.parts, &bus, &directory)?);
        check_server_jobs(&self.jobs)
    }

    fn check_users_file_wiring(&self) -> Result<()> {
        if self.config.users_file.is_none() {
            return Ok(());
        }
        anyhow::ensure!(
            !self.custom_account_store,
            "users_file cannot be combined with a custom account_store"
        );
        anyhow::ensure!(
            self.users_file_accounts.is_some(),
            "users_file requires a host account map from users_file_accounts"
        );
        Ok(())
    }

    async fn load_account_store(&mut self) -> Result<()> {
        let Some(path) = &self.config.users_file else {
            let store = self
                .parts
                .get::<Arc<dyn AccountStore>>()
                .unwrap_or_else(default_account_store);
            if let Some(accounts) = store.clone().database_accounts() {
                let notifier = self
                    .parts
                    .get::<Arc<dyn Notifier>>()
                    .context("missing Notifier")?;
                if notifier.capabilities().offers_email(EmailClass::Security) {
                    let bases = self.parts.get::<Bases>().context("missing Bases")?;
                    let catalogs = self
                        .parts
                        .get::<Arc<Catalogs>>()
                        .context("missing Catalogs")?;
                    accounts.bind_mail(Arc::new(ServerAccountMail {
                        notifier,
                        web_base: bases.web.clone(),
                        catalogs,
                    }))?;
                }
                self.parts.insert(accounts);
            }
            self.parts.insert(store);
            return Ok(());
        };
        let accounts = self.load_users_file_accounts(path).await?;
        let store: Arc<dyn AccountStore> = accounts.clone();
        self.parts.insert(store);
        self.parts.insert(accounts);
        Ok(())
    }

    async fn load_users_file_accounts(&self, path: &Path) -> Result<Arc<UsersFileAccounts>> {
        let map = self
            .users_file_accounts
            .clone()
            .context("users_file requires a host account map from users_file_accounts")?;
        let mut accounts =
            UsersFileAccounts::load(path, self.config.org.slug_or_default(), map).await?;
        for admin in &self.config.server_admins {
            anyhow::ensure!(
                accounts.add_admin(&admin.username, &admin.name),
                "Server admin {} ({}) is not in users_file {}",
                admin.name,
                admin.username,
                path.display()
            );
        }
        Ok(Arc::new(accounts))
    }

    async fn set_up_accounts(&mut self, state: &AppState) -> Result<()> {
        self.sync_users(state).await?;
        self.set_up_server_admins(state).await?;
        if let Some(hook) = self.accounts_hook.take() {
            hook(AuthState::from_ref(state)).await?;
        }
        Ok(())
    }

    async fn sync_users(&mut self, state: &AppState) -> Result<()> {
        if self.config.users_file.is_some() {
            let auth = AuthState::from_ref(state);
            let accounts = self
                .parts
                .get::<Arc<UsersFileAccounts>>()
                .context("missing UsersFileAccounts")?;
            let id = auth
                .org_tenant
                .get()
                .context("users_file requires an org from the org directory")?;
            accounts.apply(&auth, id).await?;
        }
        Ok(())
    }

    /// On database accounts the start makes the configured Server admins and their way in.
    async fn set_up_server_admins(&self, state: &AppState) -> Result<()> {
        let auth = AuthState::from_ref(state);
        server_admins::forget_withdrawn_resets(&auth.database, &self.config.resets).await?;
        let store = self
            .parts
            .get::<Arc<dyn AccountStore>>()
            .context("missing AccountStore")?;
        if store.database_accounts().is_none() || self.config.server_admins.is_empty() {
            return Ok(());
        }
        let Some(org) = auth.org_tenant.get() else {
            return Ok(());
        };
        let map = self
            .users_file_accounts
            .as_deref()
            .context("server_admins requires a host account map from users_file_accounts")?;
        server_admins::set_up(&auth, &self.config, map, org).await
    }

    async fn migrate(&mut self) -> Result<DatabaseOptions> {
        let options = self
            .parts
            .get::<DatabaseOptions>()
            .context("missing database_url")?;
        let migrations = options
            .connect_for_migrations()
            .await
            .context("could not open database selected by database_url")?;
        let migrated = migrate(&migrations, OssMigrator, take(&mut self.migrations)).await;
        migrations
            .close()
            .await
            .context("could not close migration connection")?;
        migrated.map_err(migration_failure)?;
        Ok(options)
    }

    fn configured_library_settings(&self) -> Result<LibrarySettings> {
        let bases = self.parts.get::<Bases>().context("missing Bases")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing message catalogs")?;
        let mut settings = library_settings(&bases, &self.mcp_server_name, catalogs);
        settings.relay_copy_email = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?
            .capabilities()
            .offers_email(EmailClass::Transactional);
        settings.preview_kinds = self
            .parts
            .get::<Arc<dyn PreviewRenderer>>()
            .context("missing PreviewRenderer")?
            .kinds();
        settings.render_source_url = self.config.previews.render_source_url.clone();
        settings.docs_url = self
            .config
            .docs_url_enabled()
            .map(|value| {
                parse_docs_url(value).context("docs_url must be an HTTP or HTTPS URL with a host")
            })
            .transpose()?;
        settings.request_kinds = RequestKinds::from(self.request_kinds.clone());
        settings.widget_kinds = WidgetKinds::from(self.widget_kinds.clone());
        settings
            .control_operations
            .0
            .extend(lorebay_auth::agent_control_operations(&self.parts)?);
        settings
            .control_operations
            .0
            .extend(lorebay_auth::person_control_operations(&self.parts)?);
        settings
            .control_operations
            .0
            .push(lorebay_auth::add_person_control_operation(&self.parts)?);
        settings
            .control_operations
            .0
            .extend(lorebay_auth::token_control_operations(&self.parts)?);
        settings.core = self
            .parts
            .get::<lorebay_core::Settings>()
            .context("missing core Settings")?;
        settings.server_words = self
            .parts
            .get::<ServerWords>()
            .context("missing ServerWords")?;
        settings.released = self.parts.get::<Released>().unwrap_or(settings.released);
        settings.decision_pages = decision_pages(self.serves_pages, &settings.released);
        Ok(settings)
    }

    async fn prepare_operator_parts(&mut self, database: &Database) -> Result<Bases> {
        let bases = self.prepare_operator_base(database).await?;
        let blobs = self
            .parts
            .get::<Arc<dyn BlobStore>>()
            .context("missing BlobStore")?;
        let erasure = self
            .parts
            .get::<ErasureRegistry>()
            .context("missing ErasureRegistry")?;
        reapply_journal(database, blobs.as_ref(), &erasure)
            .await
            .context("could not re-apply the erasure journal")?;
        restore::ensure_not_held(&self.config.storage, &self.parts, database).await?;
        register_log_positions(&self.parts, database).await?;
        self.parts.insert(OrgTenant::default());
        self.open_library(database).await?;
        Ok(bases)
    }

    async fn prepare_operator_base(&mut self, database: &Database) -> Result<Bases> {
        let (released, _) = released(&self.config, self.surfaces);
        self.register_notification_types(&released)?;
        self.parts.insert(released);
        let catalogs = catalogs(self.host_catalogs).with_default(&self.config.default_language);
        self.parts.insert(Arc::new(catalogs));
        if self.parts.get::<Arc<dyn Notifier>>().is_none() {
            self.load_email()?;
        }
        let bases = resolve_bases(&self.config.bases)?;
        self.parts.insert(bases.clone());
        self.parts
            .insert(default_preview_renderer(&self.config.previews)?);
        let store = self
            .parts
            .get::<Arc<dyn AccountStore>>()
            .unwrap_or_else(default_account_store);
        self.parts.insert(store);
        let storage = self
            .parts
            .get::<lorebay_storage::Settings>()
            .context("missing storage Settings")?;
        let blobs = default_blob_store(&self.config.storage, &storage)
            .await
            .context("could not open the blob store selected by storage.blob_store")?;
        self.parts.insert(blobs);
        self.parts.insert(database.clone());
        self.parts.insert(database.connection().clone());
        insert_rate_limit_store(&mut self.parts, database)?;
        self.prepare_live(database).await?;
        Ok(bases)
    }

    async fn run_account_close(
        &mut self,
        database: &Database,
        account: &str,
        (args, help_email, notifier): ((String, String, String, String), String, Arc<dyn Notifier>),
    ) -> Result<String> {
        let bases = self.prepare_operator_parts(database).await?;
        let hash_key = self.identity_hash_key()?;
        let library = self
            .parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let auth_settings = self
            .parts
            .get::<lorebay_auth::Settings>()
            .context("missing auth Settings")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        let deps = CloseDeps {
            database,
            library: &library,
            hash_key: &hash_key,
            clock: clock.as_ref(),
            notifier: notifier.as_ref(),
            help_email: &help_email,
            operator_wait: auth_settings.operator_wait,
            web_base: &bases.web,
            catalogs: catalogs.as_ref(),
        };
        operator::close_account(deps, account, args).await
    }

    fn identity_hash_key(&self) -> Result<HashKey> {
        HashKey::from_hex(
            self.config
                .identity
                .hash_key
                .as_ref()
                .context("missing identity.hash_key")?
                .expose(),
        )
        .map_err(Into::into)
    }

    async fn run_act_finish(
        &mut self,
        database: &Database,
        args: (Uuid, String, String),
    ) -> Result<String> {
        let bases = self.prepare_operator_parts(database).await?;
        let auth = lorebay_auth::state(&self.parts)?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        operator::finish_act(
            FinishDeps {
                database,
                auth: &auth,
                clock: auth.clock.as_ref(),
                notifier: notifier.as_ref(),
                help_email: self.config.help_email.as_deref(),
                web_base: &bases.web,
                catalogs: catalogs.as_ref(),
                hooks: &self.operator_hooks,
                bootstrap_org: self.config.org.bootstrap,
            },
            args,
        )
        .await
    }

    async fn run_org_delete(
        &mut self,
        database: &Database,
        org: &str,
        args: (String, String),
        help_email: String,
    ) -> Result<String> {
        let bases = self.prepare_operator_parts(database).await?;
        let auth = lorebay_auth::state(&self.parts)?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        operator::start_delete(
            FinishDeps {
                database,
                auth: &auth,
                clock: auth.clock.as_ref(),
                notifier: notifier.as_ref(),
                help_email: Some(&help_email),
                web_base: &bases.web,
                catalogs: catalogs.as_ref(),
                hooks: &self.operator_hooks,
                bootstrap_org: self.config.org.bootstrap,
            },
            org,
            args,
        )
        .await
    }

    async fn run_org_owner(
        &mut self,
        database: &Database,
        target: (&str, &str),
        args: (String, String, String, String),
        help_email: String,
    ) -> Result<String> {
        let bases = self.prepare_operator_parts(database).await?;
        let auth = lorebay_auth::state(&self.parts)?;
        let hash_key = self.identity_hash_key()?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        operator::start_owner(
            FinishDeps {
                database,
                auth: &auth,
                clock: auth.clock.as_ref(),
                notifier: notifier.as_ref(),
                help_email: Some(&help_email),
                web_base: &bases.web,
                catalogs: catalogs.as_ref(),
                hooks: &self.operator_hooks,
                bootstrap_org: self.config.org.bootstrap,
            },
            target,
            &hash_key,
            args,
        )
        .await
    }

    async fn run_account_export(
        &mut self,
        database: &Database,
        cmd: ExportCommand,
    ) -> Result<String> {
        let bases = self.prepare_operator_parts(database).await?;
        let library = self
            .parts
            .get::<LibraryState>()
            .context("missing LibraryState")?;
        let hash_key = HashKey::from_hex(
            self.config
                .identity
                .hash_key
                .as_ref()
                .context("missing identity.hash_key")?
                .expose(),
        )?;
        let clock = self
            .parts
            .get::<Arc<dyn Clock>>()
            .context("missing Clock")?;
        let notifier = self
            .parts
            .get::<Arc<dyn Notifier>>()
            .context("missing Notifier")?;
        let emails = self
            .parts
            .get::<EmailSettings>()
            .context("missing EmailSettings")?;
        let limits = self
            .parts
            .get::<OperatorLimits>()
            .context("missing OperatorLimits")?;
        let catalogs = self
            .parts
            .get::<Arc<Catalogs>>()
            .context("missing Catalogs")?;
        let deps = ExportDeps {
            database,
            library: &library,
            hash_key: &hash_key,
            clock: clock.as_ref(),
            notifier: notifier.as_ref(),
            emails: &emails,
            limits,
            web_base: &bases.web,
            catalogs: catalogs.as_ref(),
            hooks: &self.operator_hooks,
        };
        operator::export_account(deps, cmd).await
    }

    async fn open_library(&mut self, database: &Database) -> Result<()> {
        if let Some(hook) = &self.operator_hooks.org_objectors {
            self.parts.insert(hook.clone());
        }
        let org_tenant = self.parts.get::<OrgTenant>().context("missing OrgTenant")?;
        let identity = Arc::new(
            Identity::new(
                &self.config.identity,
                self.parts
                    .get::<Bases>()
                    .context("missing Bases")?
                    .api
                    .as_str(),
                &self.parts,
                org_tenant,
            )
            .await?,
        );
        self.parts.insert(identity);
        self.parts.insert(token_verifier(&self.parts)?);
        let settings = self
            .parts
            .get::<LibrarySettings>()
            .context("missing LibrarySettings")?;
        let library = library_state(settings, database, &self.parts)?;
        let shared_library = Arc::new(library.clone());
        if let Some(accounts) = self.parts.get::<Arc<DatabaseAccounts>>() {
            accounts.bind_library(&shared_library)?;
        }
        if let Some(hook) = self.library_hook.take() {
            hook(&shared_library)?;
        }
        self.parts.insert(shared_library);
        self.parts.insert(library);
        Ok(())
    }
}

enum Prechecked {
    Close {
        args: (String, String, String, String),
        help_email: String,
        notifier: Arc<dyn Notifier>,
    },
    Decide((Uuid, String, String)),
    Message {
        args: PreparedMessage,
        help_email: String,
        notifier: Arc<dyn Notifier>,
    },
    OrgDelete {
        args: (String, String),
        help_email: String,
        notifier: Arc<dyn Notifier>,
    },
    OrgOwner {
        args: (String, String, String, String),
        help_email: String,
        notifier: Arc<dyn Notifier>,
    },
}

type AccountsHook = Box<dyn FnOnce(AuthState) -> BoxFuture<'static, Result<()>> + Send + Sync>;
type Initializer = Box<dyn FnOnce(&AppState) -> Result<()> + Send + Sync>;
type LibraryHook = Box<dyn FnOnce(&Arc<LibraryState>) -> Result<()> + Send + Sync>;

fn decision_pages(serves_pages: bool, released: &Released) -> DecisionPages {
    let web = serves_pages && released.contains(Surface("web"));
    DecisionPages::builder()
        .space(web && released.contains(Surface("space_pages")))
        .inbox(web && released.contains(INBOX_SURFACE))
        .step_up(
            web && released.contains(STEP_UP_SURFACE) && released.contains(SHORT_LINKS_SURFACE),
        )
        .build()
}

/// Uses the server role when the server provisions admins from a users file.
fn default_server_words(config: &ServerConfig) -> ServerWords {
    if config.users_file.is_none() || config.server_admins.is_empty() {
        return ServerWords::default();
    }
    ServerWords::default().entry(ServerWordPlace::DepartedSponsorBringBack, |input| {
        Some(
            message!(
                messages,
                "server-departed-sponsor-bring-back",
                sponsor = Value::Text(input.sponsor.clone()),
            )
            .english(),
        )
    })
}

fn insert_sections(parts: &mut Parts, config: &ServerConfig) {
    parts.insert(config.identity.clone());
    parts.insert(config.bot_check.clone());
    parts.insert(config.core.clone());
    parts.insert(config.http.clone());
    parts.insert(config.jobs.clone());
    parts.insert(config.live.clone());
    parts.insert(config.notifications.clone());
    parts.insert(config.previews.clone());
    parts.insert(config.org.clone());
    parts.insert(config.notifier.clone());
    parts.insert(config.storage.clone());
}

const DEFAULT_EDITION: &str = "self-hosted";
const DEFAULT_MCP_SERVER_NAME: &str = "Lorebay";

async fn serve_until_shutdown(
    (listeners, addresses): (ServerListeners, BoundAddresses),
    routers: Routers,
    ready: Arc<AtomicBool>,
    jobs: Option<RunningJobs>,
    shutdown: (
        impl Future<Output = Result<()>> + Send,
        CancellationToken,
        ServerLimits,
        HttpSettings,
    ),
) -> Result<()> {
    let (shutdown, hub_stop, limits, http) = shutdown;
    let (stop, stopped) = watch::channel(false);
    addresses.log();
    let server = listeners.serve(routers, stopped, http);
    tokio::pin!(server);
    if ready.load(Ordering::Acquire) {
        tracing::info!("ready");
    }
    let shutdown_outcome = tokio::select! {
        biased;
        outcome = shutdown => outcome,
        result = &mut server => {
            ready.store(false, Ordering::Release);
            hub_stop.cancel();
            stop_jobs(jobs, limits.shutdown_time).await;
            return result;
        },
    };
    ready.store(false, Ordering::Release);
    let shutdown_started = Instant::now();
    tracing::info!("shutdown begun; readiness disabled");
    let deadline = shutdown_started + limits.shutdown_time;
    let drain_server = async {
        tokio::select! {
            result = &mut server => {
                hub_stop.cancel();
                return result;
            }
            () = sleep(limits.shutdown_drain) => {},
        }
        let _ = stop.send(true);
        hub_stop.cancel();
        server.await
    };
    // Keep a listener failure even if jobs run past the shared deadline.
    let (drained, stopped) = tokio::join!(
        timeout_at(deadline, drain_server),
        timeout_at(deadline, finish_jobs(jobs)),
    );
    let deadline_reached = drained.is_err() || stopped.is_err();
    if deadline_reached {
        tracing::warn!("shutdown deadline reached; closing remaining connections and jobs");
    }
    drained.unwrap_or(Ok(()))?;
    let drain_ms = u64::try_from(shutdown_started.elapsed().as_millis()).unwrap_or(u64::MAX);
    tracing::info!(drain_ms, deadline_reached, "stopped");
    shutdown_outcome
}

async fn shutdown_ready(shutdown: Pin<&mut (impl Future<Output = ()> + Send)>) -> bool {
    tokio::select! {
        biased;
        () = shutdown => true,
        () = ready(()) => false,
    }
}

async fn finish_jobs(jobs: Option<RunningJobs>) {
    if let Some(jobs) = jobs {
        jobs.stop().await;
    }
}

async fn stop_jobs(jobs: Option<RunningJobs>, limit: Duration) {
    if timeout(limit, finish_jobs(jobs)).await.is_err() {
        tracing::warn!("shutdown deadline reached; stopping remaining jobs");
    }
}

fn job_leases(
    config: &ServerConfig,
    limits: &lorebay_jobs::JobLimits,
) -> Result<Arc<dyn JobLeases>> {
    Ok(match config.jobs.leases {
        LeaseBackend::InProcess => Arc::new(InProcessLeases::default()),
        LeaseBackend::Postgres => Arc::new(
            PostgresLeases::new(
                config
                    .database_url
                    .clone()
                    .context("missing database_url")?,
            )
            .with_session_time(limits.lease_session_time()),
        ),
    })
}

fn migration_failure(error: MigrateError) -> Error {
    match error {
        MigrateError::ChangesOssTable { table } => {
            ServerError::HostMigrationChangesOssTable { table }.into()
        }
        MigrateError::ForeignKeyIntoOssTable { table, oss_table } => {
            ServerError::HostForeignKeyIntoOssTable { table, oss_table }.into()
        }
        MigrateError::Failed(error) if error.downcast_ref::<MigrationRefusal>().is_some() => error,
        MigrateError::Failed(error) => {
            error.context("could not migrate database selected by database_url")
        }
    }
}

fn purge_failure(error: StorageError) -> Error {
    match error {
        StorageError::DuplicatePurgeFunction {
            scope_kind,
            cause,
            name,
        } => ServerError::DuplicatePurgeFunction {
            scope_kind,
            cause,
            name,
        }
        .into(),
        error => error.into(),
    }
}

fn insert_rate_limit_store(parts: &mut Parts, database: &Database) -> Result<()> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let store: Arc<dyn RateLimitStore> =
        if database.connection().get_database_backend() == DbBackend::Postgres {
            Arc::new(DatabaseRateLimitStore::new(database.clone(), clock))
        } else {
            Arc::new(MemoryRateLimitStore::new(clock))
        };
    parts.insert(store);
    Ok(())
}

/// Saves each log consumer's first position before the server's first write and before any job role starts.
async fn register_log_positions(parts: &Parts, database: &Database) -> Result<()> {
    let consumers = parts
        .get::<Vec<Arc<dyn ChangeConsumer>>>()
        .context("missing change consumers")?;
    register_positions(database, &consumers).await?;
    Ok(())
}

fn allowlist_message(change: AllowlistChange, changed: bool, address: &str) -> String {
    let address = address.trim().to_lowercase();
    match (change, changed) {
        (AllowlistChange::Add, true) => format!("Added {address} to the sign-up allowlist."),
        (AllowlistChange::Add, false) => {
            format!("{address} was already on the sign-up allowlist.")
        }
        (AllowlistChange::Remove, true) => {
            format!("Removed {address} from the sign-up allowlist.")
        }
        (AllowlistChange::Remove, false) => {
            format!("{address} was not on the sign-up allowlist.")
        }
    }
}
