use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use axum::http::Uri;
use lorebay_auth::normalized_address;
use lorebay_config::{SectionSources, SectionsError, comma_list, load_sections};
use lorebay_core::{TENANT_NAME_MAX_CHARS, TENANT_SLUG_MAX_BYTES, TenantInputError, TenantSlug};
use lorebay_database::{Backend, DatabaseOptions};
use lorebay_jobs::{LeaseBackend, ProcessRole};
use lorebay_types::{Bases, HashKey, Secret};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use tracing_subscriber::EnvFilter;
use typed_builder::TypedBuilder;
use url::Url;

use crate::Timers;
use crate::bases::resolve as resolve_bases;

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
    /// Users-file people each start joins or promotes as org admins.
    pub server_admins: Vec<ServerAdmin>,
    pub audit: bool,
    #[serde(deserialize_with = "release_overrides")]
    pub release: BTreeMap<String, bool>,
    pub identity: lorebay_auth::Config,
    pub bot_check: lorebay_auth::BotCheckConfig,
    pub core: lorebay_core::Config,
    pub http: lorebay_http::Config,
    pub jobs: lorebay_jobs::Config,
    pub timers: Timers,
    pub live: lorebay_live::Config,
    pub notifications: lorebay_notifications::Config,
    pub notifier: lorebay_notifications::NotifierConfig,
    pub previews: lorebay_renderer::Config,
    pub org: OrgConfig,
    pub telemetry: lorebay_telemetry::Config,
    pub storage: lorebay_storage::Config,
}

/// One Server admin named in configuration.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(deny_unknown_fields)]
#[builder(field_defaults(setter(into)))]
pub struct ServerAdmin {
    pub name: String,
    pub username: String,
}

