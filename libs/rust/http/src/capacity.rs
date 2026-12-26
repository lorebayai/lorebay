use std::ops::RangeInclusive;
use std::time::Duration;

use axum::http::Extensions;
use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, SizeText};
use typed_builder::TypedBuilder;

use crate::DEFAULT_WRITE_REPLAY;

/// The `capacity` keys HTTP reads, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// The time to answer a call, counted from the end of its body, `1s` to `10m`; `30s` by default.
    pub request_timeout: Option<DurationText>,
    /// The time for a short call, such as a token or an account change, at most `request_timeout`; the smaller of `10s` and that by default.
    pub quick_request_timeout: Option<DurationText>,
    /// The time `readiness` waits for `/readyz`, `500ms` to `30s`; `3s` by default.
    pub readiness_timeout: Option<DurationText>,
    /// The largest body unless a route sets its own, `64KiB` to `64MiB`; `1MiB` by default.
    pub body_limit: Option<SizeText>,
    /// The longest wait for the next part of a body, at most `body_time`; the smaller of `30s` and that by default.
    pub body_idle: Option<DurationText>,
    /// The time to read a whole body, `10s` to `30m`; `2m` by default.
    pub body_time: Option<DurationText>,
}

/// The numbers every request is answered under; `apply_problems` gives them to each request.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct HttpLimits {
    /// The time to answer a call, counted from the end of its body.
    #[builder(default = DEFAULT_REQUEST_TIMEOUT)]
    pub request_timeout: Duration,
    /// The largest body in bytes, unless a route sets its own.
    #[builder(default = DEFAULT_BODY_LIMIT)]
    pub body_limit: usize,
    /// The longest wait for the next part of a body.
    #[builder(default = DEFAULT_BODY_IDLE)]
    pub body_idle: Duration,
    /// The time to read a whole body.
    #[builder(default = DEFAULT_BODY_TIME)]
    pub body_time: Duration,
    /// How long a write's `Idempotency-Key` can replay its outcome, from `history.advanced.write_replay`.
    #[builder(default = DEFAULT_WRITE_REPLAY)]
    pub write_replay: Duration,
}

/// What `CapacityConfig::check` builds.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct HttpSettings {
    pub limits: HttpLimits,
    pub quick_request_timeout: Duration,
    pub readiness_timeout: Duration,
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group. Gives the numbers, and `request_timeout`,
    /// which other keys follow.
    pub fn check(&self, group: &mut Group<'_>) -> (HttpSettings, Checked<Duration>) {
        let request = group.duration(
            "request_timeout",
            self.request_timeout.as_ref(),
            DEFAULT_REQUEST_TIMEOUT,
            REQUEST_TIMEOUT_RANGE,
        );
        let mut advanced = group.group("advanced");
        let quick = advanced.duration(
            "quick_request_timeout",
            self.quick_request_timeout.as_ref(),
            DEFAULT_QUICK_REQUEST_TIMEOUT.min(request.value),
            DURATION_RANGE,
        );
        advanced.at_most(&quick, &request);
        let readiness = advanced.duration(
            "readiness_timeout",
            self.readiness_timeout.as_ref(),
            DEFAULT_READINESS_TIMEOUT,
            READINESS_TIMEOUT_RANGE,
        );
        let mut body = advanced.group("body");
        let limit = body.size(
            "limit",
            self.body_limit.as_ref(),
            DEFAULT_BODY_LIMIT as u64,
            BODY_LIMIT_RANGE,
        );
        let time = body.duration(
            "time",
            self.body_time.as_ref(),
            DEFAULT_BODY_TIME,
            BODY_TIME_RANGE,
        );
        let idle = body.duration(
            "idle",
            self.body_idle.as_ref(),
            DEFAULT_BODY_IDLE.min(time.value),
            DURATION_RANGE,
        );
        body.at_most(&idle, &time);
        let limits = HttpLimits::builder()
            .request_timeout(request.value)
            .body_limit(usize::try_from(limit.value).unwrap_or(DEFAULT_BODY_LIMIT))
            .body_idle(idle.value)
            .body_time(time.value)
            .build();
        let settings = HttpSettings::builder()
            .limits(limits)
            .quick_request_timeout(quick.value)
            .readiness_timeout(readiness.value)
            .build();
        (settings, request)
    }
}

impl Default for HttpLimits {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl HttpLimits {
    /// The server's numbers for the request these extensions belong to; the defaults without a
    /// server around its router.
    pub fn of(extensions: &Extensions) -> Self {
        extensions.get::<Self>().copied().unwrap_or_default()
    }
}

/// Checks `history.advanced.write_replay`, `1d` to `365d` and `30d` by default, through the
/// `history.advanced` group.
pub fn check_write_replay(written: Option<&DurationText>, advanced: &mut Group<'_>) -> Duration {
    advanced
        .duration(
            "write_replay",
            written,
            DEFAULT_WRITE_REPLAY,
            WRITE_REPLAY_RANGE,
        )
        .value
}

/// The quick request timeout unless `quick_request_timeout` sets another.
pub const DEFAULT_QUICK_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(600);
const DEFAULT_READINESS_TIMEOUT: Duration = Duration::from_secs(3);
const READINESS_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(500)..=Duration::from_secs(30);
const DEFAULT_BODY_LIMIT: usize = 1 << 20;
const BODY_LIMIT_RANGE: RangeInclusive<u64> = (64 << 10)..=(64 << 20);
const DEFAULT_BODY_IDLE: Duration = Duration::from_secs(30);
const DEFAULT_BODY_TIME: Duration = Duration::from_secs(120);
const BODY_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(10)..=Duration::from_secs(1_800);
const WRITE_REPLAY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(86_400)..=Duration::from_secs(365 * 86_400);
