use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};

use lorebay_config::SectionsError;
use lorebay_types::Secret;
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::SignUpMode;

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
    /// Who may make an account: `open`, `invite_only`, `allowlist` or `closed`.
    #[builder(default = SignUpMode::InviteOnly)]
    pub sign_up: SignUpMode,
    /// Outside issuers whose tokens the server takes beside its own.
    #[builder(default = Vec::new())]
    pub issuers: Vec<IssuerConfig>,
}

/// Configures trust in one outside token issuer.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct IssuerConfig {
    /// The `iss` its tokens carry, exactly.
    pub issuer: String,
    /// Where its signing keys are published.
    pub jwks_uri: String,
    /// The `aud` its tokens must hold.
    pub audience: String,
    #[serde(default)]
    #[builder(default = ClaimsConfig::default())]
    pub claims: ClaimsConfig,
}

/// Maps outside token claims to the session and authentication methods.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct ClaimsConfig {
    /// The claim naming the platform's session.
    #[builder(default = "sid".to_owned())]
    pub session: String,
    /// The claim holding `amr`: strings, or objects with `method` and `timestamp`.
    #[builder(default = "amr".to_owned())]
    pub amr: String,
}

impl Config {
    /// Checks the shared hash key and outside issuer settings without revealing their values.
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

        let mut issuers = HashSet::new();
        for (index, issuer) in self.issuers.iter().enumerate() {
            let invalid = |field, reason: &str| SectionsError::Invalid {
                key: format!("identity.issuers[{index}].{field}"),
                reason: reason.into(),
            };
            let url =
                validate_issuer_url(&issuer.issuer).map_err(|reason| invalid("issuer", reason))?;
            if url.query().is_some() {
                return Err(invalid("issuer", "must omit the URL query"));
            }
            validate_issuer_url(&issuer.jwks_uri).map_err(|reason| invalid("jwks_uri", reason))?;
            for (field, value) in [
                ("audience", &issuer.audience),
                ("claims.session", &issuer.claims.session),
                ("claims.amr", &issuer.claims.amr),
            ] {
                if value.is_empty() {
                    return Err(invalid(field, "must be nonempty"));
                }
            }
            if !issuers.insert(issuer.issuer.as_str()) {
                return Err(invalid("issuer", "must be unique among outside issuers"));
            }
        }
        Ok(())
    }
}

impl Default for ClaimsConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS: u64 = 900;
const DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS: u64 = 2_592_000;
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

fn validate_issuer_url(value: &str) -> Result<Url, &'static str> {
    let url = Url::parse(value).map_err(|_| "must be a valid URL")?;
    let host = url.host().ok_or("must have a host")?;
    let loopback = match host {
        Host::Domain("localhost") => true,
        Host::Ipv4(address) => address == Ipv4Addr::LOCALHOST,
        Host::Ipv6(address) => address == Ipv6Addr::LOCALHOST,
        _ => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback) {
        return Err("must use HTTPS or HTTP with a loopback host (127.0.0.1, ::1, or localhost)");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("must omit the URL username and password");
    }
    if url.fragment().is_some() {
        return Err("must omit the URL fragment");
    }
    Ok(url)
}
