use std::num::{NonZeroU32, NonZeroUsize};
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::TaskTimers;
use crate::domain::TASK_LINKS_MAX;

/// The server config's `core` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    /// Least time between saves of an agent's last call, `1s` to `1h`; `1m` by default.
    #[builder(default = None)]
    pub agent_activity_saved_every: Option<DurationText>,
    /// The finding entries a goal check shows, a run of failures counting as one; positive, 20 by default.
    #[builder(default = None)]
    pub check_findings_shown: Option<u32>,
    /// How long an export's record outlasts its file and contents index, `1s` to `3650d`; `30d` by default.
    #[builder(default = None)]
    pub export_record_kept: Option<DurationText>,
    /// Exports one process builds side by side, each of a different namespace: 1 to 16, 2 by default.
    #[builder(default = None)]
    pub exports_at_once: Option<usize>,
    /// Rows one `core.files` purge step reads: 1 to `purge_batch_rows - 1`, 250 by default.
    #[builder(default = None)]
    pub file_purge_step_rows: Option<u32>,
    /// The old slugs a namespace keeps, positive, 10 by default. Lowering it frees none; a namespace at or past it adds none.
    #[builder(default = None)]
    pub kept_slugs_max: Option<u32>,
    /// Rows one `core.home` space or record purge batch takes, and the row ceiling of one `core.files` step: 2 to 1000, 1000 by default.
    #[builder(default = None)]
    pub purge_batch_rows: Option<u32>,
    /// How long a started file upload and its address last, `1s` to `24h`; `1h` by default.
    #[builder(default = None)]
    pub upload_store_lifetime: Option<DurationText>,
    /// The sub-tasks an agent's read of a task names before it counts the rest: 1 to 100, 10 by default.
    #[builder(default = None)]
    pub subtasks_named: Option<usize>,
    /// The matching lines a refused ambiguous passage quote names before it counts the rest: 1 to 100, 10 by default.
    #[builder(default = None)]
    pub passage_lines_named: Option<usize>,
    /// The removed items a refused text names before it counts the rest: 1 to 100, 10 by default.
    #[builder(default = None)]
    pub removed_items_named: Option<usize>,
    /// Bytes per allowed character scanned before a text is refused as too long: 4 to 32, 6 by default.
    #[builder(default = None)]
    pub scan_bytes_per_character: Option<usize>,
    /// The tasks of a person's other agents a session start names before it counts the rest: 1 to 100, 5 by default.
    #[builder(default = None)]
    pub other_agent_tasks_named: Option<usize>,
    /// The tasks of others' work an agent is told of before it counts the rest: 1 to 5, 5 by default.
    #[builder(default = None)]
    pub news_tasks_shown: Option<usize>,
    /// The checkpoint headlines in one line of others' work: 1 to 10, 3 by default.
    #[builder(default = None)]
    pub news_headlines_shown: Option<usize>,
    /// How far a session start reaches back for others' work, `1h` to `30d`; `3d` by default.
    #[builder(default = None)]
    pub news_at_start_covers: Option<DurationText>,
    /// The time without a call after which a tool answer covers every task, `1m` to `24h`; `10m` by default.
    #[builder(default = None)]
    pub news_after_pause: Option<DurationText>,
    /// The tasks one read of others' work looks at: 10 to 1,000, 200 by default.
    #[builder(default = None)]
    pub news_tasks_read: Option<usize>,
}

/// Core's checked numbers, each unset one at its default.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Settings {
    pub agent_activity_saved_every: Duration,
    pub check_findings_shown: NonZeroU32,
    pub export_record_kept: Duration,
    pub exports_at_once: NonZeroUsize,
    pub file_purge_step_rows: NonZeroU32,
    pub kept_slugs_max: NonZeroU32,
    pub purge_batch_rows: NonZeroU32,
    pub subtasks_named: NonZeroUsize,
    pub passage_lines_named: NonZeroUsize,
    pub removed_items_named: NonZeroUsize,
    pub scan_bytes_per_character: NonZeroUsize,
    pub other_agent_tasks_named: NonZeroUsize,
    pub news_tasks_shown: NonZeroUsize,
    pub news_headlines_shown: NonZeroUsize,
    pub news_at_start_covers: Duration,
    pub news_after_pause: Duration,
    pub news_tasks_read: NonZeroUsize,
    /// From `timers`: `TimersConfig::check` sets it.
    pub request_reminder: Duration,
    /// From `timers`: `TimersConfig::check` sets it.
    pub task_timers: TaskTimers,
    pub upload_store_lifetime: Duration,
}

