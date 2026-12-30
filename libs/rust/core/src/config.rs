use std::num::{NonZeroU32, NonZeroUsize};
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DURATION_RANGE, DurationText, Group};
use lorebay_database::DEFAULT_WRITE_TIME;
use lorebay_http::{DEFAULT_QUICK_REQUEST_TIMEOUT, DEFAULT_WRITE_REPLAY, PageSizes};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::MOMENT_HOLD;
use crate::domain::PERSON_SUBTASKS_MAX;

pub use agents::*;
pub use capacity::*;
pub use files::*;
pub use history::*;
pub use requests::*;
pub use spaces::*;
pub use tasks::*;
pub use texts::*;

mod agents;
mod capacity;
mod files;
mod history;
mod requests;
mod spaces;
mod tasks;
mod texts;

/// The server config's `core` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    /// Least time between saves of an agent's last call, `1s` to `1h`; `1m` by default,
    /// and never used above half of `tasks.advanced.stalled_after`.
    #[builder(default = None)]
    pub agent_activity_saved_every: Option<DurationText>,
    /// The finding entries a goal check shows, a run of failures counting as one; positive, 20 by default.
    #[builder(default = None)]
    pub check_findings_shown: Option<u32>,
    /// How long an export's record outlasts its file and contents index, `1s` to `3650d`; `30d` by default.
    #[builder(default = None)]
    pub export_record_kept: Option<DurationText>,
    /// The characters of an entry's text a Knowledge search shows around a match: 40 to 1,000, 160 by default.
    #[builder(default = None)]
    pub knowledge_snippet_characters: Option<usize>,
    /// Share of searched entries above which a word is too common to match alone: 1 to 100, 50 by default; 100 turns it off.
    #[builder(default = None)]
    pub knowledge_common_word_percent: Option<usize>,
    /// Fewest readable entries searched before any word counts as too common: positive, 10 by default.
    #[builder(default = None)]
    pub knowledge_common_word_entries: Option<usize>,
    /// Days without a person or agent read before a Knowledge entry is flagged Unused: 1 to 3,650, 90 by default.
    #[builder(default = None)]
    pub knowledge_unused_days: Option<u32>,
    /// Days of agent reads counted for Knowledge ranking and display: 1 to 365, 14 by default.
    #[builder(default = None)]
    pub knowledge_agent_reads_days: Option<u32>,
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
    pub lapse_batch: u64,
    pub export_batch: u64,
    pub export_index_batch: usize,
    pub events_batch: u64,
    pub feed_batch: u64,
    pub preview_backfill_batch: u64,
    pub preview_tries: i16,
    pub write_tries: u32,
    pub new_name_tries: u64,
    pub short_link_tries: usize,
    pub texts: TextSettings,
    pub paces: Paces,
    pub event_tries: u32,
    /// From `agents`: `AgentsConfig::check` sets it.
    pub agents: AgentSettings,
    pub agent_activity_saved_every: Duration,
    pub check_findings_shown: NonZeroU32,
    pub export_record_kept: Duration,
    pub knowledge_snippet_characters: NonZeroUsize,
    pub knowledge_common_word_percent: NonZeroUsize,
    pub knowledge_common_word_entries: NonZeroUsize,
    pub knowledge_unused_days: NonZeroU32,
    pub knowledge_agent_reads_days: NonZeroU32,
    /// From `capacity`, as are `previews_at_once`, `searches_at_once`, `pages` and `filter_ids`.
    pub exports_at_once: NonZeroUsize,
    pub previews_at_once: NonZeroUsize,
    pub searches_at_once: NonZeroUsize,
    pub pages: PageSizes,
    pub filter_ids: usize,
    /// From `files`: `FilesConfig::check` sets it.
    pub files: FileSettings,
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
    /// From `requests`: `RequestsConfig::check` sets it.
    pub requests: RequestSettings,
    /// From `spaces`: `SpacesConfig::check` sets it.
    pub spaces: SpaceLimits,
    /// From `tasks`: `TasksConfig::check` sets it.
    pub tasks: TaskSettings,
    /// From `history.changes`: `HistoryConfig::check` sets it and `catch_up`.
    pub changes_kept: Duration,
    pub catch_up: Duration,
    /// From `history.audit_log`, which `lorebay-audit` checks: how long held moment facts are
    /// kept after their moment. The server sets it.
    pub audit_kept: Duration,
    /// From `history.advanced.write_replay`, which HTTP checks. The server sets it.
    pub write_replay: Duration,
    /// From `live.advanced.viewers_asked`, which `lorebay-live` checks. The server sets it.
    pub viewers_asked: usize,
    /// From `capacity`: the time a write's work may take. The server sets it.
    pub write_time: Duration,
    /// From `capacity`: the time for a short call. The server sets it.
    pub quick_request_timeout: Duration,
    /// From `capacity.request_timeout`: how long an Office report waits. The server sets it.
    pub report_wait: Duration,
}

