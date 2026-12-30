use std::num::{NonZeroU32, NonZeroUsize};
use std::thread::available_parallelism;
use std::time::Duration;

use lorebay_config::{COUNT_RANGE, Checked, DURATION_RANGE, DurationText, Group, SizeText};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::{Settings, half_in_seconds};
use crate::rate_limit::FixedRateLimit;

/// The server config's `sign_in` section, as written; `check` sets the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct SignInConfig {
    /// How long a browser stays signed in unused, `1h` to `400d`; `400d` by default.
    pub browser_idle: Option<DurationText>,
    /// How long a command-line sign-in stays signed in unused, `2s` to `3650d`; `90d` by default.
    pub cli_idle: Option<DurationText>,
    /// Maximum age of a qualifying sign-in for a write that asks for one, `0s` to `3650d`; `0s`, the default, disables the time window.
    pub fresh_for: Option<DurationText>,
    /// The fewest characters a password takes, 8 to 64; 12 by default.
    pub password_min_length: Option<i64>,
    /// How long an invitation or reset link works, `1s` to `365d`; `72h` by default.
    pub setup_link: Option<DurationText>,
    pub advanced: SignInAdvancedConfig,
}

/// The `sign_in.advanced` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct SignInAdvancedConfig {
    /// Maximum age of a qualifying browser sign-in that can read or decide a CLI device request, `1m` to `30d`; `12h` by default.
    pub approve_cli_within: Option<DurationText>,
    /// Access-token lifetime, whole seconds from `1s` to `24h` and below every unused limit; `15m` by default, or half the shortest limit.
    pub access_token: Option<DurationText>,
    /// How long a replaced refresh token still answers, `0s` to `60s`; `10s` by default.
    pub refresh_reuse: Option<DurationText>,
    /// The most characters a password takes, 64 to 1,024; 128 by default.
    pub password_max_length: Option<i64>,
    pub password_tries: PasswordTriesConfig,
    pub password_hash: PasswordHashConfig,
    pub links: LinksConfig,
    pub device: DeviceConfig,
    pub registration: RegistrationConfig,
    pub app_document: AppDocumentConfig,
    /// How long an authorization code works, `30s` to `10m`; `5m` by default.
    pub authorization_code: Option<DurationText>,
    /// How long a fresh sign-in challenge, a consent hand-off and a step-up hand-off work, whole seconds from `1m` to `1h`; `10m` by default.
    pub step: Option<DurationText>,
    /// How old a hosted sign-in may be at its first use, `1h` to `history.advanced.ended_sessions`, at most `30d`; `24h` by default.
    pub first_sign_in: Option<DurationText>,
    /// How long an operator account close waits after its notice is accepted before `act finish`, `7d` to `90d`; `7d` by default.
    pub operator_wait: Option<DurationText>,
    pub provider: ProviderConfig,
    pub clock: ClockConfig,
}

/// The `sign_in.advanced.password_tries` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct PasswordTriesConfig {
    /// Tries per client address before it waits, 1 to 100; 5 by default.
    pub per_address: Option<i64>,
    /// Tries per name before it waits, 1 to 100; 10 by default.
    pub per_name: Option<i64>,
    /// The time the tries are counted in, `1m` to `24h`; `15m` by default.
    pub within: Option<DurationText>,
    /// The first wait, `1s` to `10s`; `1s` by default.
    pub first_wait: Option<DurationText>,
    /// The longest wait of a client address, `10s` to `24h`; `15m` by default.
    pub longest_wait: Option<DurationText>,
    /// The longest wait of a name, `10s` to `1h`; `1m` by default.
    pub longest_wait_per_name: Option<DurationText>,
}

/// The `sign_in.advanced.password_hash` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct PasswordHashConfig {
    /// Argon2 memory, whole KiB from `19MiB` to `1GiB`; `19MiB` by default.
    pub memory: Option<SizeText>,
    /// Argon2 rounds, 2 to 10; 2 by default.
    pub rounds: Option<i64>,
    /// Password checks running at once, 1 to 256 and within 2GiB of memory; one per core by default.
    pub checks_at_once: Option<i64>,
}