/// Omitted API and MCP bases derive from the web origin; previews stay on web.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default, deny_unknown_fields)]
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
        resolve_bases(self)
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
    /// Loads defaults, JSON, dotenv and environment, then validates the resulting configuration.
    pub fn load(sources: &SectionSources) -> Result<Self, SectionsError> {
        let mut config: Self = load_sections(sources)?;
        config.timers.record_omitted_defaults();
        config.identity.record_omitted_defaults();
        config.validate()?;
        Ok(config)
    }

    /// Refuses invalid startup settings, naming keys without revealing their values.
    pub fn validate(&self) -> Result<(), SectionsError> {
        let backend = self.validate_database_url()?;
        self.identity.validate()?;
        self.live.validate()?;
        self.core.validate()?;
        self.http.validate()?;
        self.validate_org()?;
        if self.roles.is_empty() {
            return Err(invalid("roles", "must contain serve, work, or both"));
        }
        self.validate_process_layout(backend)?;
        if self.data_directory.as_os_str().is_empty() {
            return Err(invalid("data_directory", "must not be empty"));
        }
        if self
            .users_file
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err(invalid("users_file", "a nonempty file path is required"));
        }
        if !self.org.bootstrap && self.users_file.is_some() {
            return Err(invalid(
                "users_file",
                "users_file needs the bootstrap org: remove users_file or set org.bootstrap to true",
            ));
        }
        if self.server_admins.iter().any(|admin| {
            [&admin.name, &admin.username]
                .into_iter()
                .any(|value| value.is_empty() || value.trim() != value || value.contains('\0'))
        }) {
            return Err(invalid(
                "server_admins",
                "each Server admin needs a name and a username without surrounding spaces",
            ));
        }
        self.validate_durations()?;
        self.timers.validate()?;
        self.validate_device()?;
        self.validate_registration()?;
        self.validate_previews()?;
        self.web_process_origin()?;
        self.validate_help_email()?;
        EnvFilter::try_new(&self.telemetry.log_filter)
            .map_err(|_| invalid("telemetry.log_filter", "invalid tracing filter"))?;
        Ok(())
    }

    pub(crate) fn web_process_origin(&self) -> Result<Option<Url>, SectionsError> {
        self.web_process_url
            .as_ref()
            .map(|value| Self::origin(value, "web_process_url"))
            .transpose()
    }

    fn validate_help_email(&self) -> Result<(), SectionsError> {
        if self.help_email.as_deref().is_some_and(|address| {
            address.trim() != address || normalized_address(address).is_none()
        }) {
            return Err(invalid("help_email", "must be an email address"));
        }
        Ok(())
    }

    fn validate_durations(&self) -> Result<(), SectionsError> {
        for (key, value) in [
            (
                "identity.access_token_lifetime_seconds",
                self.identity.access_token_lifetime_seconds,
            ),
            (
                "identity.refresh_token_lifetime_seconds",
                self.identity.refresh_token_lifetime_seconds,
            ),
        ] {
            if !(1..=MAX_DURATION_SECONDS).contains(&value) {
                return Err(invalid(key, "must be between 1 and 315360000 seconds"));
            }
        }
        Ok(())
    }

    fn validate_database_url(&self) -> Result<Backend, SectionsError> {
        let url = self
            .database_url
            .as_ref()
            .filter(|url| !url.expose().is_empty())
            .ok_or_else(|| {
                invalid(
                    "database_url",
                    "a SQLite or Postgres connection URL is required",
                )
            })?;
        let options = DatabaseOptions::from_url(url.clone()).map_err(|_| {
            invalid(
                "database_url",
                "expected a sqlite: or postgres:// connection URL with a host or Unix socket",
            )
        })?;
        if options
            .is_transient()
            .map_err(|_| invalid("database_url", "invalid SQLite connection URL"))?
        {
            return Err(invalid(
                "database_url",
                "a persistent database is required; in-memory and temporary databases are unsupported",
            ));
        }
        Ok(options.backend())
    }

    fn validate_process_layout(&self, backend: Backend) -> Result<(), SectionsError> {
        if self.roles.contains(&ProcessRole::Serve) && self.roles.contains(&ProcessRole::Work) {
            return Ok(());
        }
        match (backend, self.jobs.leases) {
            (Backend::Sqlite, _) => Err(invalid(
                "roles",
                "a server on SQLite runs one process with both serve and work; splitting them needs Postgres",
            )),
            (Backend::Postgres, LeaseBackend::InProcess) => Err(invalid(
                "jobs.leases",
                "separate serve and work processes need postgres; in_process needs one process with both roles",
            )),
            (Backend::Postgres, LeaseBackend::Postgres) => {
                if self.live.bus == lorebay_live::LiveBusBackend::InProcess {
                    return Err(invalid(
                        "live.bus",
                        "A single-role process requires live.bus = postgres.",
                    ));
                }
                Ok(())
            }
        }
    }

    fn validate_org(&self) -> Result<(), SectionsError> {
        let slug_reason = format!(
            "use a nonreserved slug of 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, not shaped like an ID"
        );
        if let Some(slug) = &self.org.slug {
            TenantSlug::try_from(slug.clone()).map_err(|_| invalid("org.slug", slug_reason))?;
        }
        match &self.org.name {
            Some(name) if name.trim().is_empty() => {
                return Err(invalid("org.name", TenantInputError::EmptyName.to_string()));
            }
            Some(name) if name.chars().count() > TENANT_NAME_MAX_CHARS => {
                return Err(invalid(
                    "org.name",
                    TenantInputError::NameTooLong.to_string(),
                ));
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_device(&self) -> Result<(), SectionsError> {
        for (key, value) in [
            (
                "identity.device_request_lifetime_seconds",
                self.identity.device_request_lifetime_seconds,
            ),
            (
                "identity.device_poll_interval_seconds",
                self.identity.device_poll_interval_seconds,
            ),
            (
                "identity.sign_up_rate_window_seconds",
                self.identity.sign_up_rate_window_seconds,
            ),
            (
                "identity.device_rate_window_seconds",
                self.identity.device_rate_window_seconds,
            ),
            (
                "identity.device_verification_rate_window_seconds",
                self.identity.device_verification_rate_window_seconds,
            ),
        ] {
            if !(1..=MAX_DURATION_SECONDS).contains(&value) {
                return Err(invalid(key, "must be between 1 and 315360000 seconds"));
            }
        }
        if self.identity.device_poll_interval_seconds
            >= self.identity.device_request_lifetime_seconds
        {
            return Err(invalid(
                "identity.device_poll_interval_seconds",
                "must be shorter than device_request_lifetime_seconds",
            ));
        }
        for (key, value) in [
            (
                "identity.sign_up_rate_limit",
                self.identity.sign_up_rate_limit,
            ),
            (
                "identity.device_rate_limit",
                self.identity.device_rate_limit,
            ),
            (
                "identity.device_verification_rate_limit",
                self.identity.device_verification_rate_limit,
            ),
        ] {
            if value == 0 {
                return Err(invalid(key, "must be positive"));
            }
        }
        Ok(())
    }

    fn validate_registration(&self) -> Result<(), SectionsError> {
        resolve_bases(&self.bases)?;
        self.validate_registration_limits()?;
        if self.identity.registration_rate_limit == 0 {
            return Err(invalid(
                "identity.registration_rate_limit",
                "must be positive",
            ));
        }
        if self.identity.registration_rate_window_seconds == 0 {
            return Err(invalid(
                "identity.registration_rate_window_seconds",
                "must be positive",
            ));
        }
        Ok(())
    }

    fn validate_registration_limits(&self) -> Result<(), SectionsError> {
        for (key, value) in [
            (
                "identity.registration_client_name_max_bytes",
                self.identity.registration_client_name_max_bytes,
            ),
            (
                "identity.registration_redirect_uri_limit",
                self.identity.registration_redirect_uri_limit,
            ),
            (
                "identity.registration_redirect_uri_max_bytes",
                self.identity.registration_redirect_uri_max_bytes,
            ),
            (
                "identity.registration_body_limit_bytes",
                self.identity.registration_body_limit_bytes,
            ),
        ] {
            if value == 0 {
                return Err(invalid(key, "must be positive"));
            }
        }
        Ok(())
    }

    fn validate_previews(&self) -> Result<(), SectionsError> {
        for (key, value) in [
            ("previews.grant_key", &self.previews.grant_key),
            (
                "previews.grant_key_previous",
                &self.previews.grant_key_previous,
            ),
        ] {
            if let Some(secret) = value
                && HashKey::from_hex(secret.expose()).is_err()
            {
                return Err(invalid(
                    key,
                    "a key of 64 lowercase hexadecimal characters is required",
                ));
            }
        }
        for (key, url) in [
            ("previews.renderer_url", &self.previews.renderer_url),
            (
                "previews.render_source_url",
                &self.previews.render_source_url,
            ),
        ] {
            if let Some(url) = url {
                Self::origin(url.as_str(), key)?;
            }
        }
        Ok(())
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

    fn origin(value: &str, key: &str) -> Result<Url, SectionsError> {
        let invalid = || {
            invalid(
                key,
                "expected an HTTP(S) origin without credentials, path, query or fragment",
            )
        };
        let url = Url::parse(value).map_err(|_| invalid())?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !value.parse::<Uri>().is_ok_and(|uri| {
                uri.authority().is_some() && uri.path() == "/" && uri.query().is_none()
            })
        {
            return Err(invalid());
        }
        Ok(url)
    }
}

const DEFAULT_BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const DEFAULT_DATA_DIRECTORY: &str = "data";
const DEFAULT_LANGUAGE: &str = "en";
const DEFAULT_ORG_NAME: &str = "Our organization";
const DEFAULT_ORG_SLUG: &str = "team";

const MAX_DURATION_SECONDS: u64 = 315_360_000;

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
