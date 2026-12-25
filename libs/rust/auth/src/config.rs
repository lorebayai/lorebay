use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group};
use lorebay_http::DEFAULT_QUICK_REQUEST_TIMEOUT;
use lorebay_types::{HashKey, Secret};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::rate_limit::FixedRateLimit;
use crate::{AgentSignInTimers, SignUpMode};

pub use history::*;

pub(crate) use history::{
    DEFAULT_ENDED_SESSIONS, DEFAULT_ENDED_SIGN_INS, DEFAULT_OLD_SETUP_LINKS, DEFAULT_UNUSED_DEVICES,
};

mod history;

/// A CLI sign-in unused for this long has ended.
pub(crate) const CLI_INACTIVITY_SECONDS: u64 = 90 * 86_400;

/// The server config's `identity` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    /// Required shared HMAC key: 64 lowercase hexadecimal characters.
    #[builder(default = None)]
    pub hash_key: Option<Secret<String>>,
    /// Clients stored, and requests refused as invalid counted apart, per client address in each window; positive, 200 by default.
    #[builder(default = None)]
    pub registration_rate_limit: Option<u32>,
    /// Client-registration rate window in seconds; positive, 3600 by default.
    #[builder(default = None)]
    pub registration_rate_window_seconds: Option<u64>,
    /// Sign-ups with a setup link per client address, and confirm-link requests per account and per link, in each window; positive, 10 by default.
    #[builder(default = None)]
    pub sign_up_rate_limit: Option<u32>,
    /// Sign-up rate window in seconds, `1` to 3650 days; 3600 by default.
    #[builder(default = None)]
    pub sign_up_rate_window_seconds: Option<u64>,
    /// Emails the server sends in a day to one address someone typed; positive, 10 by default.
    #[builder(default = None)]
    pub emails_per_address_per_day: Option<u32>,
    /// Access-token lifetime in seconds, `1` to 3650 days; 900 by default.
    #[builder(default = None)]
    pub access_token_lifetime_seconds: Option<u64>,
    /// Refresh-token lifetime in seconds, `1` to 3650 days; 91 days by default.
    #[builder(default = None)]
    pub refresh_token_lifetime_seconds: Option<u64>,
    /// Maximum UTF-8 byte length of a registered client name; positive, 256 by default.
    #[builder(default = None)]
    pub registration_client_name_max_bytes: Option<usize>,
    /// Maximum number of redirect URIs in one client registration; positive, 4 by default.
    #[builder(default = None)]
    pub registration_redirect_uri_limit: Option<usize>,
    /// Maximum UTF-8 byte length of each registered redirect URI; positive, 2048 by default.
    #[builder(default = None)]
    pub registration_redirect_uri_max_bytes: Option<usize>,
    /// Maximum client-registration request body size in bytes; positive, 65536 by default.
    #[builder(default = None)]
    pub registration_body_limit_bytes: Option<usize>,
    /// Time in seconds before a device sign-in request expires, `1` to 3650 days; 600 by default.
    #[builder(default = None)]
    pub device_request_lifetime_seconds: Option<u64>,
    /// Initial device sign-in polling interval in seconds, below the request's lifetime; 5 by default.
    #[builder(default = None)]
    pub device_poll_interval_seconds: Option<u64>,
    /// Maximum device-code requests per client address in each window; positive, 10 by default.
    #[builder(default = None)]
    pub device_rate_limit: Option<u32>,
    /// Device-code request rate window in seconds, `1` to 3650 days; 60 by default.
    #[builder(default = None)]
    pub device_rate_window_seconds: Option<u64>,
    /// Maximum device verification attempts per client address in each window; positive, 10 by default.
    #[builder(default = None)]
    pub device_verification_rate_limit: Option<u32>,
    /// Device verification rate window in seconds, `1` to 3650 days; 60 by default.
    #[builder(default = None)]
    pub device_verification_rate_window_seconds: Option<u64>,
    /// Maximum age of a qualifying sign-in for a write that asks for one, `0s` to `3650d`; `0s`, the default, disables the time window.
    #[builder(default = None)]
    pub fresh_sign_in_for: Option<DurationText>,
    /// Maximum age of a qualifying browser sign-in that can read or decide a CLI device request, `1s` to `3650d`; `12h` by default.
    #[builder(default = None)]
    pub cli_code_sign_in_within: Option<DurationText>,
    /// Who may make an account: `open`, `invite_only`, `allowlist` or `closed`.
    #[builder(default = SignUpMode::InviteOnly)]
    pub sign_up: SignUpMode,
    /// Outside issuers whose tokens the server takes beside its own.
    #[builder(default = Vec::new())]
    pub issuers: Vec<IssuerConfig>,
    /// Maximum live agent sign-ins per account per tenant; positive, 25 by default.
    #[builder(default = None)]
    pub agent_sign_in_limit: Option<u32>,
    /// Maximum new agent sign-in starts per account per fixed hour; positive, 20 by default.
    #[builder(default = None)]
    pub agent_sign_in_rate_limit: Option<u32>,
    /// Whether apps can connect with a client metadata document, which the server reads over HTTPS.
    #[builder(default = true)]
    pub client_metadata_documents: bool,
    /// Least time between saves of an agent sign-in's last use, `1s` to `3650d`; `1m` by default.
    #[builder(default = None)]
    pub agent_use_saved_every: Option<DurationText>,
    /// Maximum spaces one setup link can name; positive, 20 by default.
    #[builder(default = None)]
    pub setup_link_space_limit: Option<usize>,
}

