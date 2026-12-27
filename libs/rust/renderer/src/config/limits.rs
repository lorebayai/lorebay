use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group, SizeText, format_duration};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The sidecar's `limits` section, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct LimitsConfig {
    /// How long Chromium has for a web page's screenshot, `1s` to `35s`; `15s` by default.
    pub page_time: Option<DurationText>,
    /// How long `ffprobe` has to read a video or audio file, `1s` to `35s`; `10s` by default.
    pub probe_time: Option<DurationText>,
    /// How long the connection to the render source may take to open, `1s` to `60s`; `5s` by default.
    pub source_connect: Option<DurationText>,
    /// How long the render source may take for each read, `1s` to `60s`; `10s` by default.
    pub source_read: Option<DurationText>,
    /// The `Retry-After` of `render.busy`, whole seconds from `1s` to `60s`; `1s` by default.
    pub busy_retry_after: Option<DurationText>,
    /// The largest source of an `extract`, `1MB` to `1GB`; `100MB` by default.
    pub largest_text_source: Option<SizeText>,
    /// The largest source of every other rendition, `1MB` to `1GB`; `40MB` by default.
    pub largest_source: Option<SizeText>,
    /// The most bytes a rendition can have under any request's bound, `10MB` to `100MB`; `100MB` by default.
    pub largest_output: Option<SizeText>,
    /// The largest request body, `64KiB` to `16MiB`; `2MiB` by default.
    pub request_body: Option<SizeText>,
    /// The most hidden runs a request can give, 1 to 10,000; 10,000 by default.
    pub hidden_runs: Option<i64>,
    /// The rendition's chunks held for a slow caller, 1 to 64; 4 by default.
    pub chunks_at_once: Option<i64>,
    /// How often the sandbox looks whether its converter has ended, `1ms` to `1s`; `20ms` by default.
    pub tool_poll: Option<DurationText>,
    /// Time reserved before the conversion or request deadline to send PDF page images without optional text, `100ms` to `15s`; `2s` by default.
    pub optional_text_margin: Option<DurationText>,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LimitSettings {
    #[builder(default = Duration::from_secs(15))]
    pub(crate) page_time: Duration,
    #[builder(default = Duration::from_secs(10))]
    pub(crate) probe_time: Duration,
    #[builder(default = Duration::from_secs(5))]
    pub(crate) source_connect: Duration,
    #[builder(default = Duration::from_secs(10))]
    pub(crate) source_read: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub(crate) busy_retry_after: Duration,
    // An extract's answer can hold 100,000,000 bytes of text, so its source can be as large.
    #[builder(default = 100_000_000_u64)]
    pub(crate) largest_text_source: u64,
    #[builder(default = 40_000_000_u64)]
    pub(crate) largest_source: u64,
    #[builder(default = 100_000_000_u64)]
    pub(crate) largest_output: u64,
    #[builder(default = 2_usize << 20)]
    pub(crate) request_body: usize,
    #[builder(default = 10_000_usize)]
    pub(crate) hidden_runs: usize,
    #[builder(default = 4_usize)]
    pub(crate) chunks_at_once: usize,
    #[builder(default = Duration::from_millis(20))]
    pub(crate) tool_poll: Duration,
    #[builder(default = Duration::from_secs(2))]
    pub(crate) optional_text_margin: Duration,
}

impl Default for LimitSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl LimitsConfig {
    pub(super) fn check(&self, group: &mut Group<'_>) -> LimitSettings {
        let mut settings = LimitSettings::default();
        self.check_times(group, &mut settings);
        self.check_sizes(group, &mut settings);
        settings.hidden_runs = group
            .count(
                "hidden_runs",
                self.hidden_runs,
                settings.hidden_runs,
                HIDDEN_RUNS_RANGE,
            )
            .value;
        settings.chunks_at_once = group
            .count(
                "chunks_at_once",
                self.chunks_at_once,
                settings.chunks_at_once,
                CHUNKS_AT_ONCE_RANGE,
            )
            .value;
        settings
    }

    fn check_times(&self, group: &mut Group<'_>, settings: &mut LimitSettings) {
        for (key, written, time, allowed) in [
            (
                "page_time",
                &self.page_time,
                &mut settings.page_time,
                TOOL_TIME_RANGE,
            ),
            (
                "probe_time",
                &self.probe_time,
                &mut settings.probe_time,
                TOOL_TIME_RANGE,
            ),
            (
                "source_connect",
                &self.source_connect,
                &mut settings.source_connect,
                SOURCE_TIME_RANGE,
            ),
            (
                "source_read",
                &self.source_read,
                &mut settings.source_read,
                SOURCE_TIME_RANGE,
            ),
            (
                "tool_poll",
                &self.tool_poll,
                &mut settings.tool_poll,
                TOOL_POLL_RANGE,
            ),
            (
                "optional_text_margin",
                &self.optional_text_margin,
                &mut settings.optional_text_margin,
                TEXT_MARGIN_RANGE,
            ),
        ] {
            *time = group.duration(key, written.as_ref(), *time, allowed).value;
        }
        let busy = group.duration(
            "busy_retry_after",
            self.busy_retry_after.as_ref(),
            settings.busy_retry_after,
            BUSY_RETRY_AFTER_RANGE,
        );
        // `Retry-After` counts whole seconds.
        if busy.value.subsec_nanos() == 0 {
            settings.busy_retry_after = busy.value;
        } else {
            let nearest = Duration::from_secs((busy.value + HALF_SECOND).as_secs());
            let allowed = format!("whole seconds, such as {}", format_duration(nearest));
            group.refuse_number(&busy, allowed, &[]);
        }
    }

    fn check_sizes(&self, group: &mut Group<'_>, settings: &mut LimitSettings) {
        for (key, written, size, allowed) in [
            (
                "largest_text_source",
                &self.largest_text_source,
                &mut settings.largest_text_source,
                SOURCE_SIZE_RANGE,
            ),
            (
                "largest_source",
                &self.largest_source,
                &mut settings.largest_source,
                SOURCE_SIZE_RANGE,
            ),
            (
                "largest_output",
                &self.largest_output,
                &mut settings.largest_output,
                OUTPUT_SIZE_RANGE,
            ),
        ] {
            *size = group.size(key, written.as_ref(), *size, allowed).value;
        }
        let body = group.size(
            "request_body",
            self.request_body.as_ref(),
            settings.request_body as u64,
            REQUEST_BODY_RANGE,
        );
        settings.request_body = usize::try_from(body.value).unwrap_or(usize::MAX);
    }
}

const HALF_SECOND: Duration = Duration::from_millis(500);
// Both end before the 40 seconds a converter's tool can run.
const TOOL_TIME_RANGE: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(35);
const SOURCE_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(60);
const BUSY_RETRY_AFTER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(60);
const TOOL_POLL_RANGE: RangeInclusive<Duration> = Duration::from_millis(1)..=Duration::from_secs(1);
const TEXT_MARGIN_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(15);
const SOURCE_SIZE_RANGE: RangeInclusive<u64> = 1_000_000..=1_000_000_000;
const OUTPUT_SIZE_RANGE: RangeInclusive<u64> = 10_000_000..=100_000_000;
const REQUEST_BODY_RANGE: RangeInclusive<u64> = 64 << 10..=16 << 20;
const HIDDEN_RUNS_RANGE: RangeInclusive<usize> = 1..=10_000;
const CHUNKS_AT_ONCE_RANGE: RangeInclusive<usize> = 1..=64;
