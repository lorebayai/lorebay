use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};

use lorebay_config::{ConfigDiagnostic, DiagnosticLevel, FieldPresence, SectionsError};
use lorebay_types::{HashKey, Secret};
use serde::Deserialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::SignUpMode;

/// The server config's `identity` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(from = "RawConfig")]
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
    /// Maximum live agent sign-ins per account per tenant; must be positive.
    #[builder(default = DEFAULT_AGENT_SIGN_IN_LIMIT)]
    pub agent_sign_in_limit: u32,
    /// Maximum new agent sign-in starts per account per fixed hour; must be positive.
    #[builder(default = DEFAULT_AGENT_SIGN_IN_RATE_LIMIT)]
    pub agent_sign_in_rate_limit: u32,
    #[builder(default = Vec::new(), setter(skip))]
    diagnostics: Vec<ConfigDiagnostic>,
    #[builder(default = false, setter(skip))]
    loaded_from_serde: bool,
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
    /// Counts `email` as verified in a token that holds no `email_verified` claim; a claim the token holds still decides.
    /// Turn it on only when every token the server accepts from this issuer without the claim carries an address confirmed at that moment: after a sign-in, a refresh or a change of address, and for every way of signing in the issuer has on. A vouched address also opens the account that already holds it, before the sign-up policy runs.
    #[serde(default)]
    #[builder(default = false)]
    pub emails_verified: bool,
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
        if !key.is_some_and(|key| HashKey::from_hex(key).is_ok()) {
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
        if self.agent_sign_in_limit == 0 {
            return Err(SectionsError::Invalid {
                key: "identity.agent_sign_in_limit".into(),
                reason: "must be positive".into(),
            });
        }
        if self.agent_sign_in_rate_limit == 0 {
            return Err(SectionsError::Invalid {
                key: "identity.agent_sign_in_rate_limit".into(),
                reason: "must be positive".into(),
            });
        }
        Ok(())
    }

    /// Startup diagnostics recorded when leniently defaulting omitted or invalid settings.
    pub fn diagnostics(&self) -> &[ConfigDiagnostic] {
        &self.diagnostics
    }

    /// Records omitted-key defaults when the entire `identity` section was absent from loaded sources.
    pub fn record_omitted_defaults(&mut self) {
        if !self.loaded_from_serde {
            self.loaded_from_serde = true;
            self.diagnostics.push(omitted_diagnostic(
                "identity.agent_sign_in_limit",
                DEFAULT_AGENT_SIGN_IN_LIMIT,
            ));
            self.diagnostics.push(omitted_diagnostic(
                "identity.agent_sign_in_rate_limit",
                DEFAULT_AGENT_SIGN_IN_RATE_LIMIT,
            ));
        }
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
const DEFAULT_AGENT_SIGN_IN_LIMIT: u32 = 25;
const DEFAULT_AGENT_SIGN_IN_RATE_LIMIT: u32 = 20;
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

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
struct RawConfig {
    hash_key: Option<Secret<String>>,
    registration_rate_limit: u32,
    registration_rate_window_seconds: u64,
    access_token_lifetime_seconds: u64,
    refresh_token_lifetime_seconds: u64,
    registration_client_name_max_bytes: usize,
    registration_redirect_uri_limit: usize,
    registration_redirect_uri_max_bytes: usize,
    registration_body_limit_bytes: usize,
    device_request_lifetime_seconds: u64,
    device_poll_interval_seconds: u64,
    device_rate_limit: u32,
    device_rate_window_seconds: u64,
    device_verification_rate_limit: u32,
    device_verification_rate_window_seconds: u64,
    sign_up: SignUpMode,
    issuers: Vec<IssuerConfig>,
    agent_sign_in_limit: FieldPresence,
    agent_sign_in_rate_limit: FieldPresence,
}

impl Default for RawConfig {
    fn default() -> Self {
        let base = Config::default();
        Self {
            hash_key: base.hash_key,
            registration_rate_limit: base.registration_rate_limit,
            registration_rate_window_seconds: base.registration_rate_window_seconds,
            access_token_lifetime_seconds: base.access_token_lifetime_seconds,
            refresh_token_lifetime_seconds: base.refresh_token_lifetime_seconds,
            registration_client_name_max_bytes: base.registration_client_name_max_bytes,
            registration_redirect_uri_limit: base.registration_redirect_uri_limit,
            registration_redirect_uri_max_bytes: base.registration_redirect_uri_max_bytes,
            registration_body_limit_bytes: base.registration_body_limit_bytes,
            device_request_lifetime_seconds: base.device_request_lifetime_seconds,
            device_poll_interval_seconds: base.device_poll_interval_seconds,
            device_rate_limit: base.device_rate_limit,
            device_rate_window_seconds: base.device_rate_window_seconds,
            device_verification_rate_limit: base.device_verification_rate_limit,
            device_verification_rate_window_seconds: base.device_verification_rate_window_seconds,
            sign_up: base.sign_up,
            issuers: base.issuers,
            agent_sign_in_limit: FieldPresence::Absent,
            agent_sign_in_rate_limit: FieldPresence::Absent,
        }
    }
}

impl From<RawConfig> for Config {
    fn from(raw: RawConfig) -> Self {
        let mut diagnostics = Vec::new();
        let agent_sign_in_limit = parse_positive_u32(
            "identity.agent_sign_in_limit",
            raw.agent_sign_in_limit,
            DEFAULT_AGENT_SIGN_IN_LIMIT,
            &mut diagnostics,
        );
        let agent_sign_in_rate_limit = parse_positive_u32(
            "identity.agent_sign_in_rate_limit",
            raw.agent_sign_in_rate_limit,
            DEFAULT_AGENT_SIGN_IN_RATE_LIMIT,
            &mut diagnostics,
        );
        Self {
            hash_key: raw.hash_key,
            registration_rate_limit: raw.registration_rate_limit,
            registration_rate_window_seconds: raw.registration_rate_window_seconds,
            access_token_lifetime_seconds: raw.access_token_lifetime_seconds,
            refresh_token_lifetime_seconds: raw.refresh_token_lifetime_seconds,
            registration_client_name_max_bytes: raw.registration_client_name_max_bytes,
            registration_redirect_uri_limit: raw.registration_redirect_uri_limit,
            registration_redirect_uri_max_bytes: raw.registration_redirect_uri_max_bytes,
            registration_body_limit_bytes: raw.registration_body_limit_bytes,
            device_request_lifetime_seconds: raw.device_request_lifetime_seconds,
            device_poll_interval_seconds: raw.device_poll_interval_seconds,
            device_rate_limit: raw.device_rate_limit,
            device_rate_window_seconds: raw.device_rate_window_seconds,
            device_verification_rate_limit: raw.device_verification_rate_limit,
            device_verification_rate_window_seconds: raw.device_verification_rate_window_seconds,
            sign_up: raw.sign_up,
            issuers: raw.issuers,
            agent_sign_in_limit,
            agent_sign_in_rate_limit,
            diagnostics,
            loaded_from_serde: true,
        }
    }
}

fn omitted_diagnostic(key: &'static str, default: u32) -> ConfigDiagnostic {
    ConfigDiagnostic {
        level: DiagnosticLevel::Info,
        key,
        message: format!("{key} is not set; using the default {default}"),
    }
}

fn parse_positive_u32(
    key: &'static str,
    raw: FieldPresence,
    default: u32,
    diagnostics: &mut Vec<ConfigDiagnostic>,
) -> u32 {
    let FieldPresence::Present(value) = raw else {
        diagnostics.push(omitted_diagnostic(key, default));
        return default;
    };
    match parse_u32_value(&value) {
        Ok(parsed) => parsed,
        Err(reason) => {
            diagnostics.push(ConfigDiagnostic {
                level: DiagnosticLevel::Warn,
                key,
                message: format!("{key} is invalid ({reason}); using the default {default}"),
            });
            default
        }
    }
}

fn parse_u32_value(value: &Value) -> Result<u32, &'static str> {
    match value {
        Value::Number(number) => {
            if let Some(unsigned) = number.as_u64() {
                if unsigned == 0 {
                    Err("must be >= 1")
                } else {
                    u32::try_from(unsigned).map_err(|_| "exceeds maximum 32-bit integer")
                }
            } else if number.as_i64().is_some_and(|signed| signed <= 0) {
                Err("must be >= 1")
            } else {
                Err("expected a positive integer")
            }
        }
        Value::String(text) => {
            if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
                let parsed = text
                    .parse::<u32>()
                    .map_err(|_| "exceeds maximum 32-bit integer")?;
                if parsed == 0 {
                    Err("must be >= 1")
                } else {
                    Ok(parsed)
                }
            } else if text
                .strip_prefix('-')
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            {
                Err("must be >= 1")
            } else {
                Err("expected a positive integer")
            }
        }
        _ => Err("expected a positive integer"),
    }
}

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