/// Auth's checked numbers, each unset one at its default.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Settings {
    pub access_token_lifetime: Duration,
    pub refresh_token_lifetime: Duration,
    pub(crate) registration_window: FixedRateLimit,
    pub(crate) sign_up_window: FixedRateLimit,
    pub(crate) email_address_window: FixedRateLimit,
    pub(crate) device_window: FixedRateLimit,
    pub(crate) device_verification_window: FixedRateLimit,
    pub registration_client_name_max_bytes: usize,
    pub registration_redirect_uri_limit: usize,
    pub registration_redirect_uri_max_bytes: usize,
    pub registration_body_limit_bytes: usize,
    pub device_request_lifetime: Duration,
    pub device_poll_interval: Duration,
    pub fresh_sign_in_for: Duration,
    pub cli_code_sign_in_within: Duration,
    pub agent_sign_in_limit: u32,
    pub agent_sign_in_rate_limit: NonZeroU32,
    pub agent_use_saved_every: Duration,
    pub setup_link_space_limit: usize,
    /// From `timers`: `TimersConfig::check` sets it over the default.
    pub oauth_client_unused: Duration,
    /// From `history`: `HistoryConfig::check` sets these four over the defaults.
    pub ended_sign_ins: Duration,
    pub ended_sessions: Duration,
    pub unused_devices: Duration,
    pub old_setup_links: Duration,
    /// From `capacity`: the time for a short call. The server sets it over the default.
    pub quick_request_timeout: Duration,
    /// From `capacity`: the time for one journal call. The server sets it over the default.
    pub storage_timeout: Duration,
    /// From `capacity`: the time for one try of a key provider's call. The server sets it over the default.
    pub provider_timeout: Duration,
    /// From `capacity`: `CapacityConfig::check` sets these over the defaults.
    pub(crate) ipv6_group: u8,
    pub(crate) account_changes_at_once: usize,
}

/// The `capacity` keys auth reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// The leading bits of an IPv6 address that count as one client, 48 to 64; 64 by default.
    pub ipv6_group: Option<i64>,
    /// Account changes one pass finishes side by side, 1 to 64; 8 by default.
    pub account_changes_at_once: Option<i64>,
}

/// The `timers` keys auth reads, as written; each `1s` to `3650d`.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TimersConfig {
    #[builder(default = None)]
    pub sign_in_unused: Option<DurationText>,
    #[builder(default = None)]
    pub sign_in_disconnect: Option<DurationText>,
    #[builder(default = None)]
    pub oauth_client_unused: Option<DurationText>,
}

/// Configures trust in one outside token issuer.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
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
#[serde(default)]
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

