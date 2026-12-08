use lorebay_config::SectionsError;
use lorebay_types::Secret;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `identity` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    /// Required shared HMAC key: 64 lowercase hexadecimal characters.
    #[builder(default = None)]
    pub hash_key: Option<Secret<String>>,
    /// Maximum client-registration attempts per client address in each window; must be positive.
    #[builder(default = DEFAULT_REGISTRATION_RATE_LIMIT)]
    pub registration_rate_limit: u32,
    /// Client-registration rate window in seconds; must be positive.
    #[builder(default = DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS)]
    pub registration_rate_window_seconds: u64,
    /// Access-token lifetime in seconds.
    #[builder(default = DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS)]
    pub access_token_lifetime_seconds: u64,
    /// Refresh-token lifetime in seconds.
    #[builder(default = DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS)]
    pub refresh_token_lifetime_seconds: u64,
    /// Maximum password sign-in attempts per client address in each window; must be positive.
    #[builder(default = DEFAULT_LOGIN_RATE_LIMIT)]
    pub login_rate_limit: u32,
    /// Password sign-in rate window in seconds.
    #[builder(default = DEFAULT_LOGIN_RATE_WINDOW_SECONDS)]
    pub login_rate_window_seconds: u64,
    /// Maximum UTF-8 byte length of a registered client name.
    #[builder(default = DEFAULT_REGISTRATION_CLIENT_NAME_MAX_BYTES)]
    pub registration_client_name_max_bytes: usize,
    /// Maximum number of redirect URIs in one client registration.
    #[builder(default = DEFAULT_REGISTRATION_REDIRECT_URI_LIMIT)]
    pub registration_redirect_uri_limit: usize,
    /// Maximum UTF-8 byte length of each registered redirect URI.
    #[builder(default = DEFAULT_REGISTRATION_REDIRECT_URI_MAX_BYTES)]
    pub registration_redirect_uri_max_bytes: usize,
    /// Maximum client-registration request body size in bytes.
    #[builder(default = DEFAULT_REGISTRATION_BODY_LIMIT_BYTES)]
    pub registration_body_limit_bytes: usize,
    /// Time in seconds before a device sign-in request expires.
    #[builder(default = DEFAULT_DEVICE_REQUEST_LIFETIME_SECONDS)]
    pub device_request_lifetime_seconds: u64,
    /// Initial device sign-in polling interval in seconds.
    #[builder(default = DEFAULT_DEVICE_POLL_INTERVAL_SECONDS)]
    pub device_poll_interval_seconds: u64,
    /// Maximum device-code requests per client address in each window; must be positive.
    #[builder(default = DEFAULT_DEVICE_RATE_LIMIT)]
    pub device_rate_limit: u32,
    /// Device-code request rate window in seconds.
    #[builder(default = DEFAULT_DEVICE_RATE_WINDOW_SECONDS)]
    pub device_rate_window_seconds: u64,
    /// Maximum device verification attempts per client address in each window; must be positive.
    #[builder(default = DEFAULT_DEVICE_VERIFICATION_RATE_LIMIT)]
    pub device_verification_rate_limit: u32,
    /// Device verification rate window in seconds.
    #[builder(default = DEFAULT_DEVICE_VERIFICATION_RATE_WINDOW_SECONDS)]
    pub device_verification_rate_window_seconds: u64,
}

impl Config {
    /// Refuses a missing or malformed identity.hash_key without revealing its value.
    pub fn validate(&self) -> Result<(), SectionsError> {
        let key = self.hash_key.as_ref().map(Secret::expose);
        if !key.is_some_and(|key| {
            key.len() == 64
                && key
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        }) {
            return Err(SectionsError::Invalid {
                key: "identity.hash_key".into(),
                reason: "a shared key of 64 lowercase hexadecimal characters is required".into(),
            });
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS: u64 = 900;
const DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS: u64 = 2_592_000;
const DEFAULT_LOGIN_RATE_LIMIT: u32 = 10;
const DEFAULT_LOGIN_RATE_WINDOW_SECONDS: u64 = 60;
const DEFAULT_REGISTRATION_RATE_LIMIT: u32 = 10;
const DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS: u64 = 3600;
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
