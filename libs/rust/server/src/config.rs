use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use axum::http::Uri;
use lorebay_config::{SectionSources, SectionsError, comma_list, load_sections};
use lorebay_core::{TENANT_NAME_MAX_CHARS, TENANT_SLUG_MAX_BYTES, TenantInputError, TenantSlug};
use lorebay_database::DatabaseOptions;
use lorebay_jobs::ProcessRole;
use lorebay_types::{Bases, Secret};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use tracing_subscriber::EnvFilter;
use typed_builder::TypedBuilder;
use url::Url;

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
    #[builder(default = vec![ProcessRole::Serve, ProcessRole::Work])]
    #[serde(deserialize_with = "process_roles")]
    pub roles: Vec<ProcessRole>,
    /// Canonical public addresses, resolved and checked before startup effects.
    pub bases: BasesConfig,
    /// Optional HTTP(S) origin for Public web fallback; no forwarding when absent.
    pub web_process_url: Option<String>,
    /// None uses an empty user list; a path loads a nonempty YAML or JSON users file.
    pub users_file: Option<PathBuf>,
    // TODO(#350): replace signed URLs with BlobStore operations.
    /// Lifetime in seconds of signed upload and download URLs.
    #[builder(default = DEFAULT_UPLOAD_URL_LIFETIME_SECONDS)]
    pub upload_url_lifetime_seconds: u64,
    // TODO(#350): move upload limits to BlobStore.
    /// Maximum upload size in bytes.
    #[builder(default = MAX_UPLOAD_SIZE_BYTES)]
    pub upload_size_limit_bytes: u64,
    // TODO(#350): move upload admission to BlobStore.
    /// Maximum concurrent local uploads; must be positive.
    #[builder(default = DEFAULT_UPLOAD_CONCURRENCY_LIMIT)]
    pub upload_concurrency_limit: u32,
    // TODO(#350): move upload timeouts to BlobStore.
    /// Maximum wait in seconds for the next upload chunk.
    #[builder(default = DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS)]
    pub upload_idle_timeout_seconds: u64,
    // TODO(#350): move abandoned file cleanup to BlobStore.
    /// Cleanup age in seconds for abandoned files; must exceed the upload URL lifetime.
    #[builder(default = DEFAULT_FILE_LIFETIME_SECONDS)]
    pub abandoned_file_lifetime_seconds: u64,
    // TODO(#350): move orphaned file cleanup to BlobStore.
    /// Cleanup age in seconds for orphaned files; must exceed the upload URL lifetime.
    #[builder(default = DEFAULT_FILE_LIFETIME_SECONDS)]
    pub orphaned_file_lifetime_seconds: u64,

    #[builder(default = DEFAULT_FILE_CLEANUP_INTERVAL_SECONDS)]
    pub file_cleanup_interval_seconds: u64,
    #[builder(default = DEFAULT_CREDENTIAL_CLEANUP_INTERVAL_SECONDS)]
    pub credential_cleanup_interval_seconds: u64,
    #[builder(default = DEFAULT_UNUSED_CLIENT_LIFETIME_SECONDS)]
    pub unused_client_lifetime_seconds: u64,
    pub audit: bool,
    #[serde(deserialize_with = "release_overrides")]
    pub release: BTreeMap<String, bool>,
    pub identity: lorebay_auth::Config,
    #[serde(skip)]
    pub core: lorebay_core::Config,
    pub http: lorebay_http::Config,
    pub jobs: lorebay_jobs::Config,
    pub live: lorebay_live::Config,
    pub notifications: lorebay_notifications::Config,
    pub notifier: lorebay_notifications::NotifierConfig,
    pub previews: lorebay_renderer::Config,
    pub org: OrgConfig,
    pub telemetry: lorebay_telemetry::Config,
    pub storage: lorebay_storage::Config,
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