/// The `timers` keys Core reads, as written; each `1s` to `3650d`.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TimersConfig {
    #[builder(default = None)]
    pub claim_lease: Option<DurationText>,
    #[builder(default = None)]
    pub lapse: Option<DurationText>,
    #[builder(default = None)]
    pub quiet: Option<DurationText>,
    #[builder(default = None)]
    pub quiet_early: Option<DurationText>,
    #[builder(default = None)]
    pub request_reminder: Option<DurationText>,
}

impl Config {
    /// Checks core settings through `group` and builds the numbers, with the default timers.
    pub fn check(&self, group: &mut Group<'_>) -> Settings {
        let defaults = Settings::default();
        let every = group.duration(
            "agent_activity_saved_every",
            self.agent_activity_saved_every.as_ref(),
            defaults.agent_activity_saved_every,
            AGENT_ACTIVITY_SAVED_EVERY_RANGE,
        );
        let findings = group.count(
            "check_findings_shown",
            self.check_findings_shown,
            defaults.check_findings_shown.get(),
            1..,
        );
        let (exports_at_once, export_record_kept) = self.check_exports(group, &defaults);
        let slugs = group.count(
            "kept_slugs_max",
            self.kept_slugs_max,
            defaults.kept_slugs_max.get(),
            1..,
        );
        let lifetime = group.duration(
            "upload_store_lifetime",
            self.upload_store_lifetime.as_ref(),
            defaults.upload_store_lifetime,
            UPLOAD_STORE_LIFETIME_RANGE,
        );
        let (subtasks, passage_lines, named) = self.check_named_limits(group, &defaults);
        let (file_purge_step_rows, purge_batch_rows) = self.check_purge_limits(group, &defaults);
        let mut settings = Settings {
            agent_activity_saved_every: every.value,
            check_findings_shown: NonZeroU32::new(findings.value)
                .unwrap_or(defaults.check_findings_shown),
            export_record_kept,
            exports_at_once,
            file_purge_step_rows,
            kept_slugs_max: NonZeroU32::new(slugs.value).unwrap_or(defaults.kept_slugs_max),
            purge_batch_rows,
            upload_store_lifetime: lifetime.value,
            subtasks_named: subtasks,
            passage_lines_named: passage_lines,
            other_agent_tasks_named: named,
            ..defaults
        };
        self.check_news(group, &mut settings);
        self.check_text_safety(group, &mut settings);
        settings
    }

    fn check_text_safety(&self, group: &mut Group<'_>, settings: &mut Settings) {
        for (key, written, value, allowed) in [
            (
                "removed_items_named",
                self.removed_items_named,
                &mut settings.removed_items_named,
                1..=REMOVED_ITEMS_NAMED_MAX,
            ),
            (
                "scan_bytes_per_character",
                self.scan_bytes_per_character,
                &mut settings.scan_bytes_per_character,
                SCAN_BYTES_PER_CHARACTER_RANGE,
            ),
        ] {
            let checked = group.count(key, written, value.get(), allowed);
            *value = NonZeroUsize::new(checked.value).unwrap_or(*value);
        }
    }

    fn check_news(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let defaults = Settings::default();
        for (key, written, value, allowed) in [
            (
                "news_tasks_shown",
                self.news_tasks_shown,
                &mut settings.news_tasks_shown,
                1..=NEWS_TASKS_SHOWN_MAX,
            ),
            (
                "news_headlines_shown",
                self.news_headlines_shown,
                &mut settings.news_headlines_shown,
                1..=NEWS_HEADLINES_SHOWN_MAX,
            ),
            (
                "news_tasks_read",
                self.news_tasks_read,
                &mut settings.news_tasks_read,
                NEWS_TASKS_READ_RANGE,
            ),
        ] {
            let checked = group.count(key, written, value.get(), allowed);
            *value = NonZeroUsize::new(checked.value).unwrap_or(*value);
        }
        settings.news_at_start_covers = group
            .duration(
                "news_at_start_covers",
                self.news_at_start_covers.as_ref(),
                defaults.news_at_start_covers,
                NEWS_AT_START_COVERS_RANGE,
            )
            .value;
        settings.news_after_pause = group
            .duration(
                "news_after_pause",
                self.news_after_pause.as_ref(),
                defaults.news_after_pause,
                NEWS_AFTER_PAUSE_RANGE,
            )
            .value;
    }