impl Settings {
    /// How long one change of an email or password holds its account.
    pub(crate) fn change_claim_millis(&self) -> i64 {
        // A claim has to outlive the call to the account store that it covers.
        let claim = MIN_CHANGE_CLAIM.max(self.quick_request_timeout * 3);
        i64::try_from(claim.as_millis()).unwrap_or(i64::MAX)
    }
}

impl Config {
    /// Checks identity settings through `group` without revealing secret values, and builds the numbers.
    pub fn check(&self, group: &mut Group<'_>) -> Settings {
        let key = self.hash_key.as_ref().map(Secret::expose);
        if !key.is_some_and(|key| HashKey::from_hex(key).is_ok()) {
            group.refuse("hash_key", "64 lowercase hexadecimal characters");
        }
        let [
            fresh_sign_in_for,
            cli_code_sign_in_within,
            agent_use_saved_every,
        ] = self.check_durations(group);
        self.check_issuers(group);
        let [
            registration_window,
            sign_up_window,
            device_window,
            device_verification_window,
        ] = self.check_rate_windows(group);
        let email_address_window = self.check_email_window(group);
        let [access_token_lifetime, refresh_token_lifetime] = self.check_token_lifetimes(group);
        let [
            registration_client_name_max_bytes,
            registration_redirect_uri_limit,
            registration_redirect_uri_max_bytes,
            registration_body_limit_bytes,
            setup_link_space_limit,
        ] = self.check_sizes(group);
        let [device_request_lifetime, device_poll_interval] = self.check_device(group);
        let (agent_sign_in_limit, agent_sign_in_rate_limit) = self.check_agent_limits(group);
        Settings {
            access_token_lifetime,
            refresh_token_lifetime,
            registration_window,
            sign_up_window,
            email_address_window,
            device_window,
            device_verification_window,
            registration_client_name_max_bytes,
            registration_redirect_uri_limit,
            registration_redirect_uri_max_bytes,
            registration_body_limit_bytes,
            device_request_lifetime,
            device_poll_interval,
            fresh_sign_in_for,
            cli_code_sign_in_within,
            agent_sign_in_limit,
            agent_sign_in_rate_limit,
            agent_use_saved_every,
            setup_link_space_limit,
            oauth_client_unused: DEFAULT_OAUTH_CLIENT_UNUSED,
            ended_sign_ins: DEFAULT_ENDED_SIGN_INS,
            ended_sessions: DEFAULT_ENDED_SESSIONS,
            unused_devices: DEFAULT_UNUSED_DEVICES,
            old_setup_links: DEFAULT_OLD_SETUP_LINKS,
            quick_request_timeout: DEFAULT_QUICK_REQUEST_TIMEOUT,
            storage_timeout: lorebay_storage::Settings::default().storage_timeout,
            provider_timeout: lorebay_storage::Settings::default().provider_timeout,
            ipv6_group: DEFAULT_IPV6_GROUP,
            account_changes_at_once: DEFAULT_ACCOUNT_CHANGES_AT_ONCE,
        }
    }

    fn check_durations(&self, group: &mut Group<'_>) -> [Duration; 3] {
        [
            (
                "fresh_sign_in_for",
                &self.fresh_sign_in_for,
                Duration::ZERO,
                Duration::ZERO,
            ),
            (
                "cli_code_sign_in_within",
                &self.cli_code_sign_in_within,
                DEFAULT_CLI_CODE_SIGN_IN_WITHIN,
                SECOND,
            ),
            (
                "agent_use_saved_every",
                &self.agent_use_saved_every,
                DEFAULT_AGENT_USE_SAVED_EVERY,
                SECOND,
            ),
        ]
        .map(|(key, written, default, minimum)| {
            group
                .duration(key, written.as_ref(), default, minimum..=MAX_DURATION)
                .value
        })
    }

