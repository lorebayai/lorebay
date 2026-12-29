use std::num::NonZeroUsize;
use std::time::Duration;

use lorebay_config::{Checked, CountText, DurationText, Group};
use typed_builder::TypedBuilder;

use crate::Settings;

/// The `capacity` keys Core reads, as written; `check` sets them over the defaults.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub lapse_batch: Option<i64>,
    pub export_batch: Option<i64>,
    pub export_index_batch: Option<CountText>,
    pub events_batch: Option<i64>,
    pub feed_batch: Option<i64>,
    pub preview_backfill_batch: Option<CountText>,
    pub preview_tries: Option<i64>,
    pub write_tries: Option<i64>,
    pub new_name_tries: Option<i64>,
    pub short_link_tries: Option<i64>,

    pub event_tries: Option<i64>,
    pub task_times: Option<DurationText>,
    pub request_reminders: Option<DurationText>,
    pub goal_health: Option<DurationText>,
    pub held_answers: Option<DurationText>,
    pub run_budget: Option<DurationText>,
    pub export_build: Option<DurationText>,
    pub export_retry: Option<DurationText>,
    pub preview_claim: Option<DurationText>,
    pub preview_retry: Option<DurationText>,
    pub preview_down_wait: Option<DurationText>,
    pub preview_outage_pause: Option<DurationText>,
    pub preview_warning_gap: Option<DurationText>,
    pub preview_backfill: Option<DurationText>,
    pub extract_retry: Option<DurationText>,
    pub office_report_poll: Option<DurationText>,
    pub search_wait: Option<DurationText>,
    pub event_poll: Option<DurationText>,
    pub event_wake: Option<DurationText>,
    pub event_wake_window: Option<DurationText>,
    pub event_retry: Option<DurationText>,
    /// Previews one process renders side by side, 1 to 64; 4 by default.
    pub previews_at_once: Option<i64>,
    /// Searches one process runs side by side, 1 to 64; 2 by default.
    pub searches_at_once: Option<CountText>,
    /// Exports one process builds side by side, each of another namespace, 1 to 16; 2 by default.
    pub exports_at_once: Option<i64>,
    /// IDs in a people filter, Feed read or preview batch, 100 to 500; 100 by default.
    pub filter_ids: Option<i64>,
}

/// The Core pace keys in the server capacity tables.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Paces {
    #[builder(default = Duration::from_secs(15))]
    pub task_times: Duration,
    #[builder(default = Duration::from_secs(15))]
    pub request_reminders: Duration,
    #[builder(default = Duration::from_secs(15))]
    pub goal_health: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub held_answers: Duration,
    #[builder(default = Duration::from_secs(20))]
    pub run_budget: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub export_build: Duration,
    #[builder(default = Duration::from_secs(60))]
    pub export_retry: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub preview_claim: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub preview_retry: Duration,
    #[builder(default = Duration::from_secs(60))]
    pub preview_down_wait: Duration,
    #[builder(default = Duration::from_secs(55))]
    pub preview_outage_pause: Duration,
    #[builder(default = Duration::from_secs(60))]
    pub preview_warning_gap: Duration,
    #[builder(default = Duration::from_secs(24 * 60 * 60))]
    pub preview_backfill: Duration,
    #[builder(default = Duration::from_secs(30))]
    pub extract_retry: Duration,
    #[builder(default = Duration::from_millis(500))]
    pub office_report_poll: Duration,
    #[builder(default = Duration::from_secs(2))]
    pub search_wait: Duration,
    #[builder(default = Duration::from_millis(500))]
    pub event_poll: Duration,
    #[builder(default = Duration::from_millis(100))]
    pub event_wake: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub event_wake_window: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub event_retry: Duration,
}

