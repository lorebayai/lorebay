use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The server config's `auth` section.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[builder(default = DEFAULT_PUBLIC_URL.to_owned())]
    pub public_url: String,
    #[builder(default = DEFAULT_REGISTRATION_RATE_LIMIT)]
    pub registration_rate_limit: u32,
    #[builder(default = DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS)]
    pub registration_rate_window_seconds: u64,
    #[builder(default = DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS)]
    pub access_token_lifetime_seconds: u64,
    #[builder(default = DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS)]
    pub refresh_token_lifetime_seconds: u64,
    #[builder(default = DEFAULT_LOGIN_RATE_LIMIT)]
    pub login_rate_limit: u32,
    #[builder(default = DEFAULT_LOGIN_RATE_WINDOW_SECONDS)]
    pub login_rate_window_seconds: u64,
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
const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8080";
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
