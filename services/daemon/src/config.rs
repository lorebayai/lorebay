use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use lorebay_config::{ConfigError, ConfigSources, load_config};
use lorebay_core::{TENANT_SLUG_MAX_BYTES, TENANT_SLUG_MIN_BYTES, TenantSlug};
use lorebay_telemetry::LoggingConfig;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Url;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[builder(default = DEFAULT_LISTEN_ADDRESS)]
    pub listen_address: SocketAddr,
    #[builder(default = PathBuf::from(DEFAULT_DATA_DIRECTORY))]
    pub data_directory: PathBuf,
    #[builder(default = None)]
    pub database_url: Option<String>,
    #[builder(default = DEFAULT_TENANT_SLUG.to_owned())]
    pub tenant_slug: String,
    #[builder(default = DEFAULT_PUBLIC_URL.to_owned())]
    pub public_url: String,
    #[builder(default = DEFAULT_REGISTRATION_RATE_LIMIT)]
    pub registration_rate_limit: u32,
    #[builder(default = DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS)]
    pub registration_rate_window_seconds: u64,
    #[builder(default = None)]
    pub users_file: Option<PathBuf>,
    #[builder(default = DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS)]
    pub access_token_lifetime_seconds: u64,
    #[builder(default = DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS)]
    pub refresh_token_lifetime_seconds: u64,
    #[builder(default = DEFAULT_LOGIN_RATE_LIMIT)]
    pub login_rate_limit: u32,
    #[builder(default = DEFAULT_LOGIN_RATE_WINDOW_SECONDS)]
    pub login_rate_window_seconds: u64,
    #[builder(default = DEFAULT_CREDENTIAL_CLEANUP_INTERVAL_SECONDS)]
    pub credential_cleanup_interval_seconds: u64,
    #[builder(default = DEFAULT_UNUSED_CLIENT_LIFETIME_SECONDS)]
    pub unused_client_lifetime_seconds: u64,
    #[builder(default = DEFAULT_REGISTRATION_CLIENT_NAME_MAX_BYTES)]
    pub registration_client_name_max_bytes: usize,
    #[builder(default = DEFAULT_REGISTRATION_REDIRECT_URI_LIMIT)]
    pub registration_redirect_uri_limit: usize,
    #[builder(default = DEFAULT_REGISTRATION_REDIRECT_URI_MAX_BYTES)]
    pub registration_redirect_uri_max_bytes: usize,
    #[builder(default = DEFAULT_REGISTRATION_BODY_LIMIT_BYTES)]
    pub registration_body_limit_bytes: usize,
    #[builder(default = DEFAULT_DEVICE_REQUEST_LIFETIME_SECONDS)]
    pub device_request_lifetime_seconds: u64,
    #[builder(default = DEFAULT_DEVICE_POLL_INTERVAL_SECONDS)]
    pub device_poll_interval_seconds: u64,
    #[builder(default = DEFAULT_DEVICE_RATE_LIMIT)]
    pub device_rate_limit: u32,
    #[builder(default = DEFAULT_DEVICE_RATE_WINDOW_SECONDS)]
    pub device_rate_window_seconds: u64,
    #[builder(default = DEFAULT_DEVICE_VERIFICATION_RATE_LIMIT)]
    pub device_verification_rate_limit: u32,
    #[builder(default = DEFAULT_DEVICE_VERIFICATION_RATE_WINDOW_SECONDS)]
    pub device_verification_rate_window_seconds: u64,
    #[builder(default = DEFAULT_UPLOAD_URL_LIFETIME_SECONDS)]
    pub upload_url_lifetime_seconds: u64,
    #[builder(default = MAX_UPLOAD_SIZE_BYTES)]
    pub upload_size_limit_bytes: u64,
    #[builder(default = DEFAULT_UPLOAD_CONCURRENCY_LIMIT)]
    pub upload_concurrency_limit: u32,
    #[builder(default = DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS)]
    pub upload_idle_timeout_seconds: u64,
    #[builder(default = DEFAULT_AGENT_FILE_CLEANUP_INTERVAL_SECONDS)]
    pub file_cleanup_interval_seconds: u64,
    #[builder(default = DEFAULT_AGENT_FILE_LIFETIME_SECONDS)]
    pub abandoned_file_lifetime_seconds: u64,
    #[builder(default = DEFAULT_AGENT_FILE_LIFETIME_SECONDS)]
    pub orphaned_file_lifetime_seconds: u64,
    #[builder(default = LoggingConfig::default())]
    pub logging: LoggingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Config {
    /// Loads and validates defaults < JSON file < dotenv < supplied environment.
    pub fn load(
        config_file: Option<PathBuf>,
        dotenv_file: Option<PathBuf>,
        environment: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let config: Self = load_config(
            &ConfigSources::builder()
                .config_file(config_file)
                .dotenv_file(dotenv_file)
                .env_prefix(CONFIG_ENV_PREFIX)
                .environment(environment.into_iter().collect::<HashMap<_, _>>())
                .build(),
        )?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        TenantSlug::try_from(self.tenant_slug.clone()).map_err(|_| {
            ConfigError::invalid(
                "tenant_slug",
                format!(
                    "use a nonreserved slug of {TENANT_SLUG_MIN_BYTES} to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens"
                ),
            )
        })?;
        self.validate_database_url()?;
        if self.data_directory.as_os_str().is_empty() {
            return Err(ConfigError::invalid("data_directory", "must not be empty"));
        }
        if self
            .users_file
            .as_ref()
            .is_none_or(|path| path.as_os_str().is_empty())
        {
            return Err(ConfigError::invalid(
                "users_file",
                "a nonempty file path is required",
            ));
        }
        for (key, value) in [
            (
                "access_token_lifetime_seconds",
                self.access_token_lifetime_seconds,
            ),
            (
                "refresh_token_lifetime_seconds",
                self.refresh_token_lifetime_seconds,
            ),
            ("login_rate_window_seconds", self.login_rate_window_seconds),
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
                return Err(ConfigError::invalid(
                    key,
                    "must be between 1 and 315360000 seconds",
                ));
            }
        }
        if self.login_rate_limit == 0 {
            return Err(ConfigError::invalid(
                "login_rate_limit",
                "must be greater than zero",
            ));
        }
        self.validate_upload()?;
        self.validate_agent_file_cleanup()?;
        self.validate_device()?;
        self.validate_registration()?;
        self.logging.validate()
    }

    // TODO(#347): replace the flat daemon config with the server's sections.
    pub(crate) fn server_config(&self) -> lorebay_server::ServerConfig {
        lorebay_server::ServerConfig::builder()
            .server(
                lorebay_server::Config::builder()
                    .bind(self.listen_address)
                    .build(),
            )
            .tenant_slug(self.tenant_slug.clone())
            .storage(
                lorebay_storage::Config::builder()
                    .key_file(self.data_directory.join("keys"))
                    .build(),
            )
            .data_directory(self.data_directory.clone())
            .database_url(self.database_url.clone())
            .public_url(self.public_url.clone())
            .users_file(self.users_file.clone())
            .upload_url_lifetime_seconds(self.upload_url_lifetime_seconds)
            .upload_size_limit_bytes(self.upload_size_limit_bytes)
            .upload_concurrency_limit(self.upload_concurrency_limit)
            .upload_idle_timeout_seconds(self.upload_idle_timeout_seconds)
            .abandoned_file_lifetime_seconds(self.abandoned_file_lifetime_seconds)
            .orphaned_file_lifetime_seconds(self.orphaned_file_lifetime_seconds)
            .auth(
                lorebay_auth::Config::builder()
                    .registration_rate_limit(self.registration_rate_limit)
                    .registration_rate_window_seconds(self.registration_rate_window_seconds)
                    .access_token_lifetime_seconds(self.access_token_lifetime_seconds)
                    .refresh_token_lifetime_seconds(self.refresh_token_lifetime_seconds)
                    .login_rate_limit(self.login_rate_limit)
                    .login_rate_window_seconds(self.login_rate_window_seconds)
                    .registration_client_name_max_bytes(self.registration_client_name_max_bytes)
                    .registration_redirect_uri_limit(self.registration_redirect_uri_limit)
                    .registration_redirect_uri_max_bytes(self.registration_redirect_uri_max_bytes)
                    .registration_body_limit_bytes(self.registration_body_limit_bytes)
                    .device_request_lifetime_seconds(self.device_request_lifetime_seconds)
                    .device_poll_interval_seconds(self.device_poll_interval_seconds)
                    .device_rate_limit(self.device_rate_limit)
                    .device_rate_window_seconds(self.device_rate_window_seconds)
                    .device_verification_rate_limit(self.device_verification_rate_limit)
                    .device_verification_rate_window_seconds(
                        self.device_verification_rate_window_seconds,
                    )
                    .build(),
            )
            .build()
    }

    fn validate_agent_file_cleanup(&self) -> Result<(), ConfigError> {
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
                return Err(ConfigError::invalid(
                    key,
                    "must be between 1 and 315360000 seconds",
                ));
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
                return Err(ConfigError::invalid(
                    key,
                    "must be longer than upload_url_lifetime_seconds",
                ));
            }
        }
        if self.orphaned_file_lifetime_seconds <= self.upload_idle_timeout_seconds {
            return Err(ConfigError::invalid(
                "orphaned_file_lifetime_seconds",
                "must be longer than upload_idle_timeout_seconds",
            ));
        }
        Ok(())
    }

    fn validate_upload(&self) -> Result<(), ConfigError> {
        if !(1..=MAX_DURATION_SECONDS).contains(&self.upload_url_lifetime_seconds) {
            return Err(ConfigError::invalid(
                "upload_url_lifetime_seconds",
                "must be between 1 and 315360000 seconds",
            ));
        }
        if !(1..=MAX_UPLOAD_SIZE_BYTES).contains(&self.upload_size_limit_bytes) {
            return Err(ConfigError::invalid(
                "upload_size_limit_bytes",
                "must be between 1 and 5000000000 bytes",
            ));
        }
        if self.upload_concurrency_limit == 0 {
            return Err(ConfigError::invalid(
                "upload_concurrency_limit",
                "must be positive",
            ));
        }
        Ok(())
    }

    fn validate_device(&self) -> Result<(), ConfigError> {
        for (key, value) in [
            (
                "device_request_lifetime_seconds",
                self.device_request_lifetime_seconds,
            ),
            (
                "device_poll_interval_seconds",
                self.device_poll_interval_seconds,
            ),
            (
                "device_rate_window_seconds",
                self.device_rate_window_seconds,
            ),
            (
                "device_verification_rate_window_seconds",
                self.device_verification_rate_window_seconds,
            ),
        ] {
            if !(1..=MAX_DURATION_SECONDS).contains(&value) {
                return Err(ConfigError::invalid(
                    key,
                    "must be between 1 and 315360000 seconds",
                ));
            }
        }
        if self.device_poll_interval_seconds >= self.device_request_lifetime_seconds {
            return Err(ConfigError::invalid(
                "device_poll_interval_seconds",
                "must be shorter than device_request_lifetime_seconds",
            ));
        }
        for (key, value) in [
            ("device_rate_limit", self.device_rate_limit),
            (
                "device_verification_rate_limit",
                self.device_verification_rate_limit,
            ),
        ] {
            if value == 0 {
                return Err(ConfigError::invalid(key, "must be positive"));
            }
        }
        Ok(())
    }

    fn validate_registration(&self) -> Result<(), ConfigError> {
        self.validate_public_url()?;
        self.validate_registration_limits()?;
        if self.registration_rate_limit == 0 {
            return Err(ConfigError::invalid(
                "registration_rate_limit",
                "must be positive",
            ));
        }
        if self.registration_rate_window_seconds == 0 {
            return Err(ConfigError::invalid(
                "registration_rate_window_seconds",
                "must be positive",
            ));
        }
        Ok(())
    }

    fn validate_registration_limits(&self) -> Result<(), ConfigError> {
        for (key, value) in [
            (
                "registration_client_name_max_bytes",
                self.registration_client_name_max_bytes,
            ),
            (
                "registration_redirect_uri_limit",
                self.registration_redirect_uri_limit,
            ),
            (
                "registration_redirect_uri_max_bytes",
                self.registration_redirect_uri_max_bytes,
            ),
            (
                "registration_body_limit_bytes",
                self.registration_body_limit_bytes,
            ),
        ] {
            if value == 0 {
                return Err(ConfigError::invalid(key, "must be positive"));
            }
        }
        Ok(())
    }

    fn validate_database_url(&self) -> Result<(), ConfigError> {
        if let Some(value) = &self.database_url {
            let valid = Url::parse(value).is_ok_and(|url| {
                matches!(url.scheme(), "postgres" | "postgresql") && url.has_host()
            });
            if !valid {
                return Err(ConfigError::invalid(
                    "database_url",
                    "expected a postgres:// or postgresql:// connection URL with a host",
                ));
            }
        }
        Ok(())
    }

    fn validate_public_url(&self) -> Result<(), ConfigError> {
        let invalid = || {
            ConfigError::invalid(
                "public_url",
                "expected an HTTP(S) origin without credentials, path, query or fragment",
            )
        };
        let url = Url::parse(&self.public_url).map_err(|_| invalid())?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || self.public_url != url.origin().ascii_serialization()
                && self.public_url != format!("{}/", url.origin().ascii_serialization())
        {
            return Err(invalid());
        }
        Ok(())
    }
}

const DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS: u64 = 900;
const DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS: u64 = 2_592_000;
const DEFAULT_LOGIN_RATE_LIMIT: u32 = 10;
const DEFAULT_LOGIN_RATE_WINDOW_SECONDS: u64 = 60;
const DEFAULT_CREDENTIAL_CLEANUP_INTERVAL_SECONDS: u64 = 300;
const DEFAULT_UNUSED_CLIENT_LIFETIME_SECONDS: u64 = 2_592_000;
const MAX_DURATION_SECONDS: u64 = 315_360_000;
const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8080";
const DEFAULT_REGISTRATION_RATE_LIMIT: u32 = 10;
const DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS: u64 = 3600;
const CONFIG_ENV_PREFIX: &str = "LOREBAYD";
const DEFAULT_DATA_DIRECTORY: &str = "data";
const DEFAULT_LISTEN_ADDRESS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const DEFAULT_REGISTRATION_CLIENT_NAME_MAX_BYTES: usize = 256;
const DEFAULT_REGISTRATION_REDIRECT_URI_LIMIT: usize = 4;
const DEFAULT_REGISTRATION_REDIRECT_URI_MAX_BYTES: usize = 2048;
const DEFAULT_REGISTRATION_BODY_LIMIT_BYTES: usize = 65_536;
const DEFAULT_DEVICE_REQUEST_LIFETIME_SECONDS: u64 = 600;
const DEFAULT_DEVICE_POLL_INTERVAL_SECONDS: u64 = 5;
const DEFAULT_DEVICE_RATE_LIMIT: u32 = 10;
const DEFAULT_DEVICE_RATE_WINDOW_SECONDS: u64 = 60;
const DEFAULT_DEVICE_VERIFICATION_RATE_LIMIT: u32 = 10;
const DEFAULT_DEVICE_VERIFICATION_RATE_WINDOW_SECONDS: u64 = 60;

const DEFAULT_UPLOAD_URL_LIFETIME_SECONDS: u64 = 900;
const MAX_UPLOAD_SIZE_BYTES: u64 = 5_000_000_000;
const DEFAULT_UPLOAD_CONCURRENCY_LIMIT: u32 = 4;

const DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS: u64 = 30;
const DEFAULT_AGENT_FILE_CLEANUP_INTERVAL_SECONDS: u64 = 3600;
const DEFAULT_AGENT_FILE_LIFETIME_SECONDS: u64 = 86_400;

const DEFAULT_TENANT_SLUG: &str = "lorebay";
