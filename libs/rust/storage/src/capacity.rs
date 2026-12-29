use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, CountText, DurationText, Group, SizeText};
use lorebay_types::DEFAULT_RETRY_BUSY;
use typed_builder::TypedBuilder;

/// The `capacity` keys storage reads, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub purge_step: Option<i64>,
    pub deletion_journal: Option<i64>,
    pub deletion_journal_page: Option<CountText>,
    pub deletion_split: Option<i64>,
    pub deletion_chunks: Option<i64>,

    pub journal_tries: Option<i64>,
    pub purge: Option<DurationText>,
    pub journal_retry: Option<DurationText>,
    pub key_cache_sweep: Option<DurationText>,
    /// The time for one delete or journal call on the blob store, `1s` to `60s`; `5s` by default.
    pub storage_timeout: Option<DurationText>,
    /// The time an unwrapped key stays in memory, `1s` to `1h`; `5m` by default.
    pub keys_cache: Option<DurationText>,
    /// The time for one try of a key provider's call, `100ms` to `30s`; `1s` by default.
    pub keys_provider_timeout: Option<DurationText>,
    /// The largest local key file, `64KiB` to `16MiB`; `1MiB` by default.
    pub keys_file: Option<SizeText>,
    /// The time between orphan scans, `1h` to `7d`; `24h` by default.
    pub orphans_scan_every: Option<DurationText>,
    /// The age at which an unnamed blob is deleted, `24h` to `30d`; `24h` by default.
    pub orphans_delete_after: Option<DurationText>,
    /// The `Retry-After` while the key provider is unavailable, `1s` to `5m`; `5s` by default.
    pub retry_outage: Option<DurationText>,
}

/// The numbers storage and its keys run under.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct Settings {
    #[builder(default = 250)]
    pub purge_step: u64,
    #[builder(default = 100)]
    pub deletion_journal: u64,
    #[builder(default = 32)]
    pub deletion_journal_page: i32,
    #[builder(default = 10000)]
    pub deletion_split: u64,
    #[builder(default = 1000)]
    pub deletion_chunks: usize,

    #[builder(default = 3)]
    pub journal_tries: u32,
    #[builder(default = Duration::from_secs(1))]
    pub purge: Duration,
    #[builder(default = Duration::from_millis(100))]
    pub journal_retry: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub key_cache_sweep: Duration,
    /// The time for one delete or journal call on the blob store.
    #[builder(default = DEFAULT_STORAGE_TIMEOUT)]
    pub storage_timeout: Duration,
    /// The time an unwrapped key stays in memory.
    #[builder(default = DEFAULT_KEY_CACHE)]
    pub key_cache: Duration,
    /// The time for one try of a key provider's call.
    #[builder(default = DEFAULT_PROVIDER_TIMEOUT)]
    pub provider_timeout: Duration,
    /// The largest local key file, in bytes.
    #[builder(default = DEFAULT_KEY_FILE_LIMIT)]
    pub key_file_limit: u64,
    /// The time between orphan scans.
    #[builder(default = DEFAULT_ORPHAN_SCAN_EVERY)]
    pub orphan_scan_every: Duration,
    /// The age at which an unnamed blob is deleted.
    #[builder(default = DEFAULT_ORPHAN_DELETE_AFTER)]
    pub orphan_delete_after: Duration,
    /// The `Retry-After` while the key provider throttles; `capacity.advanced.retry_after.busy`.
    #[builder(default = DEFAULT_RETRY_BUSY)]
    pub retry_busy: Duration,
    /// The `Retry-After` while the key provider is unavailable.
    #[builder(default = DEFAULT_RETRY_OUTAGE)]
    pub retry_outage: Duration,
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group; `retry_busy` is HTTP's checked number. Gives
    /// the numbers, `storage_timeout` and `keys.provider_timeout`, which other keys follow.
    pub fn check(
        &self,
        retry_busy: Duration,
        group: &mut Group<'_>,
    ) -> (Settings, Checked<Duration>, Checked<Duration>) {
        let mut advanced = group.group("advanced");
        let storage_timeout = advanced.duration(
            "storage_timeout",
            self.storage_timeout.as_ref(),
            DEFAULT_STORAGE_TIMEOUT,
            STORAGE_TIMEOUT_RANGE,
        );
        let mut keys = advanced.group("keys");
        let cache = keys.duration(
            "cache",
            self.keys_cache.as_ref(),
            DEFAULT_KEY_CACHE,
            KEY_CACHE_RANGE,
        );
        let provider_timeout = keys.duration(
            "provider_timeout",
            self.keys_provider_timeout.as_ref(),
            DEFAULT_PROVIDER_TIMEOUT,
            PROVIDER_TIMEOUT_RANGE,
        );
        let file = keys.size(
            "file",
            self.keys_file.as_ref(),
            DEFAULT_KEY_FILE_LIMIT,
            KEY_FILE_LIMIT_RANGE,
        );
        let mut orphans = advanced.group("orphans");
        let scan_every = orphans.duration(
            "scan_every",
            self.orphans_scan_every.as_ref(),
            DEFAULT_ORPHAN_SCAN_EVERY,
            ORPHAN_SCAN_EVERY_RANGE,
        );
        let delete_after = orphans.duration(
            "delete_after",
            self.orphans_delete_after.as_ref(),
            DEFAULT_ORPHAN_DELETE_AFTER,
            ORPHAN_DELETE_AFTER_RANGE,
        );
        let outage = advanced.group("retry_after").duration(
            "outage",
            self.retry_outage.as_ref(),
            DEFAULT_RETRY_OUTAGE,
            RETRY_OUTAGE_RANGE,
        );
        let mut settings = Settings::builder()
            .storage_timeout(storage_timeout.value)
            .key_cache(cache.value)
            .provider_timeout(provider_timeout.value)
            .key_file_limit(file.value)
            .orphan_scan_every(scan_every.value)
            .orphan_delete_after(delete_after.value)
            .retry_busy(retry_busy)
            .retry_outage(outage.value)
            .build();
        self.check_paces(group, &mut settings);
        self.check_batches(group, &mut settings);
        (settings, storage_timeout, provider_timeout)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::builder().build()
    }
}

