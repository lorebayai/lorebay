use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `tasks` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TasksConfig {
    /// How long a claim lasts unrenewed, `1s` to `lapse`; the smaller of `30m` and `lapse` by default.
    pub claim_lease: Option<DurationText>,
    /// How long a lapsed claim stays with its agent, `1s` to `3650d`; `24h` by default.
    pub lapse: Option<DurationText>,
    /// The least time without a write before a task is quiet, `1s` to `lapse`; the smaller of `4h` and `lapse` by default.
    pub quiet: Option<DurationText>,
    /// How long a Done task stays in Done, `1s` to `3650d`; `7d` by default.
    pub done_shown_for: Option<DurationText>,
    pub advanced: AdvancedTasksConfig,
}

/// The `tasks.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedTasksConfig {
    /// Suggestions one author may send in an hour: 1 to 1,000, 30 by default.
    pub suggestions_per_hour: Option<i64>,
    /// An agent's usual gap while too few are recorded, `1s` to `quiet`; the smaller of `30m` and `quiet` by default.
    pub quiet_early: Option<DurationText>,
    /// The usual gaps a task goes without a write before it is quiet: 1 to 20, 2 by default.
    pub quiet_factor: Option<i64>,
    /// The recorded gaps an agent's usual gap needs: 1 to 100, 5 by default.
    pub quiet_samples: Option<i64>,
    /// How long until a task is not started, an agent silent or a goal unpursued, `1h` to `30d`; `24h` by default.
    pub stalled_after: Option<DurationText>,
    /// How long an achieved or dropped goal stays listed, `1d` to `365d`; `30d` by default.
    pub goals_done_shown_for: Option<DurationText>,
    /// The Done tasks, and the open questions, one goal read gives: 1 to 100, 20 by default.
    pub goal_items_shown: Option<i64>,
    /// Budget share allowed ahead of time, in percentage points, 0 to 100; 10 by default.
    pub goal_spend_margin: Option<i64>,
    /// Share of the deadline span before a check must pass, 1 to 100; 75 by default.
    pub goal_late_share: Option<i64>,
    /// Failed tasks in a row serving a check, 1 to 20; 3 by default.
    pub goal_failures_in_row: Option<i64>,
    /// Minimum question wait before At risk, `1m` to `30d`; `4h` by default.
    pub goal_question_wait: Option<DurationText>,
    /// Pursuer silence before At risk, `1h` to `30d`; `3d` by default.
    pub goal_silent_after: Option<DurationText>,
    /// Spend freshness and Working task age for coverage, `1h` to `30d`; `2d` by default.
    pub goal_spend_fresh_for: Option<DurationText>,
    /// The active goals a start without a goal offers to file under: 1 to 50, 5 by default.
    pub start_goals_offered: Option<i64>,
    /// The tasks a plan is blocked by, the entries it links, and the tasks a read says it blocks: 1 to 1,000, 100 by default.
    pub links_per_task: Option<i64>,
    /// The items one plan revision of a goal takes: 1 to 200, 200 by default.
    pub goal_plan_items: Option<i64>,
    /// The milestones one plan revision of a goal takes: 1 to 50, 50 by default.
    pub goal_plan_milestones: Option<i64>,
    /// The changes a task's outline follows before its reader starts again: 10 to 5,000, 500 by default.
    pub outline_changes: Option<i64>,
}

