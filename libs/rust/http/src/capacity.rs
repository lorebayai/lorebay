use std::ops::RangeInclusive;
use std::time::Duration;

use axum::http::Extensions;
use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, SizeText};
use lorebay_types::DEFAULT_RETRY_BUSY;
use typed_builder::TypedBuilder;

use crate::DEFAULT_WRITE_REPLAY;

/// The `capacity` keys HTTP reads, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub connections_at_once: Option<i64>,
    pub requests_at_once: Option<i64>,
    /// Leading IPv6 bits that name one client, 48 to 64; 64 by default.
    pub ipv6_group: Option<i64>,
    pub accept_retry: Option<DurationText>,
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
    /// The largest body read for an unknown path, `64KiB` to `64MiB`; `2MiB` by default.
    pub proxy_body: Option<SizeText>,
    /// The delay an answer asks for when the server is busy, `1s` to `60s`; `1s` by default.
    pub retry_busy: Option<DurationText>,
    /// The rows of a page whose size the caller leaves out, 1 to 100; 25 by default.
    pub pages_list: Option<i64>,
    /// The tasks of a page of a task list, 1 to 100; 20 by default.
    pub pages_tool: Option<i64>,
    /// The cards of one part of the Feed across all spaces, 1 to 100; 50 by default.
    pub pages_seen: Option<i64>,
    /// The largest page a caller may ask for, 100 to 500; 100 by default.
    pub pages_largest: Option<i64>,
}

/// The numbers every request is answered under; `apply_problems` gives them to each request.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct HttpLimits {
    #[builder(default = DEFAULT_ACCEPT_RETRY)]
    pub accept_retry: Duration,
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
    /// The largest body in bytes read for an unknown path.
    #[builder(default = DEFAULT_PROXY_BODY)]
    pub proxy_body: usize,
    /// The delay an answer asks for when the server is busy.
    #[builder(default = DEFAULT_RETRY_BUSY)]
    pub retry_busy: Duration,
    #[builder(default = PageSizes::default())]
    pub pages: PageSizes,
    /// How long a write's `Idempotency-Key` can replay its outcome, from `history.advanced.write_replay`.
    #[builder(default = DEFAULT_WRITE_REPLAY)]
    pub write_replay: Duration,
}

/// The rows a page of a list holds.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct PageSizes {
    /// A page whose size the caller leaves out.
    #[builder(default = DEFAULT_PAGE_LIST)]
    pub list: u16,
    /// A page of a task list.
    #[builder(default = DEFAULT_PAGE_TOOL)]
    pub tool: u16,
    /// One part of the Feed across all spaces.
    #[builder(default = DEFAULT_PAGE_SEEN)]
    pub seen: u16,
    /// The largest page a caller may ask for.
    #[builder(default = DEFAULT_PAGE_LARGEST)]
    pub largest: u16,
}