const HOUR: u64 = 3_600;
const DAY: u64 = 24 * HOUR;
const DEFAULT_STORAGE_TIMEOUT: Duration = Duration::from_secs(5);
const STORAGE_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(60);
const DEFAULT_KEY_CACHE: Duration = Duration::from_secs(300);
const KEY_CACHE_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(HOUR);
const DEFAULT_PROVIDER_TIMEOUT: Duration = Duration::from_secs(1);
const PROVIDER_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(30);
pub(crate) const DEFAULT_KEY_FILE_LIMIT: u64 = 1 << 20;
const KEY_FILE_LIMIT_RANGE: RangeInclusive<u64> = (64 << 10)..=(16 << 20);
const DEFAULT_ORPHAN_SCAN_EVERY: Duration = Duration::from_secs(DAY);
const ORPHAN_SCAN_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(HOUR)..=Duration::from_secs(7 * DAY);
const DEFAULT_ORPHAN_DELETE_AFTER: Duration = Duration::from_secs(DAY);
// An upload's address lasts at most a day, so a younger blob may still be one in flight.
const ORPHAN_DELETE_AFTER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(DAY)..=Duration::from_secs(30 * DAY);
const DEFAULT_RETRY_OUTAGE: Duration = Duration::from_secs(5);
const RETRY_OUTAGE_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(300);

impl CapacityConfig {
    /// Checks the pace keys in the server capacity tables.
    fn check_paces(&self, group: &mut Group<'_>, settings: &mut Settings) {
        group.group("advanced").group("tries").counts([(
            "journal",
            self.journal_tries,
            &mut settings.journal_tries,
            1..=10,
        )]);
        group.group("advanced").group("paces").durations([
            (
                "purge",
                self.purge.as_ref(),
                &mut settings.purge,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
            (
                "journal_retry",
                self.journal_retry.as_ref(),
                &mut settings.journal_retry,
                Duration::from_millis(10)..=Duration::from_secs(10),
            ),
            (
                "key_cache_sweep",
                self.key_cache_sweep.as_ref(),
                &mut settings.key_cache_sweep,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
        ]);
    }
}

impl CapacityConfig {
    fn check_batches(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        advanced.group("batches").counts([
            (
                "purge_step",
                self.purge_step,
                &mut settings.purge_step,
                10..=1000,
            ),
            (
                "deletion_journal",
                self.deletion_journal,
                &mut settings.deletion_journal,
                1..=1000,
            ),
            (
                "deletion_split",
                self.deletion_split,
                &mut settings.deletion_split,
                100..=10000,
            ),
        ]);
        settings.deletion_journal_page = advanced
            .group("batches")
            .count_text(
                "deletion_journal_page",
                self.deletion_journal_page.as_ref(),
                settings.deletion_journal_page,
                1..=1000,
            )
            .value;
        advanced.group("batches").counts([(
            "deletion_chunks",
            self.deletion_chunks,
            &mut settings.deletion_chunks,
            10..=10000,
        )]);
    }
}