/// How long tasks and goals wait and how many are shown, checked.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskSettings {
    #[builder(default = 30_u32)]
    pub suggestions_per_hour: u32,
    #[builder(default = Duration::from_secs(1800))]
    pub claim_lease: Duration,
    #[builder(default = Duration::from_secs(86_400))]
    pub lapse: Duration,
    #[builder(default = Duration::from_secs(14_400))]
    pub quiet: Duration,
    #[builder(default = Duration::from_secs(7 * 86_400))]
    pub done_shown_for: Duration,
    #[builder(default = Duration::from_secs(1800))]
    pub quiet_early: Duration,
    #[builder(default = 2_u32)]
    pub quiet_factor: u32,
    #[builder(default = 5_u32)]
    pub quiet_samples: u32,
    #[builder(default = Duration::from_secs(86_400))]
    pub stalled_after: Duration,
    #[builder(default = Duration::from_secs(30 * 86_400))]
    pub goals_done_shown_for: Duration,
    #[builder(default = 20_u64)]
    pub goal_items_shown: u64,
    #[builder(default = 10_u32)]
    pub goal_spend_margin: u32,
    #[builder(default = 75_u32)]
    pub goal_late_share: u32,
    #[builder(default = 3_usize)]
    pub goal_failures_in_row: usize,
    #[builder(default = Duration::from_secs(4 * 3600))]
    pub goal_question_wait: Duration,
    #[builder(default = Duration::from_secs(3 * 86_400))]
    pub goal_silent_after: Duration,
    #[builder(default = Duration::from_secs(2 * 86_400))]
    pub goal_spend_fresh_for: Duration,
    #[builder(default = 5_u64)]
    pub start_goals_offered: u64,
    #[builder(default = 100_usize)]
    pub links_per_task: usize,
    #[builder(default = 200_usize)]
    pub goal_plan_items: usize,
    #[builder(default = 50_usize)]
    pub goal_plan_milestones: usize,
    #[builder(default = 500_u64)]
    pub outline_changes: u64,
}

impl Default for TaskSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl TasksConfig {
    /// Checks the `tasks` section through `group` and builds the numbers.
    pub fn check(&self, group: &mut Group<'_>) -> TaskSettings {
        let mut settings = TaskSettings::default();
        let quiet = self.check_waits(group, &mut settings);
        let mut advanced = group.group("advanced");
        self.advanced
            .check_times(&mut advanced, &quiet, &mut settings);
        self.advanced.check_counts(&mut advanced, &mut settings);
        self.advanced.check_health(&mut advanced, &mut settings);
        settings
    }

    /// Returns the checked `quiet`, which `advanced.quiet_early` follows.
    fn check_waits(&self, group: &mut Group<'_>, settings: &mut TaskSettings) -> Checked<Duration> {
        let lapse = group.duration("lapse", self.lapse.as_ref(), settings.lapse, DURATION_RANGE);
        let lease = group.duration(
            "claim_lease",
            self.claim_lease.as_ref(),
            settings.claim_lease.min(lapse.value),
            DURATION_RANGE,
        );
        let quiet = group.duration(
            "quiet",
            self.quiet.as_ref(),
            settings.quiet.min(lapse.value),
            DURATION_RANGE,
        );
        group.at_most(&lease, &lapse);
        group.at_most(&quiet, &lapse);
        let done = group.duration(
            "done_shown_for",
            self.done_shown_for.as_ref(),
            settings.done_shown_for,
            DURATION_RANGE,
        );
        settings.lapse = lapse.value;
        settings.claim_lease = lease.value;
        settings.quiet = quiet.value;
        settings.done_shown_for = done.value;
        quiet
    }
}

impl AdvancedTasksConfig {
    fn check_times(
        &self,
        group: &mut Group<'_>,
        quiet: &Checked<Duration>,
        settings: &mut TaskSettings,
    ) {
        let early = group.duration(
            "quiet_early",
            self.quiet_early.as_ref(),
            settings.quiet_early.min(quiet.value),
            DURATION_RANGE,
        );
        group.at_most(&early, quiet);
        settings.quiet_early = early.value;
        settings.stalled_after = group
            .duration(
                "stalled_after",
                self.stalled_after.as_ref(),
                settings.stalled_after,
                STALLED_AFTER_RANGE,
            )
            .value;
        settings.goals_done_shown_for = group
            .duration(
                "goals_done_shown_for",
                self.goals_done_shown_for.as_ref(),
                settings.goals_done_shown_for,
                GOALS_DONE_SHOWN_FOR_RANGE,
            )
            .value;
    }