/// The `sign_in.advanced.links` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct LinksConfig {
    /// The longest a setup link may work, `1d` to `365d` and at least `setup_link`; `30d` by default.
    pub longest_setup: Option<DurationText>,
    /// The most spaces one setup link names, 1 to 100; 20 by default.
    pub setup_spaces: Option<i64>,
    /// How long a confirm link works, `5m` to `7d`; `24h` by default.
    pub confirm: Option<DurationText>,
    /// How long an email-change link works, `5m` to `7d`; `24h` by default.
    pub email_change: Option<DurationText>,
    /// How long a recovery link works, `5m` to `24h`; `1h` by default.
    pub recovery: Option<DurationText>,
    /// Sign-ups and recovery requests per client address, and confirm-link requests per account and per link, in an hour, 1 to 10,000; 10 by default.
    pub tries_per_hour: Option<i64>,
    /// Emails sent in a day to one address someone typed, 1 to 10,000; 10 by default.
    pub emails_per_address_per_day: Option<i64>,
}

/// The `sign_in.advanced.device` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct DeviceConfig {
    /// How long a device sign-in code works, whole seconds from `2s` to `1h`; `10m` by default.
    pub code: Option<DurationText>,
    /// The first polling interval, whole seconds from `1s` to `1m` and below `code`; `5s` by default.
    pub poll: Option<DurationText>,
    /// Device-code requests per client address in a minute, 1 to 10,000; 10 by default.
    pub starts_per_minute: Option<i64>,
    /// Wrong codes per client address in a minute, 1 to 100; 10 by default.
    pub wrong_codes_per_minute: Option<i64>,
}

/// The `sign_in.advanced.registration` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct RegistrationConfig {
    /// Clients stored, and requests refused as invalid counted apart, per client address in an hour, 1 to 10,000; 200 by default.
    pub per_hour: Option<i64>,
    /// The most redirect URIs of one client, 1 to 50; 4 by default.
    pub redirect_uris: Option<i64>,
    /// The longest redirect URI, `256B` to `8KiB`; `2KiB` by default.
    pub redirect_uri_length: Option<SizeText>,
    /// The longest client name, `64B` to `1KiB`; `256B` by default.
    pub name_length: Option<SizeText>,
}

/// The `sign_in.advanced.app_document` keys, on reading an app's published client document.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct AppDocumentConfig {
    /// The largest document, `1KiB` to `64KiB`; `5KiB` by default.
    pub size: Option<SizeText>,
    /// The longest document address, `128B` to `2KiB`; `512B` by default.
    pub address_length: Option<SizeText>,
    /// The time one read takes, `1s` to `30s`; `5s` by default.
    pub timeout: Option<DurationText>,
    /// How long a read document isn't read again, `1m` to `24h`; `5m` by default.
    pub fresh_for: Option<DurationText>,
    /// The longest a stored document serves, `fresh_for` to `7d`; `24h` by default.
    pub keep_for: Option<DurationText>,
    /// How long a stored document serves after a failed read before the next one, `1s` to `1h`; `1m` by default.
    pub rest_after_failure: Option<DurationText>,
    /// Documents read at once, 1 to 100; 8 by default.
    pub reads_at_once: Option<i64>,
    /// The wait a busy server asks for, `1s` to `1h`; `1m` by default.
    pub busy_wait: Option<DurationText>,
    /// Reads per account within `reads_within`, 1 to 10,000; 10 by default.
    pub reads_per_account: Option<i64>,
    /// Reads per document host within `reads_within`, 1 to 10,000; 100 by default.
    pub reads_per_host: Option<i64>,
    /// The time the reads are counted in, `1m` to `24h`; `1h` by default.
    pub reads_within: Option<DurationText>,
}

/// The `sign_in.advanced.provider` keys, on calls to sign-in providers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct ProviderConfig {
    /// The time one call takes, `1s` to `30s`; `5s` by default.
    pub timeout: Option<DurationText>,
    /// The least time between reads of an issuer's keys, `1s` to `10m`; `30s` by default.
    pub keys_wait: Option<DurationText>,
    /// The largest bot check reply, `4KiB` to `1MiB`; `16KiB` by default.
    pub reply: Option<SizeText>,
}

