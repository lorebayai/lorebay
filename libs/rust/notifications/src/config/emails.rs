use std::ops::RangeInclusive;
use std::time::Duration;

use chrono::TimeDelta;
use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, SizeText, format_duration};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::delivery::SLOT_KEEP;
use crate::{DEFAULT_DIGEST_TIMER, QuoteLimits};

/// The server config's `emails` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct EmailsConfig {
    /// Emails one work process sends at once: 1 to 500, 16 by default.
    pub send_at_once: Option<i64>,
    /// One agent's asks emailed singly to a person in an hour before a summary: 1 to 100, 5 by default.
    pub single_emails_per_hour: Option<i64>,
    /// How long an unsent email is tried, `1m` to `30d`; `24h` by default. Digests, summaries and relay copies stop at 7 days.
    pub keep_trying_for: Option<DurationText>,
    pub advanced: AdvancedEmailsConfig,
}

/// The `emails.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedEmailsConfig {
    pub provider: EmailProviderConfig,
    pub retry: EmailRetryConfig,
    /// The time between digests, `1s` to `24h`; `24h`, the default, follows the reader's calendar.
    pub digest_every: Option<DurationText>,
    /// The digest hour of a new account in its time zone: 0 to 23, 8 by default.
    pub digest_hour: Option<i64>,
    /// The updates and goals a digest lists, and result rows on a clear day, before it counts the rest: 1 to 50, 5 by default.
    pub digest_lines: Option<i64>,
    /// The waiting requests the daily email lists before it links the rest: 1 to 50, 3 by default.
    pub daily_requests: Option<i64>,
    pub quote: EmailQuoteConfig,
    pub codes: UpdateCodesConfig,
}

/// The `emails.advanced.provider` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct EmailProviderConfig {
    /// The longest one send waits for the provider, `1s` to `60s`; `10s` by default.
    pub timeout: Option<DurationText>,
    /// The largest reply read from the provider, `1KiB` to `1MiB`; `8KiB` by default.
    pub reply: Option<SizeText>,
}

/// The `emails.advanced.retry` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct EmailRetryConfig {
    /// The wait before the second try, at most `longest`; unset, the smaller of `30s` and `longest`.
    pub first: Option<DurationText>,
    /// The longest wait between tries, below `keep_trying_for`; unset, a twenty-fourth of it.
    pub longest: Option<DurationText>,
    /// How far each wait varies either way, in percent: 0 to 100, 20 by default.
    pub jitter: Option<i64>,
}

/// The `emails.advanced.quote` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct EmailQuoteConfig {
    /// The characters of quoted words in an email's body: 200 to 2,000, 300 by default.
    pub text: Option<i64>,
    /// The characters of words quoted in a subject or preview line: 20 to 200, 80 by default.
    pub line: Option<i64>,
    /// The characters of words in an email's large line: 20 to 200, 48 by default.
    pub large: Option<i64>,
}

/// The `emails.advanced.codes` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct UpdateCodesConfig {
    /// Taken draws before an account's update codes grow longer: 2 to 50, 8 by default.
    pub tries: Option<i64>,
    /// An account's codes of one length are used up to one in this many: 16 to 65,536, 1,024 by default.
    pub crowding: Option<i64>,
}

/// The notification keys in the server capacity tables.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub emails_batch: Option<i64>,
    pub fan_out: Option<i64>,
    pub inbox_scan: Option<i64>,
    pub digest_page: Option<i64>,
    pub notification_clean_up_batch: Option<i64>,

    pub email_claim: Option<DurationText>,
    pub digest_plan: Option<DurationText>,
    pub relay_copy: Option<DurationText>,
}