    fn check_exports(
        &self,
        group: &mut Group<'_>,
        defaults: &Settings,
    ) -> (NonZeroUsize, Duration) {
        let at_once = group.count(
            "exports_at_once",
            self.exports_at_once,
            defaults.exports_at_once.get(),
            1..=EXPORTS_AT_ONCE_MAX,
        );
        let kept = group.duration(
            "export_record_kept",
            self.export_record_kept.as_ref(),
            defaults.export_record_kept,
            TIMER_RANGE,
        );
        (
            NonZeroUsize::new(at_once.value).unwrap_or(defaults.exports_at_once),
            kept.value,
        )
    }

    fn check_named_limits(
        &self,
        group: &mut Group<'_>,
        defaults: &Settings,
    ) -> (NonZeroUsize, NonZeroUsize, NonZeroUsize) {
        let subtasks = group.count(
            "subtasks_named",
            self.subtasks_named,
            defaults.subtasks_named.get(),
            1..=TASK_LINKS_MAX,
        );
        let passage_lines = group.count(
            "passage_lines_named",
            self.passage_lines_named,
            defaults.passage_lines_named.get(),
            1..=PASSAGE_LINES_NAMED_MAX,
        );
        let named = group.count(
            "other_agent_tasks_named",
            self.other_agent_tasks_named,
            defaults.other_agent_tasks_named.get(),
            1..=OTHER_AGENT_TASKS_NAMED_MAX,
        );
        (
            NonZeroUsize::new(subtasks.value).unwrap_or(defaults.subtasks_named),
            NonZeroUsize::new(passage_lines.value).unwrap_or(defaults.passage_lines_named),
            NonZeroUsize::new(named.value).unwrap_or(defaults.other_agent_tasks_named),
        )
    }

    fn check_purge_limits(
        &self,
        group: &mut Group<'_>,
        defaults: &Settings,
    ) -> (NonZeroU32, NonZeroU32) {
        let batch = group.count(
            "purge_batch_rows",
            self.purge_batch_rows,
            defaults.purge_batch_rows.get(),
            2..=PURGE_BATCH_ROWS_MAX,
        );
        let step = group.count(
            "file_purge_step_rows",
            self.file_purge_step_rows,
            defaults.file_purge_step_rows.get(),
            1..,
        );
        if step.value >= batch.value {
            let allowed = match batch.value {
                2 => "1".to_owned(),
                max => format!("1 to {}", max - 1),
            };
            group.refuse_number(&step, allowed, &[&batch]);
        }
        (
            NonZeroU32::new(step.value).unwrap_or(defaults.file_purge_step_rows),
            NonZeroU32::new(batch.value).unwrap_or(defaults.purge_batch_rows),
        )
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            agent_activity_saved_every: DEFAULT_AGENT_ACTIVITY_SAVED_EVERY,
            check_findings_shown: DEFAULT_CHECK_FINDINGS_SHOWN,
            export_record_kept: DEFAULT_EXPORT_RECORD_KEPT,
            exports_at_once: DEFAULT_EXPORTS_AT_ONCE,
            file_purge_step_rows: DEFAULT_FILE_PURGE_STEP_ROWS,
            kept_slugs_max: DEFAULT_KEPT_SLUGS_MAX,
            purge_batch_rows: DEFAULT_PURGE_BATCH_ROWS,
            subtasks_named: DEFAULT_SUBTASKS_NAMED,
            passage_lines_named: DEFAULT_PASSAGE_LINES_NAMED,
            removed_items_named: DEFAULT_REMOVED_ITEMS_NAMED,
            scan_bytes_per_character: DEFAULT_SCAN_BYTES_PER_CHARACTER,
            other_agent_tasks_named: DEFAULT_OTHER_AGENT_TASKS_NAMED,
            news_tasks_shown: DEFAULT_NEWS_TASKS_SHOWN,
            news_headlines_shown: DEFAULT_NEWS_HEADLINES_SHOWN,
            news_at_start_covers: DEFAULT_NEWS_AT_START_COVERS,
            news_after_pause: DEFAULT_NEWS_AFTER_PAUSE,
            news_tasks_read: DEFAULT_NEWS_TASKS_READ,
            request_reminder: DEFAULT_REQUEST_REMINDER,
            task_timers: TaskTimers::default(),
            upload_store_lifetime: DEFAULT_UPLOAD_STORE_LIFETIME,
        }
    }
}