/// The `sign_in.advanced.clock` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct ClockConfig {
    /// How far another server's clock may differ, whole seconds from `0s` to `5m`; `60s` by default.
    pub skew: Option<DurationText>,
    /// How far a fresh sign-in's time may precede its challenge, whole seconds from `0s` to `60s`; `5s` by default.
    pub step_skew: Option<DurationText>,
}

/// `sign_in`'s password numbers.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PasswordSettings {
    pub min_length: usize,
    pub max_length: usize,
    pub tries: PasswordTrySettings,
    pub hash: PasswordHashSettings,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PasswordTrySettings {
    pub per_address: NonZeroU32,
    pub per_name: NonZeroU32,
    pub within: Duration,
    pub first_wait: Duration,
    pub longest_wait: Duration,
    pub longest_wait_per_name: Duration,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PasswordHashSettings {
    /// Argon2 memory in bytes, a whole number of KiB.
    pub memory: u64,
    pub rounds: u32,
    pub checks_at_once: usize,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct LinkSettings {
    pub setup_link: Duration,
    pub longest_setup: Duration,
    pub setup_spaces: usize,
    pub confirm: Duration,
    pub email_change: Duration,
    pub recovery: Duration,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeviceSettings {
    pub code: Duration,
    pub poll: Duration,
}

/// The sizes one client registration takes, lengths in bytes.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RegistrationSettings {
    pub redirect_uris: usize,
    pub redirect_uri_length: usize,
    pub name_length: usize,
}

/// The limits on reading an app's published client document, sizes in bytes.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AppDocumentSettings {
    pub size: usize,
    pub address_length: usize,
    pub timeout: Duration,
    pub fresh_for: Duration,
    pub keep_for: Duration,
    pub rest_after_failure: Duration,
    pub reads_at_once: usize,
    pub busy_wait: Duration,
    pub reads_per_account: NonZeroU32,
    pub reads_per_host: NonZeroU32,
    pub reads_within: Duration,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ProviderSettings {
    pub timeout: Duration,
    pub keys_wait: Duration,
    /// The largest bot check reply in bytes.
    pub reply: usize,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ClockSettings {
    pub skew: Duration,
    pub step_skew: Duration,
}

impl Default for PasswordSettings {
    fn default() -> Self {
        let cores = available_parallelism().map_or(1, NonZeroUsize::get);
        let memory = 19 << 20;
        Self {
            min_length: 12,
            max_length: 128,
            tries: PasswordTrySettings {
                per_address: attempts_of(5),
                per_name: attempts_of(10),
                within: minutes(15),
                first_wait: seconds(1),
                longest_wait: minutes(15),
                longest_wait_per_name: minutes(1),
            },
            hash: PasswordHashSettings {
                memory,
                rounds: 2,
                checks_at_once: cores.min(checks_that_fit(memory)),
            },
        }
    }
}

impl Default for LinkSettings {
    fn default() -> Self {
        Self {
            setup_link: hours(72),
            longest_setup: days(30),
            setup_spaces: 20,
            confirm: hours(24),
            email_change: hours(24),
            recovery: hours(1),
        }
    }
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            code: minutes(10),
            poll: seconds(5),
        }
    }
}

impl Default for RegistrationSettings {
    fn default() -> Self {
        Self {
            redirect_uris: 4,
            redirect_uri_length: 2 << 10,
            name_length: 256,
        }
    }
}

impl Default for AppDocumentSettings {
    fn default() -> Self {
        Self {
            size: 5 << 10,
            address_length: 512,
            timeout: seconds(5),
            fresh_for: minutes(5),
            keep_for: hours(24),
            rest_after_failure: minutes(1),
            reads_at_once: 8,
            busy_wait: minutes(1),
            reads_per_account: attempts_of(10),
            reads_per_host: attempts_of(100),
            reads_within: hours(1),
        }
    }
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            timeout: seconds(5),
            keys_wait: seconds(30),
            reply: 16 << 10,
        }
    }
}