/// How email is sent, checked.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EmailSettings {
    /// From Core texts: how much of a title an email subject shows.
    #[builder(default = 200)]
    pub cut_title: usize,
    #[builder(default = 100)]
    pub emails_batch: u64,
    #[builder(default = 500)]
    pub fan_out: usize,
    #[builder(default = 100)]
    pub inbox_scan: u64,
    #[builder(default = crate::DIGEST_PAGE)]
    pub digest_page: u64,
    #[builder(default = 250)]
    pub notification_clean_up_batch: u64,

    #[builder(default = Duration::from_secs(1))]
    pub email_claim: Duration,
    #[builder(default = Duration::from_secs(60))]
    pub digest_plan: Duration,
    #[builder(default = Duration::from_secs(15))]
    pub relay_copy: Duration,
    #[builder(default = 16)]
    pub send_at_once: usize,
    #[builder(default = 5)]
    pub single_emails_per_hour: i32,
    #[builder(default = Duration::from_secs(24 * 3600))]
    pub keep_trying_for: Duration,
    #[builder(default = Duration::from_secs(10))]
    pub provider_timeout: Duration,
    /// In bytes.
    #[builder(default = 8 * 1024)]
    pub provider_reply: usize,
    #[builder(default = DEFAULT_RETRY_FIRST)]
    pub retry_first: Duration,
    #[builder(default = Duration::from_secs(3600))]
    pub retry_longest: Duration,
    /// In percent.
    #[builder(default = 20)]
    pub retry_jitter: u32,
    #[builder(default = DEFAULT_DIGEST_TIMER)]
    pub digest_every: Duration,
    #[builder(default = 8)]
    pub digest_hour: u8,
    #[builder(default = 5)]
    pub digest_lines: usize,
    #[builder(default = 3)]
    pub daily_requests: usize,
    #[builder(default = QuoteLimits::default())]
    pub quote: QuoteLimits,
    #[builder(default = 8)]
    pub code_tries: u8,
    #[builder(default = 1024)]
    pub code_crowding: i64,
}

impl Default for EmailSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl EmailSettings {
    /// How long an email is tried from when it is due.
    pub(crate) fn give_up_after(&self) -> TimeDelta {
        TimeDelta::from_std(self.keep_trying_for).unwrap_or(TimeDelta::MAX)
    }

    /// The same for a digest, relay copy or summary, which is deleted [`SLOT_KEEP`] after its slot.
    pub(crate) fn slot_give_up_after(&self) -> TimeDelta {
        self.give_up_after().min(SLOT_KEEP)
    }
}

impl EmailsConfig {
    /// Checks the `emails` section through `group` and builds the numbers.
    pub fn check(&self, group: &mut Group<'_>) -> EmailSettings {
        let mut settings = EmailSettings::default();
        settings.send_at_once = group
            .count(
                "send_at_once",
                self.send_at_once,
                settings.send_at_once,
                SEND_AT_ONCE_RANGE,
            )
            .value;
        settings.single_emails_per_hour = group
            .count(
                "single_emails_per_hour",
                self.single_emails_per_hour,
                settings.single_emails_per_hour,
                SINGLE_EMAILS_RANGE,
            )
            .value;
        let keep = group.duration(
            "keep_trying_for",
            self.keep_trying_for.as_ref(),
            settings.keep_trying_for,
            KEEP_TRYING_RANGE,
        );
        settings.keep_trying_for = keep.value;
        let mut advanced = group.group("advanced");
        self.advanced.check(&mut advanced, &mut settings);
        self.advanced
            .provider
            .check(&mut advanced.group("provider"), &mut settings);
        self.advanced
            .quote
            .check(&mut advanced.group("quote"), &mut settings);
        self.advanced
            .codes
            .check(&mut advanced.group("codes"), &mut settings);

        self.advanced
            .retry
            .check(&mut advanced.group("retry"), &keep, &mut settings);
        settings
    }
}

impl AdvancedEmailsConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        settings.digest_every = group
            .duration(
                "digest_every",
                self.digest_every.as_ref(),
                settings.digest_every,
                DIGEST_EVERY_RANGE,
            )
            .value;
        settings.digest_hour = group
            .count(
                "digest_hour",
                self.digest_hour,
                settings.digest_hour,
                DIGEST_HOUR_RANGE,
            )
            .value;
        settings.digest_lines = group
            .count(
                "digest_lines",
                self.digest_lines,
                settings.digest_lines,
                DIGEST_LINES_RANGE,
            )
            .value;
        settings.daily_requests = group
            .count(
                "daily_requests",
                self.daily_requests,
                settings.daily_requests,
                DAILY_REQUESTS_RANGE,
            )
            .value;
    }
}

impl EmailRetryConfig {
    /// `keep` is the checked `keep_trying_for`, which `longest` follows.
    fn check(&self, group: &mut Group<'_>, keep: &Checked<Duration>, settings: &mut EmailSettings) {
        let longest = group.duration(
            "longest",
            self.longest.as_ref(),
            keep.value / LONGEST_PER_KEEP,
            DURATION_RANGE,
        );
        if longest.value >= keep.value {
            let allowed = format!("less than {}", format_duration(keep.value));
            group.refuse_number(&longest, allowed, &[keep]);
        }
        let first = group.duration(
            "first",
            self.first.as_ref(),
            DEFAULT_RETRY_FIRST.min(longest.value),
            DURATION_RANGE,
        );
        if first.value > longest.value {
            let allowed = format!("{} or less", format_duration(longest.value));
            // An unset `longest` follows `keep_trying_for`, so a wrong value there is reported once.
            if self.longest.is_some() {
                group.refuse_number(&first, allowed, &[&longest]);
            } else {
                group.refuse_number(&first, allowed, &[&longest, keep]);
            }
        }
        settings.retry_first = first.value;
        settings.retry_longest = longest.value;
        settings.retry_jitter = group
            .count("jitter", self.jitter, settings.retry_jitter, JITTER_RANGE)
            .value;
    }
}