impl Default for Paces {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl CapacityConfig {
    /// Checks the keys through the `capacity` group and sets them on `settings`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) -> Checked<Duration> {
        let previews = group.count(
            "previews_at_once",
            self.previews_at_once,
            settings.previews_at_once.get(),
            1..=PREVIEWS_AT_ONCE_MAX,
        );
        let mut advanced = group.group("advanced");
        let exports = advanced.count(
            "exports_at_once",
            self.exports_at_once,
            settings.exports_at_once.get(),
            1..=EXPORTS_AT_ONCE_MAX,
        );
        let searches = advanced.count_text(
            "searches_at_once",
            self.searches_at_once.as_ref(),
            settings.searches_at_once.get(),
            1..=SEARCHES_AT_ONCE_MAX,
        );
        settings.filter_ids = advanced
            .count(
                "filter_ids",
                self.filter_ids,
                settings.filter_ids,
                100..=500,
            )
            .value;
        settings.previews_at_once =
            NonZeroUsize::new(previews.value).unwrap_or(settings.previews_at_once);
        settings.searches_at_once =
            NonZeroUsize::new(searches.value).unwrap_or(settings.searches_at_once);
        settings.exports_at_once =
            NonZeroUsize::new(exports.value).unwrap_or(settings.exports_at_once);
        self.check_batches(group, settings);
        self.check_paces(&mut group.group("advanced"), settings)
    }
}

pub(crate) const DEFAULT_FILTER_IDS: usize = 100;

pub(crate) const DEFAULT_PREVIEWS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(3);
// Each may use 512 MB.
const PREVIEWS_AT_ONCE_MAX: usize = 64;
pub(crate) const DEFAULT_SEARCHES_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
// SQLite serves every read and write on one connection, and ranking runs on blocking threads.
const SEARCHES_AT_ONCE_MAX: usize = 64;
pub(crate) const DEFAULT_EXPORTS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
// A build holds about 25 MiB, so more would crowd out the rest of the server.
const EXPORTS_AT_ONCE_MAX: usize = 16;