impl Default for ClockSettings {
    fn default() -> Self {
        Self {
            skew: seconds(60),
            step_skew: seconds(5),
        }
    }
}

impl SignInConfig {
    /// Checks the keys through the `sign_in` group and sets them in `settings`. `disconnect` and
    /// `ended_sessions` are the checked keys of other groups that keys here follow.
    pub fn check(
        &self,
        group: &mut Group<'_>,
        disconnect: &Checked<Duration>,
        ended_sessions: &Checked<Duration>,
        settings: &mut Settings,
    ) {
        let [browser, cli] = self.check_idle(group, settings);
        let setup_link = self.check_everyday(group, settings);
        let mut advanced = group.group("advanced");
        let limits = [&browser, &cli, disconnect];
        self.advanced
            .check_access_token(&mut advanced, limits, settings);
        self.advanced
            .check_times(&mut advanced, ended_sessions, settings);
        self.advanced.password_max_length(&mut advanced, settings);
        self.advanced.password_tries.check(&mut advanced, settings);
        self.advanced.password_hash.check(&mut advanced, settings);
        self.advanced
            .links
            .check(&mut advanced, &setup_link, settings);
        self.advanced.device.check(&mut advanced, settings);
        self.advanced.registration.check(&mut advanced, settings);
        self.advanced.app_document.check(&mut advanced, settings);
        self.advanced.provider.check(&mut advanced, settings);
        self.advanced.clock.check(&mut advanced, settings);
    }
}

impl SignInConfig {
    fn check_idle(&self, group: &mut Group<'_>, settings: &mut Settings) -> [Checked<Duration>; 2] {
        let browser = group.duration(
            "browser_idle",
            self.browser_idle.as_ref(),
            settings.browser_idle,
            hours(1)..=days(400),
        );
        let cli = group.duration(
            "cli_idle",
            self.cli_idle.as_ref(),
            settings.cli_idle,
            seconds(2)..=days(3650),
        );
        settings.browser_idle = browser.value;
        settings.cli_idle = cli.value;
        [browser, cli]
    }

    /// The other everyday keys, returning the checked `setup_link`, which a key follows.
    fn check_everyday(&self, group: &mut Group<'_>, settings: &mut Settings) -> Checked<Duration> {
        settings.fresh_sign_in_for = group
            .duration(
                "fresh_for",
                self.fresh_for.as_ref(),
                settings.fresh_sign_in_for,
                Duration::ZERO..=*DURATION_RANGE.end(),
            )
            .value;
        settings.password.min_length = group
            .count(
                "password_min_length",
                self.password_min_length,
                settings.password.min_length,
                8..=64,
            )
            .value;
        let setup_link = group.duration(
            "setup_link",
            self.setup_link.as_ref(),
            settings.links.setup_link,
            seconds(1)..=days(365),
        );
        settings.links.setup_link = setup_link.value;
        setup_link
    }
}

impl SignInAdvancedConfig {
    fn check_access_token(
        &self,
        group: &mut Group<'_>,
        limits: [&Checked<Duration>; 3],
        settings: &mut Settings,
    ) {
        let shortest = limits
            .iter()
            .fold(Duration::MAX, |least, limit| least.min(limit.value));
        let mut token = group.duration(
            "access_token",
            self.access_token.as_ref(),
            settings
                .access_token_lifetime
                .min(half_in_seconds(shortest)),
            seconds(1)..=hours(24),
        );
        group.whole_seconds(&mut token, &[], &limits);
        for limit in limits {
            group.less_than(&token, limit);
        }
        settings.access_token_lifetime = token.value;
    }