/// Bootstrap org, defaulting to Team/team; changing its name or slug renames it at startup.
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
    /// Configured name, or Team when absent.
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
        let config: Self = load_sections(sources)?;
        config.validate()?;
        Ok(config)
    }

    /// Refuses invalid startup settings, naming keys without revealing their values.
    pub fn validate(&self) -> Result<(), SectionsError> {
        self.validate_database_url()?;
        self.identity.validate()?;
        self.validate_org()?;
        if self.roles.is_empty() {
            return Err(invalid("roles", "must contain serve, work, or both"));
        }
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
        self.validate_durations()?;
        self.validate_upload()?;
        self.validate_agent_file_cleanup()?;
        self.validate_device()?;
        self.validate_registration()?;
        self.web_process_origin()?;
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
            (
                "identity.login_rate_window_seconds",
                self.identity.login_rate_window_seconds,
            ),
            (
                "credential_cleanup_interval_seconds",
                self.credential_cleanup_interval_seconds,
            ),
            (
                "unused_client_lifetime_seconds",
                self.unused_client_lifetime_seconds,
            ),
        ] {
            if !(1..=MAX_DURATION_SECONDS).contains(&value) {
                return Err(invalid(key, "must be between 1 and 315360000 seconds"));
            }
        }
        if self.identity.login_rate_limit == 0 {
            return Err(invalid(
                "identity.login_rate_limit",
                "must be greater than zero",
            ));
        }
        Ok(())
    }

    fn validate_database_url(&self) -> Result<(), SectionsError> {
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
        Ok(())
    }

    fn validate_org(&self) -> Result<(), SectionsError> {
        let slug_reason = format!(
            "use a nonreserved slug of 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens"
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

    fn validate_agent_file_cleanup(&self) -> Result<(), SectionsError> {
        for (key, value) in [
            (
                "file_cleanup_interval_seconds",
                self.file_cleanup_interval_seconds,
            ),
            (
                "upload_idle_timeout_seconds",
                self.upload_idle_timeout_seconds,
            ),
            (
                "abandoned_file_lifetime_seconds",
                self.abandoned_file_lifetime_seconds,
            ),
            (
                "orphaned_file_lifetime_seconds",
                self.orphaned_file_lifetime_seconds,
            ),
        ] {
            if !(1..=MAX_DURATION_SECONDS).contains(&value) {
                return Err(invalid(key, "must be between 1 and 315360000 seconds"));
            }
        }
        for (key, value) in [
            (
                "abandoned_file_lifetime_seconds",
                self.abandoned_file_lifetime_seconds,
            ),
            (
                "orphaned_file_lifetime_seconds",
                self.orphaned_file_lifetime_seconds,
            ),
        ] {
            if value <= self.upload_url_lifetime_seconds {
                return Err(invalid(
                    key,
                    "must be longer than upload_url_lifetime_seconds",
                ));
            }
        }
        if self.orphaned_file_lifetime_seconds <= self.upload_idle_timeout_seconds {
            return Err(invalid(
                "orphaned_file_lifetime_seconds",
                "must be longer than upload_idle_timeout_seconds",
            ));
        }
        Ok(())
    }

    fn validate_upload(&self) -> Result<(), SectionsError> {
        if !(1..=MAX_DURATION_SECONDS).contains(&self.upload_url_lifetime_seconds) {
            return Err(invalid(
                "upload_url_lifetime_seconds",
                "must be between 1 and 315360000 seconds",
            ));
        }
        if !(1..=MAX_UPLOAD_SIZE_BYTES).contains(&self.upload_size_limit_bytes) {
            return Err(invalid(
                "upload_size_limit_bytes",
                "must be between 1 and 5000000000 bytes",
            ));
        }
        if self.upload_concurrency_limit == 0 {
            return Err(invalid("upload_concurrency_limit", "must be positive"));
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
const DEFAULT_ORG_NAME: &str = "Team";
const DEFAULT_ORG_SLUG: &str = "team";
const DEFAULT_UPLOAD_URL_LIFETIME_SECONDS: u64 = 900;
const MAX_UPLOAD_SIZE_BYTES: u64 = 5_000_000_000;
const DEFAULT_UPLOAD_CONCURRENCY_LIMIT: u32 = 4;
const DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS: u64 = 30;
const DEFAULT_FILE_LIFETIME_SECONDS: u64 = 86_400;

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

const DEFAULT_FILE_CLEANUP_INTERVAL_SECONDS: u64 = 3600;
const DEFAULT_CREDENTIAL_CLEANUP_INTERVAL_SECONDS: u64 = 300;
const DEFAULT_UNUSED_CLIENT_LIFETIME_SECONDS: u64 = 2_592_000;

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