impl CapacityConfig {
    fn check_paces(&self, advanced: &mut Group<'_>, settings: &mut Settings) -> Checked<Duration> {
        advanced.group("paces").durations([
            (
                "task_times",
                self.task_times.as_ref(),
                &mut settings.paces.task_times,
                Duration::from_secs(1)..=Duration::from_secs(300),
            ),
            (
                "request_reminders",
                self.request_reminders.as_ref(),
                &mut settings.paces.request_reminders,
                Duration::from_secs(1)..=Duration::from_secs(300),
            ),
            (
                "goal_health",
                self.goal_health.as_ref(),
                &mut settings.paces.goal_health,
                Duration::from_secs(1)..=Duration::from_secs(300),
            ),
            (
                "held_answers",
                self.held_answers.as_ref(),
                &mut settings.paces.held_answers,
                Duration::from_millis(100)..=Duration::from_secs(1),
            ),
            (
                "run_budget",
                self.run_budget.as_ref(),
                &mut settings.paces.run_budget,
                Duration::from_secs(5)..=Duration::from_secs(300),
            ),
            (
                "export_build",
                self.export_build.as_ref(),
                &mut settings.paces.export_build,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
            (
                "export_retry",
                self.export_retry.as_ref(),
                &mut settings.paces.export_retry,
                Duration::from_secs(1)..=Duration::from_secs(3600),
            ),
            (
                "extract_retry",
                self.extract_retry.as_ref(),
                &mut settings.paces.extract_retry,
                Duration::from_secs(1)..=Duration::from_secs(3600),
            ),
        ]);
        self.check_preview_paces(advanced, settings);
        self.check_event_paces(advanced, settings)
    }

    fn check_preview_paces(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        advanced.group("paces").durations([
            (
                "preview_down_wait",
                self.preview_down_wait.as_ref(),
                &mut settings.paces.preview_down_wait,
                Duration::from_secs(1)..=Duration::from_secs(3600),
            ),
            (
                "preview_outage_pause",
                self.preview_outage_pause.as_ref(),
                &mut settings.paces.preview_outage_pause,
                Duration::from_secs(1)..=Duration::from_secs(3600),
            ),
            (
                "preview_warning_gap",
                self.preview_warning_gap.as_ref(),
                &mut settings.paces.preview_warning_gap,
                Duration::from_secs(1)..=Duration::from_secs(3600),
            ),
            (
                "preview_backfill",
                self.preview_backfill.as_ref(),
                &mut settings.paces.preview_backfill,
                Duration::from_secs(60)..=Duration::from_secs(7 * 24 * 3600),
            ),
            (
                "search_wait",
                self.search_wait.as_ref(),
                &mut settings.paces.search_wait,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
        ]);
    }

    fn check_event_paces(
        &self,
        advanced: &mut Group<'_>,
        settings: &mut Settings,
    ) -> Checked<Duration> {
        let mut paces = advanced.group("paces");
        paces.durations([
            (
                "preview_claim",
                self.preview_claim.as_ref(),
                &mut settings.paces.preview_claim,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
            (
                "preview_retry",
                self.preview_retry.as_ref(),
                &mut settings.paces.preview_retry,
                Duration::from_millis(100)..=Duration::from_secs(60),
            ),
            (
                "office_report_poll",
                self.office_report_poll.as_ref(),
                &mut settings.paces.office_report_poll,
                Duration::from_millis(50)..=Duration::from_secs(2),
            ),
            (
                "event_wake",
                self.event_wake.as_ref(),
                &mut settings.paces.event_wake,
                Duration::from_millis(10)..=Duration::from_secs(1),
            ),
            (
                "event_wake_window",
                self.event_wake_window.as_ref(),
                &mut settings.paces.event_wake_window,
                Duration::from_millis(100)..=Duration::from_secs(10),
            ),
            (
                "event_retry",
                self.event_retry.as_ref(),
                &mut settings.paces.event_retry,
                Duration::from_millis(100)..=Duration::from_secs(2),
            ),
        ]);
        let poll = paces.duration(
            "event_poll",
            self.event_poll.as_ref(),
            settings.paces.event_poll,
            Duration::from_millis(50)..=Duration::from_secs(2),
        );
        settings.paces.event_poll = poll.value;
        advanced.group("tries").counts([(
            "event",
            self.event_tries,
            &mut settings.event_tries,
            1..=6,
        )]);
        poll
    }
}

impl CapacityConfig {
    fn check_batches(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        advanced.group("batches").counts([
            (
                "lapse",
                self.lapse_batch,
                &mut settings.lapse_batch,
                1..=500,
            ),
            (
                "export",
                self.export_batch,
                &mut settings.export_batch,
                1..=1000,
            ),
            (
                "events",
                self.events_batch,
                &mut settings.events_batch,
                1..=1000,
            ),
            ("feed", self.feed_batch, &mut settings.feed_batch, 25..=1000),
        ]);
        let mut batches = advanced.group("batches");
        settings.preview_backfill_batch = batches
            .count_text(
                "preview_backfill",
                self.preview_backfill_batch.as_ref(),
                settings.preview_backfill_batch,
                1..=1000,
            )
            .value;
        settings.export_index_batch = batches
            .count_text(
                "export_index",
                self.export_index_batch.as_ref(),
                settings.export_index_batch,
                1..=1000,
            )
            .value;
        self.check_tries(&mut advanced, settings);
    }

    fn check_tries(&self, advanced: &mut Group<'_>, settings: &mut Settings) {
        advanced.group("tries").counts([(
            "preview",
            self.preview_tries,
            &mut settings.preview_tries,
            1..=10,
        )]);
        advanced.group("tries").counts([(
            "write",
            self.write_tries,
            &mut settings.write_tries,
            1..=10,
        )]);
        advanced.group("tries").counts([(
            "new_name",
            self.new_name_tries,
            &mut settings.new_name_tries,
            4..=100,
        )]);
        advanced.group("tries").counts([(
            "short_link",
            self.short_link_tries,
            &mut settings.short_link_tries,
            2..=20,
        )]);
    }
}