    fn check_times(
        &self,
        group: &mut Group<'_>,
        ended_sessions: &Checked<Duration>,
        settings: &mut Settings,
    ) {
        settings.cli_code_sign_in_within = group
            .duration(
                "approve_cli_within",
                self.approve_cli_within.as_ref(),
                settings.cli_code_sign_in_within,
                minutes(1)..=days(30),
            )
            .value;
        settings.refresh_reuse = group
            .duration(
                "refresh_reuse",
                self.refresh_reuse.as_ref(),
                settings.refresh_reuse,
                Duration::ZERO..=seconds(60),
            )
            .value;
        settings.authorization_code = group
            .duration(
                "authorization_code",
                self.authorization_code.as_ref(),
                settings.authorization_code,
                seconds(30)..=minutes(10),
            )
            .value;
        let mut step = group.duration(
            "step",
            self.step.as_ref(),
            settings.step,
            minutes(1)..=hours(1),
        );
        group.whole_seconds(&mut step, &[], &[]);
        settings.step = step.value;
        let first = group.duration(
            "first_sign_in",
            self.first_sign_in.as_ref(),
            settings.first_sign_in,
            hours(1)..=days(30),
        );
        group.at_most(&first, ended_sessions);
        settings.first_sign_in = first.value;
        settings.operator_wait = group
            .duration(
                "operator_wait",
                self.operator_wait.as_ref(),
                settings.operator_wait,
                days(7)..=days(90),
            )
            .value;
    }

    fn password_max_length(&self, group: &mut Group<'_>, settings: &mut Settings) {
        settings.password.max_length = group
            .count(
                "password_max_length",
                self.password_max_length,
                settings.password.max_length,
                64..=1_024,
            )
            .value;
    }
}

impl PasswordTriesConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("password_tries");
        let tries = &mut settings.password.tries;
        tries.per_address = attempts(group.count(
            "per_address",
            self.per_address,
            tries.per_address.get(),
            1..=100,
        ));
        tries.per_name =
            attempts(group.count("per_name", self.per_name, tries.per_name.get(), 1..=100));
        for (key, written, value, range) in [
            (
                "within",
                &self.within,
                &mut tries.within,
                minutes(1)..=hours(24),
            ),
            (
                "first_wait",
                &self.first_wait,
                &mut tries.first_wait,
                seconds(1)..=seconds(10),
            ),
            (
                "longest_wait",
                &self.longest_wait,
                &mut tries.longest_wait,
                seconds(10)..=hours(24),
            ),
            (
                "longest_wait_per_name",
                &self.longest_wait_per_name,
                &mut tries.longest_wait_per_name,
                seconds(10)..=hours(1),
            ),
        ] {
            *value = group.duration(key, written.as_ref(), *value, range).value;
        }
    }
}

impl PasswordHashConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("password_hash");
        let hash = &mut settings.password.hash;
        let mut memory = group.size(
            "memory",
            self.memory.as_ref(),
            hash.memory,
            19 << 20..=1 << 30,
        );
        let written = self
            .checks_at_once
            .and_then(|count| u64::try_from(count).ok());
        let most = written.and_then(|count| HASH_MEMORY_TOTAL.checked_div(count));
        group.whole_kib(&mut memory, most.unwrap_or(u64::MAX));
        hash.memory = memory.value;
        hash.rounds = group
            .count("rounds", self.rounds, hash.rounds, 2..=10)
            .value;
        let fit = checks_that_fit(memory.value);
        let checks = group.count(
            "checks_at_once",
            self.checks_at_once,
            hash.checks_at_once.min(fit),
            1..=MOST_CHECKS,
        );
        if checks.value > fit {
            group.refuse_number(&checks, format!("{fit} or less"), &[&memory]);
        }
        hash.checks_at_once = checks.value;
    }
}

impl LinksConfig {
    fn check(
        &self,
        advanced: &mut Group<'_>,
        setup_link: &Checked<Duration>,
        settings: &mut Settings,
    ) {
        let mut group = advanced.group("links");
        let links = &mut settings.links;
        let longest = group.duration(
            "longest_setup",
            self.longest_setup.as_ref(),
            links.longest_setup.max(setup_link.value),
            days(1)..=days(365),
        );
        group.at_least(&longest, setup_link);
        links.longest_setup = longest.value;
        links.setup_spaces = group
            .count(
                "setup_spaces",
                self.setup_spaces,
                links.setup_spaces,
                1..=100,
            )
            .value;
        links.confirm = group
            .duration(
                "confirm",
                self.confirm.as_ref(),
                links.confirm,
                minutes(5)..=days(7),
            )
            .value;
        links.email_change = group
            .duration(
                "email_change",
                self.email_change.as_ref(),
                links.email_change,
                minutes(5)..=days(7),
            )
            .value;
        links.recovery = group
            .duration(
                "recovery",
                self.recovery.as_ref(),
                links.recovery,
                minutes(5)..=hours(24),
            )
            .value;
        let tries = group.count(
            "tries_per_hour",
            self.tries_per_hour,
            DEFAULT_TRIES_PER_HOUR,
            COUNT_RANGE,
        );
        settings.sign_up_window = window(HOUR, tries.value);
        let emails = group.count(
            "emails_per_address_per_day",
            self.emails_per_address_per_day,
            DEFAULT_EMAILS_PER_ADDRESS_PER_DAY,
            COUNT_RANGE,
        );
        settings.email_address_window = window(DAY, emails.value);
    }
}

