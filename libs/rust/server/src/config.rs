use std::collections::{BTreeMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use lorebay_auth::{AgentSignInTimers, normalized_address};
use lorebay_config::{
    Checked, Checks, Group, Loaded, SectionSources, SectionsError, comma_list, load_sections,
};
use lorebay_core::{TENANT_NAME_MAX_CHARS, TENANT_SLUG_MAX_BYTES, TenantSlug};
use lorebay_database::{Backend, DatabaseOptions};
use lorebay_http::{HttpLimits, HttpSettings};
use lorebay_jobs::{JobLimits, LeaseBackend, ProcessRole};
use lorebay_live::LiveBusBackend;
use lorebay_messages::{Catalogs, Locale};
use lorebay_notifications::EmailSettings;
use lorebay_types::{Bases, HashKey, Parts, Secret, parse_http_origin};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Url;

use crate::agents::FeedToolLimits;
use crate::capacity::ServerLimits;
use crate::history::BuiltHistory;
use crate::preview_grants::{DEFAULT_TAB_RENEWED_EVERY, TAB_RENEWED_EVERY_RANGE, TabRenewedEvery};
use crate::{Agents, Capacity, History, Timers, bases, catalogs};

/// Persistence, public surface bases, upload settings and each crate's config section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ServerConfig {
    /// Creates missing parents with mode 0700; holds signing keys and local files.
    #[builder(default = PathBuf::from(DEFAULT_DATA_DIRECTORY))]
    pub data_directory: PathBuf,
    /// Required SQLite or Postgres connection URL; never included in diagnostic output.
    pub database_url: Option<Secret<String>>,
    #[builder(default = DEFAULT_BIND)]
    /// Public listener address; port 0 picks a free port.
    pub listen_address: SocketAddr,
    /// Required by `run` for the Internal listener, including work-only health probes.
    pub internal_listen_address: Option<SocketAddr>,
    /// Required by `run` when the work role opens the Render listener.
    pub render_listen_address: Option<SocketAddr>,
    /// One role alone needs Postgres and the `postgres` job leases.
    #[builder(default = vec![ProcessRole::Serve, ProcessRole::Work])]
    #[serde(deserialize_with = "process_roles")]
    pub roles: Vec<ProcessRole>,
    /// Canonical public addresses, resolved and checked before startup effects.
    pub bases: BasesConfig,
    /// Optional HTTP(S) origin for Public web fallback; no forwarding when absent.
    pub web_process_url: Option<String>,
    /// Address "Email us" writes to; discovery gives it to anyone who reaches the server.
    pub help_email: Option<String>,
    /// An offered language; discovery gives it to the pages of someone whose browser asks for none.
    #[builder(default = DEFAULT_LANGUAGE.to_owned())]
    pub default_language: String,
    /// None uses an empty user list; a path loads a nonempty YAML or JSON users file.
    pub users_file: Option<PathBuf>,
    /// People each start joins or promotes as org admins; database accounts are made as needed.
    pub server_admins: Vec<ServerAdmin>,
    /// Usernames of Server admins whose password and sign-ins the next start resets, once each.
    #[serde(deserialize_with = "comma_list")]
    pub resets: Vec<String>,
    /// Whether each Server admin holds reach into every space; a Host applies it.
    pub reach: bool,
    pub audit: bool,
    #[serde(deserialize_with = "release_overrides")]
    pub release: BTreeMap<String, bool>,
    pub identity: lorebay_auth::Config,
    /// How long people and command lines stay signed in, and the limits on signing in.
    pub sign_in: lorebay_auth::SignInConfig,
    pub bot_check: lorebay_auth::BotCheckConfig,
    pub core: lorebay_core::Config,
    /// How much the server takes on at once, and how long it gives each thing.
    pub capacity: Capacity,
    pub http: lorebay_http::Config,
    pub jobs: lorebay_jobs::Config,
    /// How long tasks and goals wait, and how many are shown.
    pub tasks: lorebay_core::TasksConfig,
    /// How long requests wait, and how many are shown.
    pub requests: lorebay_core::RequestsConfig,
    /// How fast agents may work, how many tools a person connects, and how much an agent is shown.
    pub agents: Agents,
    /// How long each record is kept.
    pub history: History,
    pub timers: Timers,
    pub live: lorebay_live::Config,
    pub notifications: lorebay_notifications::Config,
    pub notifier: lorebay_notifications::NotifierConfig,
    /// How email is sent.
    pub emails: lorebay_notifications::EmailsConfig,
    pub previews: lorebay_renderer::Config,
    pub org: OrgConfig,
    pub telemetry: lorebay_telemetry::Config,
    pub storage: lorebay_storage::Config,
}