    fn check_counts(&self, group: &mut Group<'_>, settings: &mut TaskSettings) {
        settings.quiet_factor = group
            .count(
                "quiet_factor",
                self.quiet_factor,
                settings.quiet_factor,
                QUIET_FACTOR_RANGE,
            )
            .value;
        settings.quiet_samples = group
            .count(
                "quiet_samples",
                self.quiet_samples,
                settings.quiet_samples,
                QUIET_SAMPLES_RANGE,
            )
            .value;
        settings.goal_items_shown = group
            .count(
                "goal_items_shown",
                self.goal_items_shown,
                settings.goal_items_shown,
                GOAL_ITEMS_SHOWN_RANGE,
            )
            .value;
        settings.start_goals_offered = group
            .count(
                "start_goals_offered",
                self.start_goals_offered,
                settings.start_goals_offered,
                START_GOALS_OFFERED_RANGE,
            )
            .value;
        settings.links_per_task = group
            .count(
                "links_per_task",
                self.links_per_task,
                settings.links_per_task,
                LINKS_PER_TASK_RANGE,
            )
            .value;
        settings.outline_changes = group
            .count(
                "outline_changes",
                self.outline_changes,
                settings.outline_changes,
                OUTLINE_CHANGES_RANGE,
            )
            .value;
        settings.suggestions_per_hour = group
            .count(
                "suggestions_per_hour",
                self.suggestions_per_hour,
                settings.suggestions_per_hour,
                1..=1_000,
            )
            .value;
        self.check_plan_counts(group, settings);
    }

    fn check_health(&self, group: &mut Group<'_>, settings: &mut TaskSettings) {
        settings.goal_spend_margin = group
            .count(
                "goal_spend_margin",
                self.goal_spend_margin,
                settings.goal_spend_margin,
                0..=100,
            )
            .value;
        settings.goal_late_share = group
            .count(
                "goal_late_share",
                self.goal_late_share,
                settings.goal_late_share,
                1..=100,
            )
            .value;
        settings.goal_failures_in_row = group
            .count(
                "goal_failures_in_row",
                self.goal_failures_in_row,
                settings.goal_failures_in_row,
                1..=20,
            )
            .value;
        settings.goal_question_wait = group
            .duration(
                "goal_question_wait",
                self.goal_question_wait.as_ref(),
                settings.goal_question_wait,
                Duration::from_secs(60)..=Duration::from_secs(30 * 86_400),
            )
            .value;
        settings.goal_silent_after = group
            .duration(
                "goal_silent_after",
                self.goal_silent_after.as_ref(),
                settings.goal_silent_after,
                STALLED_AFTER_RANGE,
            )
            .value;
        settings.goal_spend_fresh_for = group
            .duration(
                "goal_spend_fresh_for",
                self.goal_spend_fresh_for.as_ref(),
                settings.goal_spend_fresh_for,
                STALLED_AFTER_RANGE,
            )
            .value;
    }

    fn check_plan_counts(&self, group: &mut Group<'_>, settings: &mut TaskSettings) {
        settings.goal_plan_items = group
            .count(
                "goal_plan_items",
                self.goal_plan_items,
                settings.goal_plan_items,
                GOAL_PLAN_ITEMS_RANGE,
            )
            .value;
        settings.goal_plan_milestones = group
            .count(
                "goal_plan_milestones",
                self.goal_plan_milestones,
                settings.goal_plan_milestones,
                GOAL_PLAN_MILESTONES_RANGE,
            )
            .value;
    }
}

const STALLED_AFTER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(3600)..=Duration::from_secs(30 * 86_400);
const GOALS_DONE_SHOWN_FOR_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(86_400)..=Duration::from_secs(365 * 86_400);
const QUIET_FACTOR_RANGE: RangeInclusive<u32> = 1..=20;
const QUIET_SAMPLES_RANGE: RangeInclusive<u32> = 1..=100;
const GOAL_ITEMS_SHOWN_RANGE: RangeInclusive<u64> = 1..=100;
const START_GOALS_OFFERED_RANGE: RangeInclusive<u64> = 1..=50;
const LINKS_PER_TASK_RANGE: RangeInclusive<usize> = 1..=1_000;
const OUTLINE_CHANGES_RANGE: RangeInclusive<u64> = 10..=5_000;
const GOAL_PLAN_ITEMS_RANGE: RangeInclusive<usize> = 1..=200;
const GOAL_PLAN_MILESTONES_RANGE: RangeInclusive<usize> = 1..=50;