impl EmailProviderConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        settings.provider_timeout = group
            .duration(
                "timeout",
                self.timeout.as_ref(),
                settings.provider_timeout,
                TIMEOUT_RANGE,
            )
            .value;
        let reply = group.size(
            "reply",
            self.reply.as_ref(),
            settings.provider_reply as u64,
            REPLY_RANGE,
        );
        settings.provider_reply = usize::try_from(reply.value).unwrap_or(settings.provider_reply);
    }
}

impl EmailQuoteConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        settings.quote.text = group
            .count("text", self.text, settings.quote.text, QUOTE_TEXT_RANGE)
            .value;
        settings.quote.line = group
            .count("line", self.line, settings.quote.line, QUOTE_LINE_RANGE)
            .value;
        settings.quote.large = group
            .count("large", self.large, settings.quote.large, QUOTE_LARGE_RANGE)
            .value;
    }
}

impl UpdateCodesConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        settings.code_tries = group
            .count("tries", self.tries, settings.code_tries, CODE_TRIES_RANGE)
            .value;
        settings.code_crowding = group
            .count(
                "crowding",
                self.crowding,
                settings.code_crowding,
                CODE_CROWDING_RANGE,
            )
            .value;
    }
}

impl CapacityConfig {
    /// Checks the notification keys in the server capacity tables.
    pub fn check_paces(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        self.check_batches(group, settings);
        group.group("advanced").group("paces").durations([
            (
                "email_claim",
                self.email_claim.as_ref(),
                &mut settings.email_claim,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
            (
                "digest_plan",
                self.digest_plan.as_ref(),
                &mut settings.digest_plan,
                Duration::from_millis(250)..=Duration::from_secs(600),
            ),
            (
                "relay_copy",
                self.relay_copy.as_ref(),
                &mut settings.relay_copy,
                Duration::from_secs(1)..=Duration::from_secs(600),
            ),
        ]);
    }
}

const DEFAULT_RETRY_FIRST: Duration = Duration::from_secs(30);
// An unset `retry.longest` follows `keep_trying_for`: one hour of the default 24.
const LONGEST_PER_KEEP: u32 = 24;
const SEND_AT_ONCE_RANGE: RangeInclusive<usize> = 1..=500;
const SINGLE_EMAILS_RANGE: RangeInclusive<i32> = 1..=100;
const KEEP_TRYING_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(30 * 86_400);
const TIMEOUT_RANGE: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(60);
const REPLY_RANGE: RangeInclusive<u64> = 1024..=1024 * 1024;
const JITTER_RANGE: RangeInclusive<u32> = 0..=100;
const DIGEST_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(86_400);
const DIGEST_HOUR_RANGE: RangeInclusive<u8> = 0..=23;
const DIGEST_LINES_RANGE: RangeInclusive<usize> = 1..=50;
const DAILY_REQUESTS_RANGE: RangeInclusive<usize> = 1..=50;
const QUOTE_TEXT_RANGE: RangeInclusive<usize> = 200..=2_000;
const QUOTE_LINE_RANGE: RangeInclusive<usize> = 20..=200;
const QUOTE_LARGE_RANGE: RangeInclusive<usize> = 20..=200;
const CODE_TRIES_RANGE: RangeInclusive<u8> = 2..=50;
const CODE_CROWDING_RANGE: RangeInclusive<i64> = 16..=65_536;

impl CapacityConfig {
    fn check_batches(&self, group: &mut Group<'_>, settings: &mut EmailSettings) {
        let mut advanced = group.group("advanced");
        advanced.group("batches").counts([
            (
                "emails",
                self.emails_batch,
                &mut settings.emails_batch,
                1..=1000,
            ),
            (
                "inbox_scan",
                self.inbox_scan,
                &mut settings.inbox_scan,
                10..=1000,
            ),
        ]);
        let mut batches = advanced.group("batches");
        batches.counts([("fan_out", self.fan_out, &mut settings.fan_out, 10..=1000)]);
        batches.counts([
            (
                "digest_page",
                self.digest_page,
                &mut settings.digest_page,
                10..=1000,
            ),
            (
                "notification_clean_up",
                self.notification_clean_up_batch,
                &mut settings.notification_clean_up_batch,
                10..=1000,
            ),
        ]);
    }
}