/// What `CapacityConfig::check` builds.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct HttpSettings {
    pub limits: HttpLimits,
    pub connections_at_once: usize,
    pub requests_at_once: usize,
    pub ipv6_group: u8,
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
        let (connections, requests, ipv6) = self.check_admission(group);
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
        let (body_limit, body_idle, body_time) = self.check_body(&mut advanced.group("body"));
        let proxy_body = advanced.group("proxy").size(
            "body",
            self.proxy_body.as_ref(),
            DEFAULT_PROXY_BODY as u64,
            BODY_LIMIT_RANGE,
        );
        let retry_busy = advanced.group("retry_after").duration(
            "busy",
            self.retry_busy.as_ref(),
            DEFAULT_RETRY_BUSY,
            RETRY_BUSY_RANGE,
        );
        let pages = self.check_pages(&mut advanced.group("pages"));
        let mut limits = HttpLimits::builder()
            .request_timeout(request.value)
            .body_limit(body_limit)
            .body_idle(body_idle)
            .body_time(body_time)
            .proxy_body(usize::try_from(proxy_body.value).unwrap_or(DEFAULT_PROXY_BODY))
            .retry_busy(retry_busy.value)
            .pages(pages)
            .build();
        self.check_paces(group, &mut limits);
        let settings = HttpSettings::builder()
            .limits(limits)
            .connections_at_once(connections)
            .requests_at_once(requests)
            .ipv6_group(ipv6)
            .quick_request_timeout(quick.value)
            .readiness_timeout(readiness.value)
            .build();
        (settings, request)
    }

    fn check_admission(&self, group: &mut Group<'_>) -> (usize, usize, u8) {
        let connections = group.count(
            "connections_at_once",
            self.connections_at_once,
            DEFAULT_CONNECTIONS_AT_ONCE,
            CONNECTIONS_AT_ONCE_RANGE,
        );
        let requests = group.count(
            "requests_at_once",
            self.requests_at_once,
            DEFAULT_REQUESTS_AT_ONCE,
            REQUESTS_AT_ONCE_RANGE,
        );
        let ipv6 = group.group("advanced").count(
            "ipv6_group",
            self.ipv6_group,
            DEFAULT_IPV6_GROUP,
            IPV6_GROUP_RANGE,
        );
        (connections.value, requests.value, ipv6.value)
    }

    /// The body's largest size, its longest wait and its whole time.
    fn check_body(&self, body: &mut Group<'_>) -> (usize, Duration, Duration) {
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
        let limit = usize::try_from(limit.value).unwrap_or(DEFAULT_BODY_LIMIT);
        (limit, idle.value, time.value)
    }

    fn check_pages(&self, group: &mut Group<'_>) -> PageSizes {
        let defaults = PageSizes::default();
        let mut count =
            |key, written, default, allowed| group.count(key, written, default, allowed).value;
        PageSizes::builder()
            .list(count("list", self.pages_list, defaults.list, PAGE_RANGE))
            .tool(count("tool", self.pages_tool, defaults.tool, PAGE_RANGE))
            .seen(count("seen", self.pages_seen, defaults.seen, PAGE_RANGE))
            .largest(count(
                "largest",
                self.pages_largest,
                defaults.largest,
                LARGEST_PAGE_RANGE,
            ))
            .build()
    }
}

impl Default for PageSizes {
    fn default() -> Self {
        Self::builder().build()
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
pub(crate) const DEFAULT_ACCEPT_RETRY: Duration = Duration::from_millis(100);
pub(crate) const DEFAULT_READINESS_TIMEOUT: Duration = Duration::from_secs(3);
const READINESS_TIMEOUT_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(500)..=Duration::from_secs(30);
const DEFAULT_BODY_LIMIT: usize = 1 << 20;
const BODY_LIMIT_RANGE: RangeInclusive<u64> = (64 << 10)..=(64 << 20);
const DEFAULT_BODY_IDLE: Duration = Duration::from_secs(30);
pub(crate) const DEFAULT_BODY_TIME: Duration = Duration::from_secs(120);
const BODY_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(10)..=Duration::from_secs(1_800);
const DEFAULT_PROXY_BODY: usize = 2 << 20;
const RETRY_BUSY_RANGE: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(60);
const DEFAULT_PAGE_LIST: u16 = 25;
const DEFAULT_PAGE_TOOL: u16 = 20;
const DEFAULT_PAGE_SEEN: u16 = 50;
const DEFAULT_PAGE_LARGEST: u16 = 100;
const PAGE_RANGE: RangeInclusive<u16> = 1..=100;
// The web and the CLI ask for 100, so the largest page is never smaller.
const LARGEST_PAGE_RANGE: RangeInclusive<u16> = 100..=500;
const WRITE_REPLAY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(86_400)..=Duration::from_secs(365 * 86_400);

impl CapacityConfig {
    /// Checks the pace keys in the server capacity tables.
    fn check_paces(&self, group: &mut Group<'_>, settings: &mut HttpLimits) {
        group.group("advanced").group("paces").durations([(
            "accept_retry",
            self.accept_retry.as_ref(),
            &mut settings.accept_retry,
            Duration::from_millis(10)..=Duration::from_secs(5),
        )]);
    }
}

pub(crate) const DEFAULT_CONNECTIONS_AT_ONCE: usize = 2_048;
const CONNECTIONS_AT_ONCE_RANGE: RangeInclusive<usize> = 64..=65_536;
const DEFAULT_REQUESTS_AT_ONCE: usize = 512;
const REQUESTS_AT_ONCE_RANGE: RangeInclusive<usize> = 4..=10_000;
const DEFAULT_IPV6_GROUP: u8 = 64;
const IPV6_GROUP_RANGE: RangeInclusive<u8> = 48..=64;