impl Config {
    /// Checks core settings through `group` and builds the numbers, with the default task and request settings.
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
        let export_record_kept = group.duration(
            "export_record_kept",
            self.export_record_kept.as_ref(),
            defaults.export_record_kept,
            DURATION_RANGE,
        );
        let (subtasks, passage_lines, named) = self.check_named_limits(group, &defaults);
        let mut settings = Settings {
            agent_activity_saved_every: every.value,
            check_findings_shown: NonZeroU32::new(findings.value)
                .unwrap_or(defaults.check_findings_shown),
            export_record_kept: export_record_kept.value,
            subtasks_named: subtasks,
            passage_lines_named: passage_lines,
            other_agent_tasks_named: named,
            ..defaults
        };
        self.check_news(group, &mut settings);
        self.check_text_safety(group, &mut settings);
        self.check_snippet(group, &mut settings);
        self.check_common_words(group, &mut settings);
        self.check_knowledge_reads(group, &mut settings);
        settings
    }

    fn check_knowledge_reads(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let unused = &mut settings.knowledge_unused_days;
        let checked_unused = group.count(
            "knowledge_unused_days",
            self.knowledge_unused_days.map(|days| days as usize),
            unused.get() as usize,
            KNOWLEDGE_UNUSED_DAYS_RANGE,
        );
        if let Ok(days) = u32::try_from(checked_unused.value) {
            *unused = NonZeroU32::new(days).unwrap_or(*unused);
        }
        let reads = &mut settings.knowledge_agent_reads_days;
        let checked_reads = group.count(
            "knowledge_agent_reads_days",
            self.knowledge_agent_reads_days.map(|days| days as usize),
            reads.get() as usize,
            KNOWLEDGE_AGENT_READS_DAYS_RANGE,
        );
        if let Ok(days) = u32::try_from(checked_reads.value) {
            *reads = NonZeroU32::new(days).unwrap_or(*reads);
        }
    }

    fn check_snippet(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let value = &mut settings.knowledge_snippet_characters;
        let checked = group.count(
            "knowledge_snippet_characters",
            self.knowledge_snippet_characters,
            value.get(),
            KNOWLEDGE_SNIPPET_CHARACTERS_RANGE,
        );
        *value = NonZeroUsize::new(checked.value).unwrap_or(*value);
    }

    fn check_common_words(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let percent = &mut settings.knowledge_common_word_percent;
        let checked_percent = group.count(
            "knowledge_common_word_percent",
            self.knowledge_common_word_percent,
            percent.get(),
            KNOWLEDGE_COMMON_WORD_PERCENT_RANGE,
        );
        *percent = NonZeroUsize::new(checked_percent.value).unwrap_or(*percent);
        let entries = &mut settings.knowledge_common_word_entries;
        let checked_entries = group.count(
            "knowledge_common_word_entries",
            self.knowledge_common_word_entries,
            entries.get(),
            1..,
        );
        *entries = NonZeroUsize::new(checked_entries.value).unwrap_or(*entries);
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

    fn check_named_limits(
        &self,
        group: &mut Group<'_>,
        defaults: &Settings,
    ) -> (NonZeroUsize, NonZeroUsize, NonZeroUsize) {
        let subtasks = group.count(
            "subtasks_named",
            self.subtasks_named,
            defaults.subtasks_named.get(),
            1..=PERSON_SUBTASKS_MAX,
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lapse_batch: 32,
            export_batch: 100,
            export_index_batch: 200,
            events_batch: 100,
            feed_batch: 128,
            preview_backfill_batch: 100,
            preview_tries: 3,
            write_tries: 3,
            new_name_tries: 32,
            short_link_tries: 4,
            texts: TextSettings::default(),
            paces: Paces::default(),
            event_tries: 3,
            agents: AgentSettings::default(),
            agent_activity_saved_every: DEFAULT_AGENT_ACTIVITY_SAVED_EVERY,
            check_findings_shown: DEFAULT_CHECK_FINDINGS_SHOWN,
            export_record_kept: DEFAULT_EXPORT_RECORD_KEPT,
            knowledge_snippet_characters: DEFAULT_KNOWLEDGE_SNIPPET_CHARACTERS,
            knowledge_common_word_percent: DEFAULT_KNOWLEDGE_COMMON_WORD_PERCENT,
            knowledge_common_word_entries: DEFAULT_KNOWLEDGE_COMMON_WORD_ENTRIES,
            knowledge_unused_days: DEFAULT_KNOWLEDGE_UNUSED_DAYS,
            knowledge_agent_reads_days: DEFAULT_KNOWLEDGE_AGENT_READS_DAYS,
            exports_at_once: DEFAULT_EXPORTS_AT_ONCE,
            previews_at_once: DEFAULT_PREVIEWS_AT_ONCE,
            searches_at_once: DEFAULT_SEARCHES_AT_ONCE,
            pages: PageSizes::default(),
            filter_ids: DEFAULT_FILTER_IDS,
            files: FileSettings::default(),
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
            requests: RequestSettings::default(),
            spaces: SpaceLimits::default(),
            tasks: TaskSettings::default(),
            changes_kept: DEFAULT_CHANGES_KEPT,
            catch_up: DEFAULT_CATCH_UP,
            audit_kept: MOMENT_HOLD,
            write_replay: DEFAULT_WRITE_REPLAY,
            viewers_asked: DEFAULT_VIEWERS_ASKED,
            write_time: DEFAULT_WRITE_TIME,
            quick_request_timeout: DEFAULT_QUICK_REQUEST_TIMEOUT,
            report_wait: DEFAULT_REPORT_WAIT,
        }
    }
}