/// One Server admin named in configuration.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ServerAdmin {
    pub name: String,
    pub username: String,
}

/// Omitted API and MCP bases derive from the web origin; previews stay on web.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct BasesConfig {
    pub web: Option<String>,
    pub api: Option<String>,
    pub mcp: Option<String>,
    pub previews: Option<String>,
}

impl BasesConfig {
    /// Resolves defaults and refuses invalid or overlapping surface bases.
    pub fn resolve(&self) -> Result<Bases, SectionsError> {
        bases::resolve(self)
    }
}

/// Bootstrap org, "Our organization" at `team` by default; a changed name or slug renames it at startup.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct OrgConfig {
    pub name: Option<String>,
    pub slug: Option<String>,
    #[serde(default = "bootstrap_enabled")]
    #[builder(default = true)]
    pub bootstrap: bool,
}

impl Default for OrgConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl OrgConfig {
    /// Configured name, or the default when absent.
    pub fn name_or_default(&self) -> &str {
        self.name.as_deref().unwrap_or(DEFAULT_ORG_NAME)
    }

    /// Configured slug, or team when absent.
    pub fn slug_or_default(&self) -> &str {
        self.slug.as_deref().unwrap_or(DEFAULT_ORG_SLUG)
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ServerConfig {
    /// Loads defaults, JSON, dotenv and environment, then checks the resulting configuration.
    pub fn load(sources: &SectionSources) -> Result<Self, SectionsError> {
        let loaded: Loaded<Self> = load_sections(sources)?;
        let mut checks = Checks::new(loaded.unknown);
        loaded.settings.check(&mut checks.root());
        checks.finish()?;
        Ok(loaded.settings)
    }

    /// Checks startup settings through `group`, reporting every problem without revealing secrets.
    pub fn check(&self, group: &mut Group<'_>) {
        self.check_parts(group, &catalogs(None));
    }

    /// The checked `capacity.advanced.readiness_timeout`, for `readiness`.
    pub fn readiness_timeout(&self) -> Duration {
        let mut checks = Checks::new(Vec::new());
        let mut root = checks.root();
        let (http, _) = self.capacity.http().check(&mut root.group("capacity"));
        http.readiness_timeout
    }

    /// Runs `check`, returning the settings each crate built.
    pub(crate) fn check_parts(&self, group: &mut Group<'_>, catalogs: &Catalogs) -> Built {
        let (http, request_timeout) = self.capacity.http().check(&mut group.group("capacity"));
        let (database, write_time) = DatabaseOptions::check(
            self.database_url.as_ref(),
            &self.capacity.database(),
            &request_timeout,
            group,
        );
        let (storage, storage_timeout, provider_timeout) = self
            .capacity
            .storage()
            .check(http.limits.retry_busy, &mut group.group("capacity"));
        let jobs = self.capacity.jobs().check(
            &write_time,
            &storage_timeout,
            &provider_timeout,
            &mut group.group("capacity"),
        );
        let (mut core, event_poll) = self.check_core(group, write_time.value, &http);
        let live = self.check_live(group, &write_time, &event_poll);
        let emails = self.check_emails(group);
        let mut identity = self.check_identity(group, &http, &storage);
        let mcp = self.capacity.mcp().check(&mut group.group("capacity"));
        let server = self.capacity.check_server(&mut group.group("capacity"));
        let history = self
            .history
            .check(&mut group.group("history"), &mut core, &mut identity);
        core.viewers_asked = live.viewers_asked;
        self.http.check(&mut group.group("http"));
        let agent_timers = self.check_agents_and_sign_in(group, &history, &mut core, &mut identity);
        let feed_limits = self.agents.check_feed(&mut group.group("agents"));
        self.telemetry.check(&mut group.group("telemetry"));
        self.check_org(&mut group.group("org"));
        if self.roles.is_empty() {
            group.refuse("roles", "serve, work, or both");
        }
        if let Some(database) = &database {
            self.check_process_layout(database.backend(), group);
        }
        self.check_host_paths_and_admins(group);
        self.check_bases_and_origins(group);
        let tab_renewed_every = self.check_previews(&mut group.group("previews"));
        self.check_default_language(catalogs, group);
        let mut limits = http.limits;
        limits.write_replay = history.write_replay;
        Built {
            agent_timers,
            core,
            database,
            emails,
            feed_limits,
            history,
            http: limits,
            identity,
            jobs,
            live,
            mcp,
            server,
            storage,
            tab_renewed_every,
        }
    }

    fn check_live(
        &self,
        group: &mut Group<'_>,
        write_time: &Checked<Duration>,
        event_poll: &Checked<Duration>,
    ) -> lorebay_live::Settings {
        let mut live = self
            .live
            .check(&mut group.group("live"), write_time, event_poll);
        self.capacity
            .live()
            .check_paces(&mut group.group("capacity"), &mut live);
        live
    }

    fn check_emails(&self, group: &mut Group<'_>) -> EmailSettings {
        let mut emails = self.emails.check(&mut group.group("emails"));
        self.capacity
            .notifications()
            .check_paces(&mut group.group("capacity"), &mut emails);
        emails
    }

    fn check_agents_and_sign_in(
        &self,
        group: &mut Group<'_>,
        history: &BuiltHistory,
        core: &mut lorebay_core::Settings,
        identity: &mut lorebay_auth::Settings,
    ) -> AgentSignInTimers {
        let mut agents = group.group("agents");
        let (agent_timers, disconnect) =
            self.agents
                .auth()
                .check(&mut agents, &history.ended_sign_ins, identity);
        core.agents = self.agents.core().check(&mut agents);
        let sign_in = &mut group.group("sign_in");
        self.sign_in
            .check(sign_in, &disconnect, &history.ended_sessions, identity);
        agent_timers
    }

    /// Core's section, with the numbers other sections give it.
    fn check_core(
        &self,
        group: &mut Group<'_>,
        write_time: Duration,
        http: &HttpSettings,
    ) -> (lorebay_core::Settings, Checked<Duration>) {
        let mut core = self.core.check(&mut group.group("core"));
        core.tasks = self.tasks.check(&mut group.group("tasks"));
        core.requests = self.requests.check(&mut group.group("requests"));
        core.write_time = write_time;
        core.quick_request_timeout = http.quick_request_timeout;
        core.pages = http.limits.pages;
        let event_poll = self
            .capacity
            .core()
            .check(&mut group.group("capacity"), &mut core);
        (core, event_poll)
    }

    /// Auth's section, with the capacity numbers other sections give it.
    fn check_identity(
        &self,
        group: &mut Group<'_>,
        http: &HttpSettings,
        storage: &lorebay_storage::Settings,
    ) -> lorebay_auth::Settings {
        let mut identity = self.identity.check(&mut group.group("identity"));
        self.capacity
            .auth()
            .check(&mut group.group("capacity"), &mut identity);
        identity.quick_request_timeout = http.quick_request_timeout;
        identity.storage_timeout = storage.storage_timeout;
        identity.provider_timeout = storage.provider_timeout;
        identity
    }

    pub(crate) fn check_listeners(&self, group: &mut Group<'_>) {
        if self.internal_listen_address.is_none() {
            group.refuse("internal_listen_address", "an IP address and port");
        }
        if self.roles.contains(&ProcessRole::Work) && self.render_listen_address.is_none() {
            group.refuse("render_listen_address", "an IP address and port");
        }
    }

    pub(crate) fn web_process_origin(&self) -> Result<Option<Url>, SectionsError> {
        self.web_process_url
            .as_deref()
            .map(|value| {
                parse_http_origin(value).ok_or_else(|| {
                    invalid(
                        "web_process_url",
                        "expected an HTTP(S) origin without credentials, path, query or fragment",
                    )
                })
            })
            .transpose()
    }

    fn check_host_paths_and_admins(&self, group: &mut Group<'_>) {
        if self.data_directory.as_os_str().is_empty() {
            group.refuse("data_directory", "a nonempty directory path");
        }
        if self
            .users_file
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            group.refuse("users_file", "a nonempty file path");
        } else if !self.org.bootstrap && self.users_file.is_some() {
            group.refuse("users_file", "only when org.bootstrap is true");
        }
        if self.server_admins.iter().any(|admin| {
            [&admin.name, &admin.username]
                .into_iter()
                .any(|value| value.is_empty() || value.trim() != value || value.contains('\0'))
        }) {
            group.refuse(
                "server_admins",
                "each Server admin with a name and username without surrounding spaces",
            );
        }
        let mut usernames = HashSet::new();
        if !self
            .server_admins
            .iter()
            .all(|admin| usernames.insert(&admin.username))
        {
            group.refuse("server_admins", "each username once");
        }
        if self
            .resets
            .iter()
            .any(|value| value.is_empty() || value.trim() != value || value.contains('\0'))
        {
            group.refuse("resets", "each username without surrounding spaces");
        }
    }

    fn check_bases_and_origins(&self, group: &mut Group<'_>) {
        bases::check(&self.bases, &mut group.group("bases"));
        if let Some(value) = &self.web_process_url
            && parse_http_origin(value).is_none()
        {
            group.refuse(
                "web_process_url",
                "an HTTP(S) origin without credentials, path, query or fragment",
            );
        }
        if self.help_email.as_deref().is_some_and(|address| {
            address.trim() != address || normalized_address(address).is_none()
        }) {
            group.refuse("help_email", "an email address");
        }
    }

    fn check_default_language(&self, catalogs: &Catalogs, group: &mut Group<'_>) {
        let offered: Vec<&str> = catalogs
            .offered()
            .iter()
            .copied()
            .map(Locale::as_str)
            .collect();
        if !offered.contains(&self.default_language.as_str()) {
            let allowed = format!("an offered language ({})", offered.join(", "));
            group.refuse("default_language", allowed);
        }
    }

    fn check_process_layout(&self, backend: Backend, group: &mut Group<'_>) {
        if self.roles.is_empty()
            || (self.roles.contains(&ProcessRole::Serve) && self.roles.contains(&ProcessRole::Work))
        {
            return;
        }
        match backend {
            Backend::Sqlite => {
                group.refuse(
                    "roles",
                    "both serve and work on SQLite; splitting them needs Postgres",
                );
            }
            Backend::Postgres => {
                if self.jobs.leases == LeaseBackend::InProcess {
                    group.group("jobs").refuse(
                        "leases",
                        "postgres for a single-role process; in_process needs both roles",
                    );
                }
                if self.live.bus == LiveBusBackend::InProcess {
                    group
                        .group("live")
                        .refuse("bus", "postgres for a single-role process");
                }
            }
        }
    }

    fn check_org(&self, group: &mut Group<'_>) {
        let slug_reason = format!(
            "a nonreserved slug of 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, not shaped like an ID"
        );
        if let Some(slug) = &self.org.slug
            && TenantSlug::try_from(slug.clone()).is_err()
        {
            group.refuse("slug", slug_reason);
        }
        match &self.org.name {
            Some(name) if name.trim().is_empty() => {
                group.refuse("name", "a nonempty organization name");
            }
            Some(name) if name.chars().count() > TENANT_NAME_MAX_CHARS => {
                group.refuse(
                    "name",
                    format!("at most {TENANT_NAME_MAX_CHARS} characters"),
                );
            }
            _ => {}
        }
    }

    fn check_previews(&self, group: &mut Group<'_>) -> TabRenewedEvery {
        self.previews.check(group);
        for (key, value) in [
            ("grant_key", &self.previews.grant_key),
            ("grant_key_previous", &self.previews.grant_key_previous),
        ] {
            if let Some(secret) = value
                && HashKey::from_hex(secret.expose()).is_err()
            {
                group.refuse(key, "64 lowercase hexadecimal characters");
            }
        }
        let every = group.duration(
            "tab_renewed_every",
            self.previews.tab_renewed_every.as_ref(),
            DEFAULT_TAB_RENEWED_EVERY,
            TAB_RENEWED_EVERY_RANGE,
        );
        TabRenewedEvery(every.value)
    }

    /// Gives the sidecar the Render listener's address to read from when `previews.render_source_url` is unset.
    pub(crate) fn fill_render_source(&mut self, render: SocketAddr) -> Result<(), SectionsError> {
        let previews = &mut self.previews;
        if previews.render_source_url.is_some() {
            return Ok(());
        }
        let key = "previews.render_source_url";
        // A wildcard names no host, so every render would fail against it.
        if previews.renderer_url.is_some() && render.ip().is_unspecified() {
            let reason = "required while the Render listener's address is a wildcard";
            return Err(invalid(key, reason));
        }
        let url = Url::parse(&format!("http://{render}"))
            .map_err(|error| invalid(key, error.to_string()))?;
        previews.render_source_url = Some(url);
        Ok(())
    }
}

/// What each crate built from its settings in one check.
#[derive(Debug)]
pub(crate) struct Built {
    agent_timers: AgentSignInTimers,
    core: lorebay_core::Settings,
    database: Option<DatabaseOptions>,
    emails: EmailSettings,
    feed_limits: FeedToolLimits,
    history: BuiltHistory,
    http: HttpLimits,
    identity: lorebay_auth::Settings,
    jobs: JobLimits,
    live: lorebay_live::Settings,
    mcp: lorebay_mcp::Settings,
    server: ServerLimits,
    storage: lorebay_storage::Settings,
    tab_renewed_every: TabRenewedEvery,
}

impl Built {
    pub(crate) fn insert_into(self, parts: &mut Parts) {
        parts.insert(self.agent_timers);
        parts.insert(self.core);
        // Unset only when the check refused `database_url`, which ends startup.
        if let Some(database) = self.database {
            parts.insert(database);
        }
        parts.insert(self.emails);
        parts.insert(self.feed_limits);
        self.history.insert_into(parts);
        parts.insert(self.http);
        parts.insert(self.identity);
        parts.insert(self.jobs);
        parts.insert(self.live);
        parts.insert(self.mcp);
        parts.insert(self.server);
        parts.insert(self.storage);
        parts.insert(self.tab_renewed_every);
    }
}

const DEFAULT_BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const DEFAULT_DATA_DIRECTORY: &str = "data";
const DEFAULT_LANGUAGE: &str = "en";
const DEFAULT_ORG_NAME: &str = "Our organization";
const DEFAULT_ORG_SLUG: &str = "team";

fn bootstrap_enabled() -> bool {
    true
}

fn process_roles<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ProcessRole>, D::Error> {
    comma_list::<D, String>(deserializer)?
        .into_iter()
        .map(|role| ProcessRole::deserialize(role.into_deserializer()))
        .collect()
}

fn invalid(key: impl Into<String>, reason: impl Into<String>) -> SectionsError {
    SectionsError::Invalid {
        key: key.into(),
        reason: reason.into(),
    }
}

#[derive(Deserialize)]
#[serde(try_from = "Value")]
struct ReleaseOverride(bool);

impl TryFrom<Value> for ReleaseOverride {
    type Error = &'static str;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::Bool(on) => Ok(Self(on)),
            Value::String(text) if text == "true" => Ok(Self(true)),
            Value::String(text) if text == "false" => Ok(Self(false)),
            _ => Err("expected true or false"),
        }
    }
}