impl TimersConfig {
    /// Checks Core's timers through the `timers` group and sets them in `settings`.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let defaults = TaskTimers::default();
        let [claim_lease, quiet, quiet_early, request_reminder, lapse] = [
            ("claim_lease", &self.claim_lease, defaults.claim_lease),
            ("quiet", &self.quiet, defaults.quiet),
            ("quiet_early", &self.quiet_early, defaults.quiet_early),
            (
                "request_reminder",
                &self.request_reminder,
                DEFAULT_REQUEST_REMINDER,
            ),
            ("lapse", &self.lapse, defaults.lapse),
        ]
        .map(|(key, written, default)| {
            group
                .duration(key, written.as_ref(), default, TIMER_RANGE)
                .value
        });
        settings.request_reminder = request_reminder;
        settings.task_timers = TaskTimers {
            claim_lease,
            lapse,
            quiet,
            quiet_early,
        };
    }
}

// Readers of the saved time only ask about 24 h of silence, which an hour stays far inside.
const AGENT_ACTIVITY_SAVED_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3600);
const TIMER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3650 * 86_400);
const DEFAULT_AGENT_ACTIVITY_SAVED_EVERY: Duration = Duration::from_secs(60);
const DEFAULT_CHECK_FINDINGS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
const DEFAULT_EXPORT_RECORD_KEPT: Duration = Duration::from_secs(30 * 86_400);
const DEFAULT_EXPORTS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
// A build holds about 25 MiB, so more would crowd out the rest of the server.
const EXPORTS_AT_ONCE_MAX: usize = 16;
const DEFAULT_FILE_PURGE_STEP_ROWS: NonZeroU32 = NonZeroU32::MIN.saturating_add(249);
const DEFAULT_KEPT_SLUGS_MAX: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
const DEFAULT_PURGE_BATCH_ROWS: NonZeroU32 = NonZeroU32::MIN.saturating_add(999);
// `PurgeFunction::purge` removes at most 1,000 rows per transaction.
const PURGE_BATCH_ROWS_MAX: u32 = 1_000;
const DEFAULT_SUBTASKS_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const DEFAULT_PASSAGE_LINES_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const PASSAGE_LINES_NAMED_MAX: usize = 100;
pub(crate) const DEFAULT_REMOVED_ITEMS_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const REMOVED_ITEMS_NAMED_MAX: usize = 100;
pub(crate) const DEFAULT_SCAN_BYTES_PER_CHARACTER: NonZeroUsize =
    NonZeroUsize::MIN.saturating_add(5);
// UTF-8 uses at most 4 bytes per character; 32 leaves room for hidden text removed on scan.
const SCAN_BYTES_PER_CHARACTER_RANGE: RangeInclusive<usize> = 4..=32;
const DEFAULT_OTHER_AGENT_TASKS_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(4);
const OTHER_AGENT_TASKS_NAMED_MAX: usize = 100;
const DEFAULT_NEWS_TASKS_SHOWN: NonZeroUsize = NonZeroUsize::MIN.saturating_add(4);
const NEWS_TASKS_SHOWN_MAX: usize = 5;
const DEFAULT_NEWS_HEADLINES_SHOWN: NonZeroUsize = NonZeroUsize::MIN.saturating_add(2);
const NEWS_HEADLINES_SHOWN_MAX: usize = 10;
const DEFAULT_NEWS_AT_START_COVERS: Duration = Duration::from_secs(3 * 86_400);
const NEWS_AT_START_COVERS_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(3600)..=Duration::from_secs(30 * 86_400);
const DEFAULT_NEWS_AFTER_PAUSE: Duration = Duration::from_secs(600);
const NEWS_AFTER_PAUSE_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(24 * 3600);
const DEFAULT_NEWS_TASKS_READ: NonZeroUsize = NonZeroUsize::MIN.saturating_add(199);
const NEWS_TASKS_READ_RANGE: RangeInclusive<usize> = 10..=1_000;
const DEFAULT_REQUEST_REMINDER: Duration = Duration::from_secs(4 * 3600);
// A multipart write must finish before the one-day lifecycle and local orphan cleanup.
const UPLOAD_STORE_LIFETIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(24 * 3600);
// The address sends bytes without a token, so it lasts a short time.
const DEFAULT_UPLOAD_STORE_LIFETIME: Duration = Duration::from_secs(3600);
