use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use lorebay_http::DEFAULT_QUICK_REQUEST_TIMEOUT;
use lorebay_types::{HashKey, Secret};
use serde::Deserialize;
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::SignUpMode;
use crate::domain::stored::{truncate_to, use_step};
use crate::rate_limit::FixedRateLimit;

pub use agents::*;
pub use history::*;
pub use sign_in::*;

pub(crate) use agents::{
    DEFAULT_AGENT_USE_SAVED_EVERY, DEFAULT_CHATS_PER_SIGN_IN, DEFAULT_OAUTH_CLIENT_UNUSED,
    DEFAULT_SIGN_IN_STARTS_PER_HOUR, DEFAULT_SIGN_INS_PER_PERSON,
};
pub(crate) use history::{
    DEFAULT_ENDED_SESSIONS, DEFAULT_ENDED_SIGN_INS, DEFAULT_OLD_SETUP_LINKS, DEFAULT_UNUSED_DEVICES,
};
pub(crate) use sign_in::{
    DAY, DEFAULT_DEVICE_STARTS, DEFAULT_EMAILS_PER_ADDRESS_PER_DAY, DEFAULT_OPERATOR_WAIT,
    DEFAULT_REGISTRATIONS_PER_HOUR, DEFAULT_TRIES_PER_HOUR, DEFAULT_WRONG_CODES, HOUR, MINUTE,
    window,
};

mod agents;
mod history;
mod sign_in;

/// Default rows read per previous-email clean-up step (`capacity.advanced.batches.previous_email_clean_up`).
pub const DEFAULT_PREVIOUS_EMAIL_CLEAN_UP_BATCH: u64 = 250;

/// The server config's `identity` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    /// Required shared HMAC key: 64 lowercase hexadecimal characters.
    #[builder(default = None)]
    pub hash_key: Option<Secret<String>>,
    /// Who may make an account: `open`, `invite_only`, `allowlist` or `closed`.
    #[builder(default = SignUpMode::InviteOnly)]
    pub sign_up: SignUpMode,
    /// Outside issuers whose tokens the server takes beside its own.
    #[builder(default = Vec::new())]
    pub issuers: Vec<IssuerConfig>,
    /// Whether apps can connect with a client metadata document, which the server reads over HTTPS.
    #[builder(default = true)]
    pub client_metadata_documents: bool,
    /// Personal token name length in bytes, 1 to 64; 64 by default.
    #[builder(default = None)]
    pub token_name_length: Option<i64>,
}

/// Auth's checked numbers, each unset one at its default.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Settings {
    /// Maximum personal token name length in bytes.
    pub token_name_length: usize,
    pub accounts_batch: u64,
    pub previous_email_clean_up_batch: u64,
    pub device_code_tries: usize,
    pub key_rotation_tries: u32,

    pub account_changes: Duration,
    pub sign_in_clean_up: Duration,
    /// From `sign_in`: `SignInConfig::check` sets these seventeen, to `clock`, over the defaults.
    pub browser_idle: Duration,
    pub cli_idle: Duration,
    pub access_token_lifetime: Duration,
    pub fresh_sign_in_for: Duration,
    pub cli_code_sign_in_within: Duration,
    pub refresh_reuse: Duration,
    pub authorization_code: Duration,
    pub step: Duration,
    pub first_sign_in: Duration,
    pub operator_wait: Duration,
    pub password: PasswordSettings,
    pub links: LinkSettings,
    pub device: DeviceSettings,
    pub registration: RegistrationSettings,
    pub app_document: AppDocumentSettings,
    pub provider: ProviderSettings,
    pub clock: ClockSettings,
    /// The rate windows, also from `sign_in`.
    pub(crate) registration_window: FixedRateLimit,
    pub(crate) sign_up_window: FixedRateLimit,
    pub(crate) email_address_window: FixedRateLimit,
    pub(crate) device_window: FixedRateLimit,
    pub(crate) device_verification_window: FixedRateLimit,
    /// From `agents`: `AgentsConfig::check` sets these five over the defaults.
    pub agent_sign_in_limit: u32,
    pub agent_sign_in_rate_limit: NonZeroU32,
    pub agent_use_saved_every: Duration,
    pub chats_per_sign_in: u64,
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
    /// From HTTP capacity: the IPv6 prefix shared by address-based limits.
    pub ipv6_group: u8,
    /// From `capacity`: `CapacityConfig::check` sets this over the default.
    pub(crate) account_changes_at_once: usize,
}