    fn check_issuers(&self, group: &mut Group<'_>) {
        let mut issuers = HashSet::new();
        for (index, issuer) in self.issuers.iter().enumerate() {
            let mut item = group.group(&format!("issuers[{index}]"));
            match validate_issuer_url(&issuer.issuer) {
                Ok(url) if url.query().is_some() => {
                    item.refuse("issuer", "a URL without a query");
                }
                Ok(_) => {}
                Err(reason) => item.refuse("issuer", reason),
            }
            if !issuers.insert(issuer.issuer.as_str()) {
                item.refuse("issuer", "unique among outside issuers");
            }
            if let Err(reason) = validate_issuer_url(&issuer.jwks_uri) {
                item.refuse("jwks_uri", reason);
            }
            if issuer.audience.is_empty() {
                item.refuse("audience", "nonempty");
            }
            issuer.claims.check(&mut item.group("claims"));
        }
    }

    /// The registration, sign-up, device and device-verification windows, in that order.
    fn check_rate_windows(&self, group: &mut Group<'_>) -> [FixedRateLimit; 4] {
        let [registration, sign_up, device, verification] = [
            (
                "registration_rate_limit",
                self.registration_rate_limit,
                DEFAULT_REGISTRATION_RATE_LIMIT,
            ),
            (
                "sign_up_rate_limit",
                self.sign_up_rate_limit,
                DEFAULT_SIGN_UP_RATE_LIMIT,
            ),
            (
                "device_rate_limit",
                self.device_rate_limit,
                DEFAULT_DEVICE_RATE_LIMIT,
            ),
            (
                "device_verification_rate_limit",
                self.device_verification_rate_limit,
                DEFAULT_DEVICE_VERIFICATION_RATE_LIMIT,
            ),
        ]
        .map(|(key, written, default)| group.count(key, written, default, 1..));
        // Unlike the other three, the registration window has no upper bound.
        let registration_seconds = group.count(
            "registration_rate_window_seconds",
            self.registration_rate_window_seconds,
            DEFAULT_REGISTRATION_RATE_WINDOW_SECONDS,
            1..,
        );
        let [sign_up_seconds, device_seconds, verification_seconds] = [
            (
                "sign_up_rate_window_seconds",
                self.sign_up_rate_window_seconds,
                DEFAULT_SIGN_UP_RATE_WINDOW_SECONDS,
            ),
            (
                "device_rate_window_seconds",
                self.device_rate_window_seconds,
                DEFAULT_DEVICE_RATE_WINDOW_SECONDS,
            ),
            (
                "device_verification_rate_window_seconds",
                self.device_verification_rate_window_seconds,
                DEFAULT_DEVICE_VERIFICATION_RATE_WINDOW_SECONDS,
            ),
        ]
        .map(|(key, written, default)| {
            group.count(key, written, default, 1..=MAX_DURATION.as_secs())
        });
        [
            rate_window(&registration, &registration_seconds),
            rate_window(&sign_up, &sign_up_seconds),
            rate_window(&device, &device_seconds),
            rate_window(&verification, &verification_seconds),
        ]
    }

    fn check_email_window(&self, group: &mut Group<'_>) -> FixedRateLimit {
        let limit = group.count(
            "emails_per_address_per_day",
            self.emails_per_address_per_day,
            DEFAULT_EMAILS_PER_ADDRESS_PER_DAY,
            1..,
        );
        FixedRateLimit::new(EMAIL_ADDRESS_WINDOW, positive(limit.value))
    }

    fn check_token_lifetimes(&self, group: &mut Group<'_>) -> [Duration; 2] {
        [
            (
                "access_token_lifetime_seconds",
                self.access_token_lifetime_seconds,
                DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS,
            ),
            (
                "refresh_token_lifetime_seconds",
                self.refresh_token_lifetime_seconds,
                DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS,
            ),
        ]
        .map(|(key, written, default)| {
            let seconds = group.count(key, written, default, 1..=MAX_DURATION.as_secs());
            Duration::from_secs(seconds.value)
        })
    }

