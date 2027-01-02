use std::num::NonZeroU32;
use std::ops::RangeInclusive;

use lorebay_config::{COUNT_RANGE, Group};
use typed_builder::TypedBuilder;

/// The `agents` keys Core reads, as written.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AgentsConfig {
    /// The writes one agent makes in a minute before it must wait, 1 to 10,000; 60 by default.
    pub writes_per_minute: Option<i64>,
    /// The tasks a session start picks its list from, 10 to 1,000; 200 by default.
    pub start_tasks_considered: Option<i64>,
    /// The waiting requests an agent's list picks from, 10 to 1,000; 100 by default.
    pub waiting_considered: Option<i64>,
    /// The characters of checkpoints a task read with its outline gives an agent, 2,000 to 100,000; 20,000 by default.
    pub checkpoint_preview: Option<i64>,
    /// Recent finished tasks returned per agent row, 1 to 100; 3 by default.
    pub finished_tasks_shown: Option<i64>,
}

/// How fast agents may write and how much they are shown, checked.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AgentSettings {
    pub writes_per_minute: NonZeroU32,
    pub start_tasks_considered: u64,
    pub waiting_considered: u64,
    pub checkpoint_preview: usize,
    pub finished_tasks_shown: NonZeroU32,
}

impl AgentsConfig {
    /// Checks them through the `agents` group and builds the numbers.
    pub fn check(&self, group: &mut Group<'_>) -> AgentSettings {
        let defaults = AgentSettings::default();
        let writes = group.count(
            "writes_per_minute",
            self.writes_per_minute,
            defaults.writes_per_minute.get(),
            COUNT_RANGE,
        );
        let mut advanced = group.group("advanced");
        let start_tasks = advanced.count(
            "start_tasks_considered",
            self.start_tasks_considered,
            defaults.start_tasks_considered,
            CONSIDERED_RANGE,
        );
        let waiting = advanced.count(
            "waiting_considered",
            self.waiting_considered,
            defaults.waiting_considered,
            CONSIDERED_RANGE,
        );
        let preview = advanced.count(
            "checkpoint_preview",
            self.checkpoint_preview,
            defaults.checkpoint_preview,
            CHECKPOINT_PREVIEW_RANGE,
        );
        let finished = advanced.count(
            "finished_tasks_shown",
            self.finished_tasks_shown,
            defaults.finished_tasks_shown.get(),
            FINISHED_TASKS_SHOWN_RANGE,
        );
        AgentSettings {
            writes_per_minute: NonZeroU32::new(writes.value).unwrap_or(defaults.writes_per_minute),
            start_tasks_considered: start_tasks.value,
            waiting_considered: waiting.value,
            checkpoint_preview: preview.value,
            finished_tasks_shown: NonZeroU32::new(finished.value)
                .unwrap_or(defaults.finished_tasks_shown),
        }
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            writes_per_minute: DEFAULT_WRITES_PER_MINUTE,
            start_tasks_considered: 200,
            waiting_considered: 100,
            checkpoint_preview: 20_000,
            finished_tasks_shown: DEFAULT_FINISHED_TASKS_SHOWN,
        }
    }
}

const DEFAULT_WRITES_PER_MINUTE: NonZeroU32 = NonZeroU32::MIN.saturating_add(59);
const DEFAULT_FINISHED_TASKS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(2);
const CONSIDERED_RANGE: RangeInclusive<u64> = 10..=1_000;
const CHECKPOINT_PREVIEW_RANGE: RangeInclusive<usize> = 2_000..=100_000;
const FINISHED_TASKS_SHOWN_RANGE: RangeInclusive<u32> = 1..=100;