/// The `capacity` keys auth reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub accounts_batch: Option<i64>,
    pub previous_email_clean_up_batch: Option<i64>,
    pub device_code_tries: Option<i64>,
    pub key_rotation_tries: Option<i64>,

    pub account_changes: Option<DurationText>,
    pub sign_in_clean_up: Option<DurationText>,
    /// Account changes one pass finishes side by side, 1 to 64; 8 by default.
    pub account_changes_at_once: Option<i64>,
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
    /// Operator attestation for round trips that can reuse an open session, with the same freshness checks.
    #[builder(default = false)]
    pub fresh_provider_round_trip: bool,
    /// Uses a qualifying timed method as the sole freshness proof when binding a challenge.
    #[builder(default = false)]
    pub fresh_without_auth_time: bool,
    /// The path to the person's name: a claim, then members of object claims.
    #[builder(default = vec!["name".to_owned()])]
    pub name: Vec<String>,
    /// The path to the person's username at the issuer.
    #[builder(default = vec!["preferred_username".to_owned()])]
    pub username: Vec<String>,
}

impl Settings {
    /// The time a browser session's use at `now` is saved as.
    pub(crate) fn browser_use_at(&self, now: i64) -> i64 {
        truncate_to(now, use_step(self.browser_idle, self.access_token_lifetime))
    }

    /// The time a command-line sign-in's use at `now` is saved as.
    pub(crate) fn cli_use_at(&self, now: i64) -> i64 {
        truncate_to(now, use_step(self.cli_idle, self.access_token_lifetime))
    }

    /// How long one change of an email or password holds its account.
    pub(crate) fn change_claim_millis(&self) -> i64 {
        // A claim has to outlive the call to the account store that it covers.
        let claim = MIN_CHANGE_CLAIM.max(self.quick_request_timeout * 3);
        i64::try_from(claim.as_millis()).unwrap_or(i64::MAX)
    }
}