impl DeviceConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("device");
        let mut code = group.duration(
            "code",
            self.code.as_ref(),
            settings.device.code,
            seconds(2)..=hours(1),
        );
        let mut poll = group.duration(
            "poll",
            self.poll.as_ref(),
            settings.device.poll.min(half_in_seconds(code.value)),
            seconds(1)..=minutes(1),
        );
        group.whole_seconds(&mut code, &[&poll], &[]);
        group.whole_seconds(&mut poll, &[], &[&code]);
        group.less_than(&poll, &code);
        settings.device.code = code.value;
        settings.device.poll = poll.value;
        let starts = group.count(
            "starts_per_minute",
            self.starts_per_minute,
            DEFAULT_DEVICE_STARTS,
            COUNT_RANGE,
        );
        settings.device_window = window(MINUTE, starts.value);
        let wrong = group.count(
            "wrong_codes_per_minute",
            self.wrong_codes_per_minute,
            DEFAULT_WRONG_CODES,
            1..=100,
        );
        settings.device_verification_window = window(MINUTE, wrong.value);
    }
}

impl RegistrationConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("registration");
        let per_hour = group.count(
            "per_hour",
            self.per_hour,
            DEFAULT_REGISTRATIONS_PER_HOUR,
            COUNT_RANGE,
        );
        settings.registration_window = window(HOUR, per_hour.value);
        let registration = &mut settings.registration;
        registration.redirect_uris = group
            .count(
                "redirect_uris",
                self.redirect_uris,
                registration.redirect_uris,
                1..=50,
            )
            .value;
        registration.redirect_uri_length = bytes(group.size(
            "redirect_uri_length",
            self.redirect_uri_length.as_ref(),
            as_bytes(registration.redirect_uri_length),
            256..=8 << 10,
        ));
        registration.name_length = bytes(group.size(
            "name_length",
            self.name_length.as_ref(),
            as_bytes(registration.name_length),
            64..=1 << 10,
        ));
    }
}

impl AppDocumentConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("app_document");
        let document = &mut settings.app_document;
        document.size = bytes(group.size(
            "size",
            self.size.as_ref(),
            as_bytes(document.size),
            1 << 10..=64 << 10,
        ));
        document.address_length = bytes(group.size(
            "address_length",
            self.address_length.as_ref(),
            as_bytes(document.address_length),
            128..=2 << 10,
        ));
        self.check_times(&mut group, document);
        self.check_reads(&mut group, document);
    }

    fn check_times(&self, group: &mut Group<'_>, document: &mut AppDocumentSettings) {
        document.timeout = group
            .duration(
                "timeout",
                self.timeout.as_ref(),
                document.timeout,
                seconds(1)..=seconds(30),
            )
            .value;
        let fresh = group.duration(
            "fresh_for",
            self.fresh_for.as_ref(),
            document.fresh_for,
            minutes(1)..=hours(24),
        );
        let keep = group.duration(
            "keep_for",
            self.keep_for.as_ref(),
            document.keep_for.max(fresh.value),
            minutes(1)..=days(7),
        );
        group.at_least(&keep, &fresh);
        document.fresh_for = fresh.value;
        document.keep_for = keep.value;
        document.rest_after_failure = group
            .duration(
                "rest_after_failure",
                self.rest_after_failure.as_ref(),
                document.rest_after_failure,
                seconds(1)..=hours(1),
            )
            .value;
        document.busy_wait = group
            .duration(
                "busy_wait",
                self.busy_wait.as_ref(),
                document.busy_wait,
                seconds(1)..=hours(1),
            )
            .value;
        document.reads_within = group
            .duration(
                "reads_within",
                self.reads_within.as_ref(),
                document.reads_within,
                minutes(1)..=hours(24),
            )
            .value;
    }

    fn check_reads(&self, group: &mut Group<'_>, document: &mut AppDocumentSettings) {
        document.reads_at_once = group
            .count(
                "reads_at_once",
                self.reads_at_once,
                document.reads_at_once,
                1..=100,
            )
            .value;
        document.reads_per_account = attempts(group.count(
            "reads_per_account",
            self.reads_per_account,
            document.reads_per_account.get(),
            COUNT_RANGE,
        ));
        document.reads_per_host = attempts(group.count(
            "reads_per_host",
            self.reads_per_host,
            document.reads_per_host.get(),
            COUNT_RANGE,
        ));
    }
}