fn release_overrides<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, bool>, D::Error> {
    BTreeMap::<String, ReleaseOverride>::deserialize(deserializer).map(|overrides| {
        overrides
            .into_iter()
            .map(|(name, on)| (name, on.0))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;

    const TEST_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn check_json(capacity: Value) -> Built {
        let directory = tempdir().unwrap();
        let file = directory.path().join("config.json");
        let database = directory.path().join("config.sqlite3");
        fs::write(
            &file,
            json!({
                "database_url": format!("sqlite://{}", database.display()),
                "identity": {"hash_key": TEST_HASH_KEY},
                "org": {"bootstrap": false},
                "capacity": capacity,
            })
            .to_string(),
        )
        .unwrap();
        let sources = SectionSources::builder()
            .env_prefix("LOREBAY")
            .json_file(Some(file))
            .build();
        let config = ServerConfig::load(&sources).unwrap();
        let mut checks = Checks::new(Vec::new());
        let built = config.check_parts(&mut checks.root(), &catalogs(None));
        checks.finish().unwrap();
        built
    }

    #[test]
    fn capacity_defaults_match_explicit_old_values_and_lease_session_time() {
        let omitted = check_json(json!({}));
        let explicit = check_json(json!({
            "advanced": {
                "paces": {
                    "task_times": "15s",
                    "request_reminders": "15s",
                    "goal_health": "15s",
                    "held_answers": "1s",
                    "run_budget": "20s",
                    "export_build": "1s",
                    "export_retry": "1m",
                    "preview_claim": "1s",
                    "preview_retry": "1s",
                    "event_poll": "500ms",
                    "event_wake": "100ms",
                    "event_wake_window": "1s",
                    "event_retry": "1s",
                    "account_changes": "30s",
                    "sign_in_clean_up": "5m",
                    "lease_round": "5s",
                    "lease_call": "5s",
                    "lease_stall": "10s",
                    "restart_first": "1s",
                    "restart_longest": "1m",
                    "outbox_check": "1s",
                    "outbox_drain": "100ms",
                    "bus_reconnect": "1s",
                    "local_drain": "20ms",
                    "email_claim": "1s",
                    "digest_plan": "1m",
                    "relay_copy": "15s",
                    "purge": "1s",
                    "journal_retry": "100ms",
                    "key_cache_sweep": "1s",
                    "accept_retry": "100ms",
                },
                "batches": {"clean_up": 1000},
                "tries": {"event": 3, "journal": 3},
            }
        }));
        assert_eq!(format!("{explicit:?}"), format!("{omitted:?}"));
        assert_eq!(omitted.jobs.lease_session_time(), Duration::from_secs(20));

        let custom = check_json(json!({
            "advanced": {"paces": {"lease_round": "3s", "lease_call": "4s"}}
        }));
        assert_eq!(custom.jobs.lease_session_time(), Duration::from_secs(14));
    }
}
