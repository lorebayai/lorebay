# Tasks and requests

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `tasks.claim_lease` | `30m` | `1s` to `tasks.lapse` | How long a task claim lasts without renewal (unset: smaller of `30m` and `tasks.lapse`; the plugin renews every sixth of `claim_lease`, every `5m` by default). |
| `tasks.lapse` | `24h` | `1s` to `3650d` | How long an unrenewed claim stays with its agent before lapsing. |
| `tasks.quiet` | `4h` | `1s` to `tasks.lapse` | Time without a write before a task shows as quiet (unset: smaller of `4h` and `tasks.lapse`). |
| `tasks.done_shown_for` | `7d` | `1s` to `3650d` | How long Done tasks stay in the Done column. |
| `requests.remind_after` | `4h` | `1s` to `3650d` | Soonest reminder sent for an open request. |
| `requests.undo` | `10s` | `1s` to `60s` | Window during which a held decision can be undone. |
| `tasks.advanced.suggestions_per_hour` | `30` | `1` to `1000` | Suggestions one author may send in an hour across a space's tasks and goals. |
| `tasks.advanced.quiet_early` | `30m` | `1s` to `tasks.quiet` | Usual gap assumed before enough samples exist (unset: smaller of `30m` and `tasks.quiet`). |
| `tasks.advanced.quiet_factor` | `2` | `1` to `20` | Multiplier of an agent's usual gap before a task becomes quiet. |
| `tasks.advanced.quiet_samples` | `5` | `1` to `100` | Recorded gaps needed before using an agent's own usual gap. |
| `tasks.advanced.stalled_after` | `24h` | `1h` to `30d` | Delay before a task is marked not started, an agent silent or a goal unpursued. |
| `tasks.advanced.goals_done_shown_for` | `30d` | `1d` to `365d` | How long reached or dropped goals remain listed. |
| `tasks.advanced.goal_items_shown` | `20` | `1` to `100` | Done tasks and open questions included in one goal read. |
| `tasks.advanced.goal_spend_margin` | `10` | `0` to `100` | Allowed budget lead ahead of elapsed time in percentage points. |
| `tasks.advanced.goal_late_share` | `75` | `1` to `100` | Percentage of the deadline span after which a check must pass. |
| `tasks.advanced.goal_failures_in_row` | `3` | `1` to `20` | Consecutive failed tasks that trigger a goal health check. |
| `tasks.advanced.goal_question_wait` | `4h` | `1m` to `30d` | Minimum question wait before a goal is marked At risk. |
| `tasks.advanced.goal_silent_after` | `3d` | `1h` to `30d` | Pursuer silence duration before a goal is marked At risk. |
| `tasks.advanced.goal_spend_fresh_for` | `2d` | `1h` to `30d` | Spend freshness and Working task age threshold for goal coverage. |
| `tasks.advanced.start_goals_offered` | `5` | `1` to `50` | Active goals offered when starting a task without naming a goal. |
| `tasks.advanced.links_per_task` | `100` | `1` to `1000` | Maximum blockers, linked Knowledge entries and blocked tasks shown per task read. |
| `tasks.advanced.goal_plan_items` | `200` | `1` to `200` | Maximum items allowed in one goal plan revision. |
| `tasks.advanced.goal_plan_milestones` | `50` | `1` to `50` | Maximum milestones allowed in one goal plan revision. |
| `tasks.advanced.outline_changes` | `500` | `10` to `5000` | Outline changes retained before a reader restarts from scratch. |
| `requests.advanced.typical_wait.history` | `90d` | `1d` to `365d` | How far back resolved requests are sampled to compute typical waits. |
| `requests.advanced.typical_wait.until_known` | `2h` | `1m` to `7d` | Typical wait assumed for a request kind before enough samples exist. |
| `requests.advanced.typical_wait.samples` | `10` | `1` to `1000` | Resolved requests required before a kind's typical wait is computed. |
| `requests.advanced.reminder_factor` | `2` | `1` to `20` | Multiplier of typical waits before reminding on an open request. |
| `requests.advanced.answered_shown_for` | `90d` | `1d` to `3650d` | How far back answered requests are listed. |
| `requests.advanced.answered_shown` | `5` | `1` to `100` | Answered requests returned when no requests are waiting. |
| `requests.advanced.gate_approvals_shown` | `10` | `1` to `100` | Approved asks shown under each goal gate on `get_goal`. |
| `requests.advanced.collapse_after` | `5` | `1` to `100` | Open request count past which an agent receives only the count. |