const DEFAULT_REPORT_WAIT: Duration = Duration::from_secs(25);

const DEFAULT_CHANGES_KEPT: Duration = Duration::from_secs(90 * 86_400);
const DEFAULT_CATCH_UP: Duration = Duration::from_secs(14 * 86_400);
const DEFAULT_VIEWERS_ASKED: usize = 20;
const AGENT_ACTIVITY_SAVED_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3600);
const DEFAULT_AGENT_ACTIVITY_SAVED_EVERY: Duration = Duration::from_secs(60);
const DEFAULT_CHECK_FINDINGS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
const DEFAULT_EXPORT_RECORD_KEPT: Duration = Duration::from_secs(30 * 86_400);
const DEFAULT_SUBTASKS_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const DEFAULT_PASSAGE_LINES_NAMED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const PASSAGE_LINES_NAMED_MAX: usize = 100;
const DEFAULT_KNOWLEDGE_SNIPPET_CHARACTERS: NonZeroUsize = NonZeroUsize::MIN.saturating_add(159);
const KNOWLEDGE_SNIPPET_CHARACTERS_RANGE: RangeInclusive<usize> = 40..=1_000;
const DEFAULT_KNOWLEDGE_COMMON_WORD_PERCENT: NonZeroUsize = NonZeroUsize::MIN.saturating_add(49);
const KNOWLEDGE_COMMON_WORD_PERCENT_RANGE: RangeInclusive<usize> = 1..=100;
const DEFAULT_KNOWLEDGE_COMMON_WORD_ENTRIES: NonZeroUsize = NonZeroUsize::MIN.saturating_add(9);
const DEFAULT_KNOWLEDGE_UNUSED_DAYS: NonZeroU32 = NonZeroU32::MIN.saturating_add(89);
const KNOWLEDGE_UNUSED_DAYS_RANGE: RangeInclusive<usize> = 1..=3_650;
const DEFAULT_KNOWLEDGE_AGENT_READS_DAYS: NonZeroU32 = NonZeroU32::MIN.saturating_add(13);
const KNOWLEDGE_AGENT_READS_DAYS_RANGE: RangeInclusive<usize> = 1..=365;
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