impl Config {
    /// Checks identity settings through `group` without revealing secret values, and builds the
    /// numbers at their defaults, for the other sections' checks to set.
    pub fn check(&self, group: &mut Group<'_>) -> Settings {
        let key = self.hash_key.as_ref().map(Secret::expose);
        if !key.is_some_and(|key| HashKey::from_hex(key).is_ok()) {
            group.refuse("hash_key", "64 lowercase hexadecimal characters");
        }
        self.check_issuers(group);
        let mut settings = Settings::default();
        group.counts([(
            "token_name_length",
            self.token_name_length,
            &mut settings.token_name_length,
            TOKEN_NAME_LENGTH_RANGE,
        )]);
        settings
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            token_name_length: 64,
            accounts_batch: 100,
            previous_email_clean_up_batch: DEFAULT_PREVIOUS_EMAIL_CLEAN_UP_BATCH,
            device_code_tries: 5,
            key_rotation_tries: 5,

            browser_idle: Duration::from_secs(400 * 86_400),
            cli_idle: Duration::from_secs(90 * 86_400),
            access_token_lifetime: Duration::from_secs(900),
            fresh_sign_in_for: Duration::from_secs(3600),
            cli_code_sign_in_within: Duration::from_secs(12 * 3600),
            refresh_reuse: Duration::from_secs(10),
            authorization_code: Duration::from_secs(300),
            step: Duration::from_secs(600),
            first_sign_in: Duration::from_secs(86_400),
            operator_wait: DEFAULT_OPERATOR_WAIT,
            password: PasswordSettings::default(),
            links: LinkSettings::default(),
            device: DeviceSettings::default(),
            registration: RegistrationSettings::default(),
            app_document: AppDocumentSettings::default(),
            provider: ProviderSettings::default(),
            clock: ClockSettings::default(),
            registration_window: window(HOUR, DEFAULT_REGISTRATIONS_PER_HOUR),
            sign_up_window: window(HOUR, DEFAULT_TRIES_PER_HOUR),
            email_address_window: window(DAY, DEFAULT_EMAILS_PER_ADDRESS_PER_DAY),
            device_window: window(MINUTE, DEFAULT_DEVICE_STARTS),
            device_verification_window: window(MINUTE, DEFAULT_WRONG_CODES),
            agent_sign_in_limit: DEFAULT_SIGN_INS_PER_PERSON.get(),
            agent_sign_in_rate_limit: DEFAULT_SIGN_IN_STARTS_PER_HOUR,
            agent_use_saved_every: DEFAULT_AGENT_USE_SAVED_EVERY,
            chats_per_sign_in: DEFAULT_CHATS_PER_SIGN_IN,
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
            account_changes: Duration::from_secs(30),
            sign_in_clean_up: Duration::from_secs(300),
        }
    }
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group and sets them in `settings`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        let at_once = advanced.count(
            "account_changes_at_once",
            self.account_changes_at_once,
            DEFAULT_ACCOUNT_CHANGES_AT_ONCE,
            ACCOUNT_CHANGES_AT_ONCE_RANGE,
        );
        settings.account_changes_at_once = at_once.value;
        self.check_paces(group, settings);
        self.check_batches(group, settings);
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
        if self.fresh_without_auth_time && (self.fresh_methods.is_empty() || self.fresh_auth_time) {
            return Err(
                "listed methods and no fresh_auth_time when fresh_without_auth_time is enabled",
            );
        }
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

const DEFAULT_IPV6_GROUP: u8 = 64;
// The database's personal_token_name_check caps stored names at 64 characters.
const TOKEN_NAME_LENGTH_RANGE: RangeInclusive<usize> = 1..=64;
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
/// Half of `leader` in whole seconds, at least `1s`: the unset value of a key that stays below it.
fn half_in_seconds(leader: Duration) -> Duration {
    Duration::from_secs((leader.as_secs() / 2).max(1))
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

impl CapacityConfig {
    /// Checks the pace keys in the server capacity tables.
    fn check_paces(&self, group: &mut Group<'_>, settings: &mut Settings) {
        group.group("advanced").group("paces").durations([
            (
                "account_changes",
                self.account_changes.as_ref(),
                &mut settings.account_changes,
                Duration::from_secs(1)..=Duration::from_secs(600),
            ),
            (
                "sign_in_clean_up",
                self.sign_in_clean_up.as_ref(),
                &mut settings.sign_in_clean_up,
                Duration::from_secs(10)..=Duration::from_secs(3600),
            ),
        ]);
    }
}

impl CapacityConfig {
    fn check_batches(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        advanced.group("batches").counts([
            (
                "accounts",
                self.accounts_batch,
                &mut settings.accounts_batch,
                1..=1000,
            ),
            (
                "previous_email_clean_up",
                self.previous_email_clean_up_batch,
                &mut settings.previous_email_clean_up_batch,
                10..=1000,
            ),
        ]);
        advanced.group("tries").counts([(
            "key_rotation",
            self.key_rotation_tries,
            &mut settings.key_rotation_tries,
            1..=20,
        )]);
        advanced.group("tries").counts([(
            "device_code",
            self.device_code_tries,
            &mut settings.device_code_tries,
            2..=20,
        )]);
    }
}
