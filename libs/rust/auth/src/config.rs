use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use lorebay_config::{
    ConfigDiagnostic, DiagnosticLevel, FieldPresence, SectionsError, parse_whole_duration,
};
use lorebay_database::WRITE_BOUND;
use lorebay_types::{HashKey, Secret};
use serde::Deserialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::SignUpMode;

/// A CLI sign-in unused for this long has ended.
pub(crate) const CLI_INACTIVITY_SECONDS: u64 = 90 * 86_400;

/// The server config's `identity` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(try_from = "RawConfig")]
pub struct Config {
    /// Required shared HMAC key: 64 lowercase hexadecimal characters.
    #[builder(default = None)]
    pub hash_key: Option<Secret<String>>,
    /// Clients stored, and requests refused as invalid counted apart, per client address in each window; must be positive.
    #[builder(default = DEFAULT_REGISTRATION_RATE_LIMIT)]
    pub registration_rate_limit: u32,
    /// Client-registration rate window in seconds; must be positive.
    #[builder(default = DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS)]
    pub registration_rate_window_seconds: u64,
    /// Sign-ups with a setup link per client address, and confirm-link requests per account and per link, in each window; must be positive.
    #[builder(default = DEFAULT_SIGN_UP_RATE_LIMIT)]
    pub sign_up_rate_limit: u32,
    /// Sign-up rate window in seconds; must be positive.
    #[builder(default = DEFAULT_SIGN_UP_RATE_WINDOW_SECONDS)]
    pub sign_up_rate_window_seconds: u64,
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
    /// Maximum age of a qualifying sign-in for a write that asks for one. Zero disables the time window.
    #[builder(default = Duration::ZERO)]
    pub fresh_sign_in_for: Duration,
    /// Maximum age of a qualifying browser sign-in that can read or decide a CLI device request.
    #[builder(default = DEFAULT_CLI_CODE_SIGN_IN_WITHIN)]
    pub cli_code_sign_in_within: Duration,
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
    /// Whether apps can connect with a client metadata document, which the server reads over HTTPS.
    #[builder(default = true)]
    pub client_metadata_documents: bool,
    /// The least time between two saves of an agent sign-in's last use: whole seconds, at least one.
    #[builder(default = DEFAULT_AGENT_USE_SAVED_EVERY)]
    pub agent_use_saved_every: Duration,
    /// The longest one save of a sign-in's last use may take, in milliseconds, from 1 to 1000.
    #[builder(default = DEFAULT_SIGN_IN_USE_SAVED_WITHIN_MS)]
    pub sign_in_use_saved_within_ms: u64,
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
    /// The issuer's documented first-factor method names.
    #[builder(default = Vec::new())]
    pub fresh_methods: Vec<String>,
    /// Whether the issuer documents `auth_time` as the sign-in time for string methods.
    #[builder(default = false)]
    pub fresh_auth_time: bool,
    /// The path to the person's name: a claim, then members of object claims.
    #[builder(default = vec!["name".to_owned()])]
    pub name: Vec<String>,
    /// The path to the person's username at the issuer.
    #[builder(default = vec!["preferred_username".to_owned()])]
    pub username: Vec<String>,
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
        self.validate_durations()?;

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
            for (field, path) in [
                ("claims.name", &issuer.claims.name),
                ("claims.username", &issuer.claims.username),
            ] {
                if path.is_empty() || path.iter().any(String::is_empty) {
                    return Err(invalid(field, "must be nonempty"));
                }
            }
            issuer
                .claims
                .validate_fresh_methods()
                .map_err(|reason| invalid("claims.fresh_methods", reason))?;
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

    fn validate_durations(&self) -> Result<(), SectionsError> {
        FRESH_SIGN_IN_FOR.check(Some(self.fresh_sign_in_for))?;
        CLI_CODE_SIGN_IN_WITHIN.check(Some(self.cli_code_sign_in_within))?;
        AGENT_USE_SAVED_EVERY.check(Some(self.agent_use_saved_every))?;
        if !(1..=MAX_SIGN_IN_USE_SAVED_WITHIN_MS).contains(&self.sign_in_use_saved_within_ms) {
            return Err(SectionsError::Invalid {
                key: "identity.sign_in_use_saved_within_ms".into(),
                reason: format!("must be between 1 and {MAX_SIGN_IN_USE_SAVED_WITHIN_MS}"),
            });
        }
        Ok(())
    }
}