impl ProviderConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("provider");
        let provider = &mut settings.provider;
        provider.timeout = group
            .duration(
                "timeout",
                self.timeout.as_ref(),
                provider.timeout,
                seconds(1)..=seconds(30),
            )
            .value;
        provider.keys_wait = group
            .duration(
                "keys_wait",
                self.keys_wait.as_ref(),
                provider.keys_wait,
                seconds(1)..=minutes(10),
            )
            .value;
        provider.reply = bytes(group.size(
            "reply",
            self.reply.as_ref(),
            as_bytes(provider.reply),
            4 << 10..=1 << 20,
        ));
    }
}

impl ClockConfig {
    fn check(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        let mut group = advanced.group("clock");
        let clock = &mut settings.clock;
        for (key, written, value, longest) in [
            ("skew", &self.skew, &mut clock.skew, minutes(5)),
            (
                "step_skew",
                &self.step_skew,
                &mut clock.step_skew,
                seconds(60),
            ),
        ] {
            let mut checked =
                group.duration(key, written.as_ref(), *value, Duration::ZERO..=longest);
            group.whole_seconds(&mut checked, &[], &[]);
            *value = checked.value;
        }
    }
}

/// The most password checks of `memory` bytes each that fit in the total, at least 1.
fn checks_that_fit(memory: u64) -> usize {
    usize::try_from(HASH_MEMORY_TOTAL / memory)
        .unwrap_or(usize::MAX)
        .max(1)
}

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

const fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

const fn hours(count: u64) -> Duration {
    Duration::from_secs(count * 3_600)
}

const fn days(count: u64) -> Duration {
    Duration::from_secs(count * 86_400)
}

pub(crate) fn window(length: Duration, count: u32) -> FixedRateLimit {
    FixedRateLimit::new(length, attempts_of(count))
}

const fn attempts_of(count: u32) -> NonZeroU32 {
    match NonZeroU32::new(count) {
        Some(count) => count,
        None => NonZeroU32::MIN,
    }
}

fn attempts(checked: Checked<u32>) -> NonZeroU32 {
    attempts_of(checked.value)
}

fn bytes(checked: Checked<u64>) -> usize {
    usize::try_from(checked.value).unwrap_or(usize::MAX)
}

fn as_bytes(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

pub(crate) const DEFAULT_DEVICE_STARTS: u32 = 10;
pub(crate) const DEFAULT_EMAILS_PER_ADDRESS_PER_DAY: u32 = 10;
pub(crate) const DEFAULT_OPERATOR_WAIT: Duration = days(7);
pub(crate) const DEFAULT_REGISTRATIONS_PER_HOUR: u32 = 200;
pub(crate) const DEFAULT_TRIES_PER_HOUR: u32 = 10;
pub(crate) const DEFAULT_WRONG_CODES: u32 = 10;
pub(crate) const DAY: Duration = days(1);
pub(crate) const HOUR: Duration = hours(1);
pub(crate) const MINUTE: Duration = minutes(1);
const HASH_MEMORY_TOTAL: u64 = 2 << 30;
const MOST_CHECKS: usize = 256;