    /// The registration's four sizes and the setup link's space limit, in that order.
    fn check_sizes(&self, group: &mut Group<'_>) -> [usize; 5] {
        [
            (
                "registration_client_name_max_bytes",
                self.registration_client_name_max_bytes,
                DEFAULT_REGISTRATION_CLIENT_NAME_MAX_BYTES,
            ),
            (
                "registration_redirect_uri_limit",
                self.registration_redirect_uri_limit,
                DEFAULT_REGISTRATION_REDIRECT_URI_LIMIT,
            ),
            (
                "registration_redirect_uri_max_bytes",
                self.registration_redirect_uri_max_bytes,
                DEFAULT_REGISTRATION_REDIRECT_URI_MAX_BYTES,
            ),
            (
                "registration_body_limit_bytes",
                self.registration_body_limit_bytes,
                DEFAULT_REGISTRATION_BODY_LIMIT_BYTES,
            ),
            (
                "setup_link_space_limit",
                self.setup_link_space_limit,
                DEFAULT_SETUP_LINK_SPACE_LIMIT,
            ),
        ]
        .map(|(key, written, default)| group.count(key, written, default, 1..).value)
    }

    fn check_device(&self, group: &mut Group<'_>) -> [Duration; 2] {
        let lifetime = group.count(
            "device_request_lifetime_seconds",
            self.device_request_lifetime_seconds,
            DEFAULT_DEVICE_REQUEST_LIFETIME_SECONDS,
            1..=MAX_DURATION.as_secs(),
        );
        let poll = group.count(
            "device_poll_interval_seconds",
            self.device_poll_interval_seconds,
            DEFAULT_DEVICE_POLL_INTERVAL_SECONDS,
            1..=MAX_DURATION.as_secs(),
        );
        if poll.value >= lifetime.value {
            let allowed = match lifetime.value {
                ..=1 => "less than 1".to_owned(),
                2 => "1".to_owned(),
                max => format!("1 to {}", max - 1),
            };
            group.refuse_number(&poll, allowed, &[&lifetime]);
        }
        [lifetime, poll].map(|seconds| Duration::from_secs(seconds.value))
    }

    /// The live sign-in limit and the hourly start limit.
    fn check_agent_limits(&self, group: &mut Group<'_>) -> (u32, NonZeroU32) {
        let live = group.count(
            "agent_sign_in_limit",
            self.agent_sign_in_limit,
            DEFAULT_AGENT_SIGN_IN_LIMIT,
            1..,
        );
        let starts = group.count(
            "agent_sign_in_rate_limit",
            self.agent_sign_in_rate_limit,
            DEFAULT_AGENT_SIGN_IN_RATE_LIMIT,
            1..,
        );
        (live.value, positive(starts.value))
    }
}

impl TimersConfig {
    /// Checks auth's timers through the `timers` group, sets `settings.oauth_client_unused` and builds
    /// the agent sign-in timers, which list an ended sign-in for `settings.ended_sign_ins`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) -> AgentSignInTimers {
        let [unused, disconnect, oauth_client_unused] = [
            (
                "sign_in_unused",
                &self.sign_in_unused,
                DEFAULT_SIGN_IN_UNUSED,
            ),
            (
                "sign_in_disconnect",
                &self.sign_in_disconnect,
                DEFAULT_SIGN_IN_DISCONNECT,
            ),
            (
                "oauth_client_unused",
                &self.oauth_client_unused,
                DEFAULT_OAUTH_CLIENT_UNUSED,
            ),
        ]
        .map(|(key, written, default)| {
            group
                .duration(key, written.as_ref(), default, DURATION_RANGE)
                .value
        });
        settings.oauth_client_unused = oauth_client_unused;
        AgentSignInTimers::builder()
            .unused(unused)
            .disconnect(disconnect)
            .retention(settings.ended_sign_ins)
            .build()
    }
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group and sets them in `settings`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        let ipv6_group = advanced.count(
            "ipv6_group",
            self.ipv6_group,
            DEFAULT_IPV6_GROUP,
            IPV6_GROUP_RANGE,
        );
        settings.ipv6_group = ipv6_group.value;
        let at_once = advanced.count(
            "account_changes_at_once",
            self.account_changes_at_once,
            DEFAULT_ACCOUNT_CHANGES_AT_ONCE,
            ACCOUNT_CHANGES_AT_ONCE_RANGE,
        );
        settings.account_changes_at_once = at_once.value;
    }
}

