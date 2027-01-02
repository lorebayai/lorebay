# Agents

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `agents.writes_per_minute` | `60` | `1` to `10000` | Writes one agent can make in a minute before waiting. |
| `agents.sign_ins_per_person` | `25` | `1` to `1000` | Live agent sign-ins allowed per person in an organization. |
| `agents.disconnect_unused_after` | `90d` | `2s` to `3650d` | Unused agent sign-ins disconnect after this long. |
| `agents.advanced.flag_unused_after` | `45d` | `1s` to `3650d`, below `agents.disconnect_unused_after` | Age at which an unused agent sign-in is flagged (unset: half of `agents.disconnect_unused_after`). |
| `agents.advanced.sign_in_starts_per_hour` | `20` | `1` to `1000` | New agent sign-in starts per person per fixed hour. |
| `agents.advanced.chats_per_sign_in` | `128` | `8` to `10000` | Chats an agent sign-in keeps open per connection. |
| `agents.advanced.ended_shown_for` | `30d` | `1s` to `history.advanced.ended_sign_ins` | How long an ended agent sign-in remains listed with its reason (unset: `history.advanced.ended_sign_ins`). |
| `agents.advanced.unused_app_after` | `7d` | `1s` to `3650d` | How long an OAuth app that never completed a sign-in stays registered. |
| `agents.advanced.use_saved_every` | `1m` | `1s` to `3650d` | Minimum interval between saves of an agent sign-in's last-used timestamp (capped at half the unused limits). |
| `agents.advanced.start_tasks_considered` | `200` | `10` to `1000` | Candidate tasks inspected when building a session-start list. |
| `agents.advanced.waiting_considered` | `100` | `10` to `1000` | Waiting requests inspected when building an agent's list. |
| `agents.advanced.checkpoint_preview` | `20000` | `2000` to `100000` | Checkpoint characters included when an agent reads a task with its outline. |
| `agents.advanced.finished_tasks_shown` | `3` | `1` to `100` | Recent finished tasks returned per agent row. |
| `agents.advanced.feed.cards` | `25` | `1` to `100` | Feed cards returned per `list_feed` MCP call. |
| `agents.advanced.feed.changes` | `5` | `1` to `50` | Newest changes kept per card before merging in `list_feed`. |
| `agents.advanced.feed.text` | `200` | `50` to `2000` | Characters kept per change text before ellipsis truncation in `list_feed`. |
| `agents.advanced.hook.reminder_every` | `30m` | `1m` to `24h` | Time between plugin stop reminders, delivered through discovery. |
| `agents.advanced.hook.pause_after_failure` | `60s` | `1s` to `1h` | Pause after a failed plugin call before trying again, delivered through discovery. |
| `agents.advanced.hook.refresh_every` | `1h` | `1m` to `24h` | Time between plugin discovery refreshes, delivered through discovery. |