impl Default for ClaimsConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ClaimsConfig {
    fn validate_fresh_methods(&self) -> Result<(), &'static str> {
        if self.fresh_auth_time && self.fresh_methods.is_empty() {
            return Err("must list methods when fresh_auth_time is enabled");
        }
        if self.fresh_methods.iter().any(|name| {
            name.is_empty()
                || name.len() > 64
                || NONQUALIFYING_METHODS
                    .iter()
                    .any(|excluded| name.eq_ignore_ascii_case(excluded))
        }) {
            return Err("must name only qualifying first-factor methods of 1 to 64 bytes");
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
const DEFAULT_AGENT_SIGN_IN_LIMIT: u32 = 25;
const DEFAULT_AGENT_SIGN_IN_RATE_LIMIT: u32 = 20;
// A day past the unused limit, so an idle CLI sign-in ends as "unused", not "expired".
const DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS: u64 = CLI_INACTIVITY_SECONDS + 86_400;
const DEFAULT_REGISTRATION_RATE_LIMIT: u32 = 200;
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
const DEFAULT_SIGN_UP_RATE_LIMIT: u32 = 10;
const DEFAULT_SIGN_UP_RATE_WINDOW_SECONDS: u64 = 3600;
const DEFAULT_CLI_CODE_SIGN_IN_WITHIN: Duration = Duration::from_secs(12 * 3600);
const DEFAULT_AGENT_USE_SAVED_EVERY: Duration = Duration::from_secs(60);
const DEFAULT_SIGN_IN_USE_SAVED_WITHIN_MS: u64 = 250;
// The database ends a write at its own bound, so a longer limit would never apply.
const MAX_SIGN_IN_USE_SAVED_WITHIN_MS: u64 = WRITE_BOUND.as_secs() * 1000;
const MAX_SIGN_IN_WINDOW: Duration = Duration::from_secs(3650 * 86400);
const NONQUALIFYING_METHODS: &[&str] = &[
    "agent_sign_in",
    "anonymous",
    "cli_sign_in",
    "email_change",
    "email_link",
    "email_otp",
    "invite",
    "magiclink",
    "mca",
    "mfa",
    "otp",
    "recovery",
    "refresh",
    "sms",
    "token_refresh",
    "totp",
];
const FRESH_SIGN_IN_FOR: SignInWindow = SignInWindow {
    key: "identity.fresh_sign_in_for",
    minimum: Duration::ZERO,
    default: Duration::ZERO,
};
const CLI_CODE_SIGN_IN_WITHIN: SignInWindow = SignInWindow {
    key: "identity.cli_code_sign_in_within",
    minimum: Duration::from_secs(1),
    default: DEFAULT_CLI_CODE_SIGN_IN_WITHIN,
};
const AGENT_USE_SAVED_EVERY: SignInWindow = SignInWindow {
    key: "identity.agent_use_saved_every",
    minimum: Duration::from_secs(1),
    default: DEFAULT_AGENT_USE_SAVED_EVERY,
};

struct SignInWindow {
    key: &'static str,
    minimum: Duration,
    default: Duration,
}

impl SignInWindow {
    fn parse(&self, raw: FieldPresence) -> Result<Duration, SectionsError> {
        match raw {
            FieldPresence::Absent => Ok(self.default),
            FieldPresence::Present(value) => {
                self.check(value.as_str().and_then(parse_whole_duration))
            }
        }
    }

    fn check(&self, duration: Option<Duration>) -> Result<Duration, SectionsError> {
        duration
            .filter(|value| {
                value.subsec_nanos() == 0 && (self.minimum..=MAX_SIGN_IN_WINDOW).contains(value)
            })
            .ok_or_else(|| SectionsError::Invalid {
                key: self.key.into(),
                reason: format!(
                    "expected a whole duration from {}s to 3650d",
                    self.minimum.as_secs()
                ),
            })
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
struct RawConfig {
    hash_key: Option<Secret<String>>,
    registration_rate_limit: u32,
    registration_rate_window_seconds: u64,
    sign_up_rate_limit: u32,
    sign_up_rate_window_seconds: u64,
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
    fresh_sign_in_for: FieldPresence,
    cli_code_sign_in_within: FieldPresence,
    sign_up: SignUpMode,
    issuers: Vec<IssuerConfig>,
    agent_sign_in_limit: FieldPresence,
    agent_sign_in_rate_limit: FieldPresence,
    client_metadata_documents: bool,
    agent_use_saved_every: FieldPresence,
    sign_in_use_saved_within_ms: u64,
}

impl Default for RawConfig {
    fn default() -> Self {
        let base = Config::default();
        Self {
            hash_key: base.hash_key,
            registration_rate_limit: base.registration_rate_limit,
            registration_rate_window_seconds: base.registration_rate_window_seconds,
            sign_up_rate_limit: base.sign_up_rate_limit,
            sign_up_rate_window_seconds: base.sign_up_rate_window_seconds,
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
            fresh_sign_in_for: FieldPresence::Absent,
            cli_code_sign_in_within: FieldPresence::Absent,
            sign_up: base.sign_up,
            issuers: base.issuers,
            agent_sign_in_limit: FieldPresence::Absent,
            agent_sign_in_rate_limit: FieldPresence::Absent,
            client_metadata_documents: base.client_metadata_documents,
            agent_use_saved_every: FieldPresence::Absent,
            sign_in_use_saved_within_ms: base.sign_in_use_saved_within_ms,
        }
    }
}

impl TryFrom<RawConfig> for Config {
    type Error = SectionsError;

    fn try_from(raw: RawConfig) -> Result<Self, Self::Error> {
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
        Ok(Self {
            hash_key: raw.hash_key,
            registration_rate_limit: raw.registration_rate_limit,
            registration_rate_window_seconds: raw.registration_rate_window_seconds,
            sign_up_rate_limit: raw.sign_up_rate_limit,
            sign_up_rate_window_seconds: raw.sign_up_rate_window_seconds,
            access_token_lifetime_seconds: raw.access_token_lifetime_seconds,
            refresh_token_lifetime_seconds: raw.refresh_token_lifetime_seconds,
            registration_client_name_max_bytes: raw.registration_client_name_max_bytes,
            registration_redirect_uri_limit: raw.registration_redirect_uri_limit,
            registration_redirect_uri_max_bytes: raw.registration_redirect_uri_max_bytes,
            registration_body_limit_bytes: raw.registration_body_limit_bytes,
            client_metadata_documents: raw.client_metadata_documents,
            agent_use_saved_every: AGENT_USE_SAVED_EVERY.parse(raw.agent_use_saved_every)?,
            sign_in_use_saved_within_ms: raw.sign_in_use_saved_within_ms,
            device_request_lifetime_seconds: raw.device_request_lifetime_seconds,
            device_poll_interval_seconds: raw.device_poll_interval_seconds,
            device_rate_limit: raw.device_rate_limit,
            device_rate_window_seconds: raw.device_rate_window_seconds,
            device_verification_rate_limit: raw.device_verification_rate_limit,
            device_verification_rate_window_seconds: raw.device_verification_rate_window_seconds,
            fresh_sign_in_for: FRESH_SIGN_IN_FOR.parse(raw.fresh_sign_in_for)?,
            cli_code_sign_in_within: CLI_CODE_SIGN_IN_WITHIN.parse(raw.cli_code_sign_in_within)?,
            sign_up: raw.sign_up,
            issuers: raw.issuers,
            agent_sign_in_limit,
            agent_sign_in_rate_limit,
            diagnostics,
            loaded_from_serde: true,
        })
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