impl Default for ClaimsConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl ClaimsConfig {
    fn check(&self, group: &mut Group<'_>) {
        if self.session.is_empty() {
            group.refuse("session", "nonempty");
        }
        if self.amr.is_empty() {
            group.refuse("amr", "nonempty");
        }
        if self.name.is_empty() || self.name.iter().any(String::is_empty) {
            group.refuse("name", "nonempty");
        }
        if self.username.is_empty() || self.username.iter().any(String::is_empty) {
            group.refuse("username", "nonempty");
        }
        if let Err(reason) = self.validate_fresh_methods() {
            group.refuse("fresh_methods", reason);
        }
    }

    fn validate_fresh_methods(&self) -> Result<(), &'static str> {
        if self.fresh_auth_time && self.fresh_methods.is_empty() {
            return Err("listed methods when fresh_auth_time is enabled");
        }
        if self.fresh_methods.iter().any(|name| {
            name.is_empty()
                || name.len() > 64
                || NONQUALIFYING_METHODS
                    .iter()
                    .any(|excluded| name.eq_ignore_ascii_case(excluded))
        }) {
            return Err("qualifying first-factor methods of 1 to 64 bytes");
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

const SECOND: Duration = Duration::from_secs(1);
const MAX_DURATION: Duration = Duration::from_secs(3650 * 86_400);
const DEFAULT_SIGN_IN_UNUSED: Duration = Duration::from_secs(45 * 86_400);
const DEFAULT_SIGN_IN_DISCONNECT: Duration = Duration::from_secs(90 * 86_400);
const DEFAULT_OAUTH_CLIENT_UNUSED: Duration = Duration::from_secs(7 * 86_400);
const DEFAULT_ACCESS_TOKEN_LIFETIME_SECONDS: u64 = 900;
const DEFAULT_AGENT_SIGN_IN_LIMIT: u32 = 25;
const DEFAULT_AGENT_SIGN_IN_RATE_LIMIT: u32 = 20;
// A day past the unused limit, so an idle CLI sign-in ends as "unused", not "expired".
const DEFAULT_REFRESH_TOKEN_LIFETIME_SECONDS: u64 = CLI_INACTIVITY_SECONDS + 86_400;
const DEFAULT_REGISTRATION_RATE_LIMIT: u32 = 200;
const DEFAULT_SETUP_LINK_SPACE_LIMIT: usize = 20;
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
const DEFAULT_EMAILS_PER_ADDRESS_PER_DAY: u32 = 10;
// The setting's name fixes the window at a day.
const EMAIL_ADDRESS_WINDOW: Duration = Duration::from_secs(86_400);
const DEFAULT_CLI_CODE_SIGN_IN_WITHIN: Duration = Duration::from_secs(12 * 3600);
const DEFAULT_AGENT_USE_SAVED_EVERY: Duration = Duration::from_secs(60);
const DEFAULT_IPV6_GROUP: u8 = 64;
const IPV6_GROUP_RANGE: RangeInclusive<u8> = 48..=64;
const DEFAULT_ACCOUNT_CHANGES_AT_ONCE: usize = 8;
const ACCOUNT_CHANGES_AT_ONCE_RANGE: RangeInclusive<usize> = 1..=64;
const MIN_CHANGE_CLAIM: Duration = Duration::from_secs(30);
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
fn positive(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap_or(NonZeroU32::MIN)
}

fn rate_window(limit: &Checked<u32>, seconds: &Checked<u64>) -> FixedRateLimit {
    FixedRateLimit::new(Duration::from_secs(seconds.value), positive(limit.value))
}

fn validate_issuer_url(value: &str) -> Result<Url, &'static str> {
    let url = Url::parse(value).map_err(|_| "a valid URL")?;
    let host = url.host().ok_or("a URL with a host")?;
    let loopback = match host {
        Host::Domain("localhost") => true,
        Host::Ipv4(address) => address == Ipv4Addr::LOCALHOST,
        Host::Ipv6(address) => address == Ipv6Addr::LOCALHOST,
        _ => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback) {
        return Err("HTTPS or HTTP with a loopback host (127.0.0.1, ::1, or localhost)");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("a URL without a username or password");
    }
    if url.fragment().is_some() {
        return Err("a URL without a fragment");
    }
    Ok(url)
}
