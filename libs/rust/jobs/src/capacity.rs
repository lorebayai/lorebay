use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, DurationText, Group, format_duration};
use typed_builder::TypedBuilder;

/// The `capacity` keys jobs read, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// The time one job step may take, `2s` to `10m`; unset, the largest of `30s` and the times it must outlast.
    pub job_step_time: Option<DurationText>,
    /// The time between clean-up passes, `1m` to `24h`; `1h` by default.
    pub clean_up_every: Option<DurationText>,
    /// A shrunken SQLite batch doubles once its work takes under the write time divided by this, 2 to 10; 4 by default.
    pub sqlite_regrow: Option<i64>,
}

/// The numbers jobs run under.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct JobLimits {
    /// The time one job step may take.
    #[builder(default = DEFAULT_JOB_STEP_TIME)]
    pub step_time: Duration,
    /// The time between clean-up passes.
    #[builder(default = DEFAULT_CLEAN_UP_EVERY)]
    pub clean_up_every: Duration,
    #[builder(default = DEFAULT_SQLITE_REGROW)]
    pub sqlite_regrow: u32,
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group. `job_step_time` follows the write time, the
    /// storage timeout and the key provider's timeout.
    pub fn check(
        &self,
        write_time: &Checked<Duration>,
        storage_timeout: &Checked<Duration>,
        provider_timeout: &Checked<Duration>,
        group: &mut Group<'_>,
    ) -> JobLimits {
        let mut advanced = group.group("advanced");
        // One step can spend the provider's timeout on each of two tries.
        let tries = provider_timeout.value * 2;
        let slowest = write_time.value.max(storage_timeout.value).max(tries);
        let step = advanced.duration(
            "job_step_time",
            self.job_step_time.as_ref(),
            DEFAULT_JOB_STEP_TIME.max(slowest * 2),
            JOB_STEP_TIME_RANGE,
        );
        advanced.more_than(&step, write_time);
        advanced.more_than(&step, storage_timeout);
        if step.value <= tries {
            let allowed = format!("more than {}", format_duration(tries));
            advanced.refuse_number(&step, allowed, &[provider_timeout]);
        }
        let clean_up_every = advanced.duration(
            "clean_up_every",
            self.clean_up_every.as_ref(),
            DEFAULT_CLEAN_UP_EVERY,
            CLEAN_UP_EVERY_RANGE,
        );
        let regrow = advanced.group("sqlite").count(
            "regrow",
            self.sqlite_regrow,
            DEFAULT_SQLITE_REGROW,
            SQLITE_REGROW_RANGE,
        );
        JobLimits::builder()
            .step_time(step.value)
            .clean_up_every(clean_up_every.value)
            .sqlite_regrow(regrow.value)
            .build()
    }
}

impl Default for JobLimits {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_JOB_STEP_TIME: Duration = Duration::from_secs(30);
const JOB_STEP_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(2)..=Duration::from_secs(600);
const DEFAULT_CLEAN_UP_EVERY: Duration = Duration::from_secs(3_600);
const CLEAN_UP_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(86_400);
const DEFAULT_SQLITE_REGROW: u32 = 4;
const SQLITE_REGROW_RANGE: RangeInclusive<u32> = 2..=10;
