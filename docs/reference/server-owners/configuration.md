# All settings

**Applies to:** Self-hosted only.

Every server, preview renderer, and web setting for self-hosted server owners,
with defaults, allowed ranges, and loading order. For step-by-step
instructions, see [Change a setting](../../server/set-up/settings.md).

Lorebay's server (`lorebayd`) loads defaults first, then `--config` JSON,
`--dotenv`, and `LOREBAY__` environment variables in that order. Names are
case-insensitive and nested keys use `__` (for example,
`LOREBAY__IDENTITY__HASH_KEY`). Dotenv values may interpolate earlier
assignments and supplied environment variables without modifying the process
environment, and relative file paths resolve from the working directory.

Durations are whole numbers with `ms`, `s`, `m`, `h` or `d` (`1s` is `1000ms`,
`1m` is `60s`, `1h` is `60m`, `1d` is `24h`). Sizes are whole numbers with `B`,
`KB` (`1000`), `KiB` (`1024`), `MB` (`1000^2`), `MiB` (`1024^2`), `GB`
(`1000^3`) or `GiB` (`1024^3`). Counts are whole integers. Unknown keys and
invalid values refuse startup together, reporting every problem at once without
revealing secret values (`release.<surface>` warns on unknown names and starts;
invalid `bot_check` settings log an error and disable bot checks; with
`notifier.adapter` set to `mailgun` or `smtp`, invalid or missing sender
settings log an error and disable that email class; invalid provider settings
turn all email off, and invalid
`notifications.unsubscribe_keys` log an error and disable category
unsubscribes).
Startup logs the numbers explicitly set.

[Change settings](../../server/set-up/settings.md) searches the settings below by
key or word and lists them by group.

```json
{
  "database_url": "sqlite:/data/lorebay.sqlite3",
  "data_directory": "/data",
  "listen_address": "127.0.0.1:8080",
  "internal_listen_address": "127.0.0.1:8081",
  "render_listen_address": "127.0.0.1:8082",
  "web_process_url": "http://127.0.0.1:8083",
  "bases": {
    "web": "https://lorebay.example.com"
  },
  "identity": {
    "hash_key": "<64 lowercase hex characters>"
  },
  "server_admins": [
    {
      "name": "Alice",
      "username": "alice"
    }
  ],
  "previews": {
    "grant_key": "<64 lowercase hex characters>",
    "renderer_url": "http://127.0.0.1:8084"
  },
  "storage": {
    "blob_store": "local",
    "key_file": "/data/keys"
  },
  "http": {
    "trusted_proxies": ["127.0.0.1/32"]
  }
}
```

A configuration file with no number keys runs with every default below.

## Running well

- Give Lorebay a Postgres server of its own, because one long write delays
  everyone's updates.
- `texts.rules` costs every agent's context: every agent reads a space's rules.
- A changed password cost (`sign_in.advanced.password_hash.*`) applies to
  database accounts at their next sign-in (users-file passwords and
  `lorebayd hash-password` do not follow it); until then, response time can
  show whether a name exists and its old hash still takes its old memory, so
  lowering `memory` can let password checks pass `2GiB`.
- A current `lorebay` CLI and skill plugin follow the limits the server
  gives in discovery (`GET /v1/discovery`); an older one keeps its built-in
  values. Update every CLI and plugin before you change these:
  - `capacity.request_timeout` above `30s`: an older CLI gives up after `35s`.
  - `sign_in.advanced.step` above `10m`: an older CLI refuses the step-up.
  - `texts.title` or `texts.advanced.name`: an older CLI still trims
    generated goal titles to `200` characters and device names to `100`, so
    lowering either can make the server refuse them.
  - `history.advanced.write_replay` below `30d`: an older CLI can repeat a
    write the server no longer recognizes, writing it twice.
  - `tasks.claim_lease` near or below `5m`: an older plugin renews every `5m`.
  - Any `agents.advanced.hook.*` key: an older plugin keeps the defaults.

## What nginx decides first

The shipped [nginx configuration](../../../deploy/common/nginx.conf.in) refuses or
cuts these requests before the server sees them, so raising the server key
alone changes nothing:

- **Device sign-in starts (`POST /api/oauth/device`):** `10` requests per
  minute per client address with `burst=9`
  (`sign_in.advanced.device.starts_per_minute`, which both installs raise to
  `1000` so nginx decides first).
- **Request bodies:** `11 MiB` on general locations
  (`capacity.advanced.body.limit`, `files.advanced.inline_upload`, `texts.*`,
  and `tasks.advanced.goal_plan_*`; raise with text lengths or inline uploads)
  and `9 MiB` on the upload part location, which fits an `8 MiB` part
  (`files.advanced.part_size`).
- **Call time:** `300s` (`proxy_read_timeout` and `proxy_send_timeout`) and
  `60s` between parts of a body (`client_body_timeout`)
  (`capacity.request_timeout`, `capacity.advanced.body.idle`).
- **Open connections:** native installs cap one client address at `640` open
  requests (`limit_conn lorebay_connections 640` in
  [the install helpers](../../../deploy/common/helpers.py)), above the server's share
  of `512` at the default `capacity.connections_at_once`, so raising that key
  needs `limit_conn` raised too.

## Everyday settings

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `sign_in.browser_idle` | `400d` | `1h` to `400d` | Browser sign-ins end after going unused this long. |
| `sign_in.cli_idle` | `90d` | `2s` to `3650d` | CLI sign-ins end after going unused this long. |
| `sign_in.fresh_for` | `1h` | `0s` to `3650d` | Maximum age of a qualifying browser sign-in or password confirmation for actions that ask for proof, including step-up approvals. At `0s`, each action requires its own proof. |
| `sign_in.password_min_length` | `12` | `8` to `64` | Fewest characters accepted in a new password. |
| `sign_in.setup_link` | `72h` | `1s` to `365d` | How long an invitation or password reset link works by default. |
| `agents.writes_per_minute` | `60` | `1` to `10000` | Writes one agent can make in a minute before waiting. |
| `agents.sign_ins_per_person` | `25` | `1` to `1000` | Live agent sign-ins allowed per person in an organization. |
| `agents.disconnect_unused_after` | `90d` | `2s` to `3650d` | Unused agent sign-ins disconnect after this long. |
| `tasks.claim_lease` | `30m` | `1s` to `tasks.lapse` | How long a task claim lasts without renewal (unset: smaller of `30m` and `tasks.lapse`; the plugin renews every sixth of `claim_lease`, every `5m` by default). |
| `tasks.lapse` | `24h` | `1s` to `3650d` | How long an unrenewed claim stays with its agent before lapsing. |
| `tasks.quiet` | `4h` | `1s` to `tasks.lapse` | Time without a write before a task shows as quiet (unset: smaller of `4h` and `tasks.lapse`). |
| `tasks.done_shown_for` | `7d` | `1s` to `3650d` | How long Done tasks stay in the Done column. |
| `requests.remind_after` | `4h` | `1s` to `3650d` | Soonest reminder sent for an open request. |
| `requests.undo` | `10s` | `1s` to `60s` | Window during which a held decision can be undone. |
| `files.largest_file` | `100MB` | `1MB` to `5GB` | Largest uploaded file the server accepts (a text file's scan holds about twice its size in memory). |
| `files.largest_preview` | `40MB` | `1MB` to `1GB`, at most `files.largest_file` | Largest file that renders a preview (unset: smaller of `40MB` and `files.largest_file`; raise [`limits.largest_source`](#preview-renderer) with it, and `limits.largest_text_source` above `100MB`). |
| `files.export_ready_for` | `7d` | `1h` to `90d` | How long a finished workspace export stays available to download. |
| `history.changes` | `90d` | `1d` or more | How long events and Inbox updates are kept. |
| `history.audit_log` | `400d` | `1d` or more | How long organization audit log entries are kept. |
| `history.catch_up` | `14d` | `1s` to `history.changes` | How far back "what changed since" looks (unset: smaller of `14d` and `history.changes`). |
| `emails.send_at_once` | `16` | `1` to `500` | Concurrent email deliveries one work process runs at once. |
| `emails.single_emails_per_hour` | `5` | `1` to `100` | Single ask emails from one agent to one person per hour before switching to a summary. |
| `emails.keep_trying_for` | `24h` | `1m` to `30d` | How long failed emails retry before giving up (digests, summaries and relay copies stop at `7d`). |
| `capacity.connections_at_once` | `2048` | `64` to `65536` | Open connections kept per listener (one client address gets a quarter; native nginx caps at `640`; allow up to `408 KiB` read and `408 KiB` write buffers per connection, plus three open files per open page). |
| `capacity.requests_at_once` | `512` | `4` to `10000` | Concurrent requests answered per process before streaming begins. |
| `capacity.database_connections` | `10` | `1` to `1000` (`1` on SQLite) | Database connection pool size (`1` on SQLite, which refuses any other value). |
| `capacity.request_timeout` | `30s` | `1s` to `10m` | Time to answer a call once its body has arrived. |
| `capacity.previews_at_once` | `4` | `1` to `64` | Concurrent previews or scans run by one process (allow ~200 MB for JSON parsing and ~100 MB for text per slot: ~800 MB at 4, ~12.8 GB at 64). |
| `texts.title` | `200` | `20` to `1000` | Maximum characters for task, goal and checkpoint titles and milestone names. |
| `texts.note` | `20000` | `20` to `100000` | Maximum characters for task notes. |
| `texts.knowledge_entry` | `50000` | `20` to `100000` | Maximum characters in a Knowledge entry. |
| `texts.rules` | `10000` | `1000` to `100000` | Maximum characters in a space's rules (every agent reads a space's rules). |

## Advanced

### sign_in

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `sign_in.advanced.approve_cli_within` | `12h` | `1m` to `30d` | Maximum age of a qualifying browser sign-in that can read or decide a CLI device request. |
| `sign_in.advanced.access_token` | `15m` | `1s` to `24h`, whole seconds, below `browser_idle`, `cli_idle` and `agents.disconnect_unused_after` | Access token lifetime (unset: smaller of `15m` and half the shortest unused limit). |
| `sign_in.advanced.refresh_reuse` | `10s` | `0s` to `60s` | Grace period during which a replaced refresh token is still accepted. |
| `sign_in.advanced.password_max_length` | `128` | `64` to `1024` | Most characters accepted in a password. |
| `sign_in.advanced.authorization_code` | `5m` | `30s` to `10m` | How long an OAuth authorization code works. |
| `sign_in.advanced.step` | `10m` | `1m` to `1h`, whole seconds | How long a fresh sign-in challenge, consent hand-off or step-up hand-off works. |
| `sign_in.advanced.first_sign_in` | `24h` | `1h` to `30d`, at most `history.advanced.ended_sessions` | Oldest hosted sign-in accepted at its first use. |
| `sign_in.advanced.operator_wait` | `7d` | `7d` to `90d` | How long an operator account close waits after its notice is accepted. |
| `sign_in.advanced.password_tries.per_address` | `5` | `1` to `100` | Failed password attempts per client address before waiting. |
| `sign_in.advanced.password_tries.per_name` | `10` | `1` to `100` | Failed password attempts per username before waiting. |
| `sign_in.advanced.password_tries.within` | `15m` | `1m` to `24h` | Window over which failed password attempts are counted. |
| `sign_in.advanced.password_tries.first_wait` | `1s` | `1s` to `10s` | Initial backoff delay after exceeding password tries. |
| `sign_in.advanced.password_tries.longest_wait` | `15m` | `10s` to `24h` | Longest backoff delay for a client address. |
| `sign_in.advanced.password_tries.longest_wait_per_name` | `1m` | `10s` to `1h` | Longest backoff delay for a username. |
| `sign_in.advanced.password_hash.memory` | `19MiB` | `19MiB` to `1GiB`, whole KiB | Argon2id memory cost per password check (until an account next signs in, its old hash still takes its old memory, so lowering this can let checks pass `2GiB`). |
| `sign_in.advanced.password_hash.rounds` | `2` | `2` to `10` | Argon2id iteration count per password check. |
| `sign_in.advanced.password_hash.checks_at_once` | one per core, capped to fit 2GiB | `1` to `256`, within `2GiB` total memory | Concurrent Argon2id password checks allowed at once. |
| `sign_in.advanced.links.longest_setup` | `30d` | `1d` to `365d`, at least `sign_in.setup_link` | Maximum lifetime allowed when creating a setup link (unset: larger of `30d` and `sign_in.setup_link`). |
| `sign_in.advanced.links.setup_spaces` | `20` | `1` to `100` | Most spaces a single setup link can name. |
| `sign_in.advanced.links.confirm` | `24h` | `5m` to `7d` | How long an email confirmation link works. |
| `sign_in.advanced.links.email_change` | `24h` | `5m` to `7d` | How long an email change link works. |
| `sign_in.advanced.links.recovery` | `1h` | `5m` to `24h` | How long a password recovery link works. |
| `sign_in.advanced.links.tries_per_hour` | `10` | `1` to `10000` | Sign-ups, recovery requests, confirm-link requests and per-account email changes per hour. |
| `sign_in.advanced.links.emails_per_address_per_day` | `10` | `1` to `10000` | Emails sent in a day to one typed address. |
| `sign_in.advanced.device.code` | `10m` | `2s` to `1h`, whole seconds | How long a device sign-in code works. |
| `sign_in.advanced.device.poll` | `5s` | `1s` to `1m`, whole seconds, below `code` | Initial device polling interval (unset: smaller of `5s` and half of `code`). |
| `sign_in.advanced.device.starts_per_minute` | `10` | `1` to `10000` | Device-code starts per client address per minute (both shipped installs set `1000` behind nginx). |
| `sign_in.advanced.device.wrong_codes_per_minute` | `10` | `1` to `100` | Wrong device codes accepted per client address per minute. |
| `sign_in.advanced.registration.per_hour` | `200` | `1` to `10000` | Dynamic OAuth client registrations (and invalid attempts) per client address per hour. |
| `sign_in.advanced.registration.redirect_uris` | `4` | `1` to `50` | Maximum redirect URIs allowed for one OAuth client. |
| `sign_in.advanced.registration.redirect_uri_length` | `2KiB` | `256B` to `8KiB` | Maximum byte length of a client redirect URI. |
| `sign_in.advanced.registration.name_length` | `256B` | `64B` to `1KiB` | Maximum byte length of a registered client name. |
| `sign_in.advanced.app_document.size` | `5KiB` | `1KiB` to `64KiB` | Maximum size of a fetched client metadata document. |
| `sign_in.advanced.app_document.address_length` | `512B` | `128B` to `2KiB` | Maximum byte length of a client metadata document URL. |
| `sign_in.advanced.app_document.timeout` | `5s` | `1s` to `30s` | Timeout for one fetch of a client metadata document. |
| `sign_in.advanced.app_document.fresh_for` | `5m` | `1m` to `24h` | How long a fetched client metadata document is reused without refetching. |
| `sign_in.advanced.app_document.keep_for` | `24h` | `fresh_for` to `7d` | Longest time a stored client metadata document may still serve (unset: larger of `24h` and `fresh_for`). |
| `sign_in.advanced.app_document.rest_after_failure` | `1m` | `1s` to `1h` | Delay after a failed metadata fetch before trying again. |
| `sign_in.advanced.app_document.reads_at_once` | `8` | `1` to `100` | Concurrent client metadata document fetches allowed at once. |
| `sign_in.advanced.app_document.busy_wait` | `1m` | `1s` to `1h` | `Retry-After` wait asked for when metadata document fetches are busy. |
| `sign_in.advanced.app_document.reads_per_account` | `10` | `1` to `10000` | Metadata document fetches per account within `reads_within`. |
| `sign_in.advanced.app_document.reads_per_host` | `100` | `1` to `10000` | Metadata document fetches per host within `reads_within`. |
| `sign_in.advanced.app_document.reads_within` | `1h` | `1m` to `24h` | Window over which metadata document read limits apply. |
| `sign_in.advanced.provider.timeout` | `5s` | `1s` to `30s` | Timeout for one call to an OIDC or bot-check provider. |
| `sign_in.advanced.provider.keys_wait` | `30s` | `1s` to `10m` | Minimum wait between refreshes of an issuer's JWKS keys. |
| `sign_in.advanced.provider.reply` | `16KiB` | `4KiB` to `1MiB` | Maximum response size read from a bot-check provider. |
| `sign_in.advanced.clock.skew` | `1m` | `0s` to `5m`, whole seconds | Clock skew tolerated on external issuer tokens. |
| `sign_in.advanced.clock.step_skew` | `5s` | `0s` to `60s`, whole seconds | How far a fresh sign-in timestamp may precede its challenge. |

### agents

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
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

### tasks

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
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

### requests

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `requests.advanced.typical_wait.history` | `90d` | `1d` to `365d` | How far back resolved requests are sampled to compute typical waits. |
| `requests.advanced.typical_wait.until_known` | `2h` | `1m` to `7d` | Typical wait assumed for a request kind before enough samples exist. |
| `requests.advanced.typical_wait.samples` | `10` | `1` to `1000` | Resolved requests required before a kind's typical wait is computed. |
| `requests.advanced.reminder_factor` | `2` | `1` to `20` | Multiplier of typical waits before reminding on an open request. |
| `requests.advanced.answered_shown_for` | `90d` | `1d` to `3650d` | How far back answered requests are listed. |
| `requests.advanced.answered_shown` | `5` | `1` to `100` | Answered requests returned when no requests are waiting. |
| `requests.advanced.gate_approvals_shown` | `10` | `1` to `100` | Approved asks shown under each goal gate on `get_goal`. |
| `requests.advanced.collapse_after` | `5` | `1` to `100` | Open request count past which an agent receives only the count. |

### spaces

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `spaces.advanced.feed_mutes` | `100` | `1` to `500` | Maximum Feed mutes kept per person and namespace. |
| `spaces.advanced.home_pins` | `100` | `1` to `500` | Maximum pins kept on one person's Home. |
| `spaces.advanced.home_widgets` | `50` | `6` to `200` | Maximum widgets in a Home or space layout. |
| `spaces.advanced.home_filter_values` | `50` | `1` to `200` | Maximum filter values offered on Home. |
| `spaces.advanced.changes_grouped_within` | `30m` | `1m` to `24h` | Changes to the same item within this span share a card. |
| `spaces.advanced.knowledge_map_lines` | `200` | `20` to `2000` | Maximum lines shown in a space's Knowledge map. |
| `spaces.advanced.merge_words` | `2000` | `100` to `10000` | Changed words tracked in a Knowledge merge or comparison (`(N+1)^2 * 8` bytes of memory). |
| `spaces.advanced.old_names_kept` | `10` | `1` to `100` | Old slugs retained per namespace (lowering frees none; reaching the cap blocks new renames). |
| `spaces.advanced.neighbors_shown` | `60` | `10` to `500` | Neighboring entries shown around a proposed Knowledge entry in review. |
| `spaces.advanced.change_bars` | `5` | `1` to `8` | Default bar count for space change charts when omitted by the caller. |
| `spaces.advanced.diff.context` | `4` | `0` to `50` | Unchanged words kept beside each change in a diff. |
| `spaces.advanced.diff.fold_from` | `8` | `1` to `100` | Fewest unchanged words required before folding a diff section. |
| `spaces.advanced.diff.whole_from` | `200` | `100` to `10000` | Changed words past which a comparison stops folding unchanged sections. |

### files

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `files.advanced.trim.candidates` | `100000` | `1` to `100000` | Maximum older versions one trim plan counts; lowering it leaves existing plans whole. |
| `files.advanced.trim.page` | `1000` | `1` to `1000` | Candidates read together while counting versions for a trim. |
| `files.advanced.trim.batch` | `200` | `1` to `200` | Counted versions rechecked per trim step; lowering it leaves existing plans whole. |
| `files.advanced.trim.plan_lasts` | `15m` | `1s` to `24h` | How long a count remains available to start a trim run. |
| `files.advanced.trim.claim_lasts` | `20s` | `1s` to `5m` | Time reserved between trim steps; a claim also includes the write budgets for every batch-reduction attempt. |
| `files.advanced.trim.record_kept` | `30d` | `1s` to `3650d` | How long a finished trim run remains available to read. |
| `files.advanced.inline_upload` | `1MiB` | `64KiB` to `8MiB`, at most `part_size` and `largest_file` | Largest file accepted inside one inline upload call (unset: smallest of `1MiB`, `part_size` and `largest_file`; keep nginx's general limit at least `6 × inline_upload + 64 KiB`). |
| `files.advanced.part_size` | `8MiB` | `5MiB` to `64MiB`, whole `64KiB` frames | Size of one multipart upload part (raise nginx's upload location limit with it). |
| `files.advanced.uploads_at_once` | `4` | `1` to `32` | Concurrent upload parts one caller may stream at once. |
| `files.advanced.unfinished_upload` | `1h` | `1m` to `24h` | How long an upload URL accepts bytes before expiring. |
| `files.advanced.prepared_text` | `30m` | `1m` to `24h` | How long extracted file text waits for its commit write. |
| `files.advanced.scanned_text` | `1MB` | `64KB` to `16MB` | Most extracted text of a file an agent read returns. |
| `files.advanced.largest_comparison` | `1MB` | `64KB` to `16MB` | Largest file version compared as text. |
| `files.advanced.text_index_every` | `5s` | `1s` to `1h` | Interval between indexing committed file text for search. |
| `files.advanced.scanned_pdf.size` | `16MiB` | `1MiB` to `100MiB` | Maximum text and unpacked stream bytes read when scanning a PDF. |
| `files.advanced.scanned_pdf.pages` | `1024` | `1` to `10000` | Maximum PDF pages read for text scanning. |
| `files.advanced.preview_time` | `50s` | `10s` to `50s` | Deadline for rendering one preview. |
| `files.advanced.preview_memory` | `512MB` | `64MB` to `4GB` | Memory limit for the process drawing an image preview. |
| `files.advanced.preview_link.lasts` | `1m` | `10s` to `1h` | How long a preview grant link lasts unless renewed. |
| `files.advanced.preview_link.kept` | `24h` | `2h` to `30d` | How long an expired preview link record is retained. |
| `files.advanced.preview_link.renewed_every` | `30s` | `1s` to `3650d`, below `lasts` | How often an open preview tab renews its grant (unset: smaller of `30s` and half of `lasts`). |
| `files.advanced.preview_work.highlight_line` | `4KiB` | `256B` to `64KiB` | Longest code line syntax-highlighted in a preview. |
| `files.advanced.preview_work.highlight_pieces` | `100000` | `1000` to `1000000` | Maximum syntax-highlighted tokens in one file preview. |
| `files.advanced.preview_work.highlight_time` | `20s` | `1s` to `3650d`, below `preview_time` | Time budget for syntax highlighting (unset: two fifths of `preview_time`). |
| `files.advanced.preview_work.table_cells` | `100000` | `1000` to `1000000` | Maximum cells rendered in a table preview. |
| `files.advanced.preview_work.markdown_depth` | `32` | `4` to `56` | Maximum nested block depth in a Markdown preview. |
| `files.advanced.preview_work.image_side` | `4096` | `512` to `8192` | Longest side of an image preview in pixels. |
| `files.advanced.preview_work.drawing_side` | `1600` | `256` to `8192` | Shortest long side used when rendering a drawing preview in pixels. |
| `files.advanced.preview_work.stack` | `8MiB` | `2MiB` to `32MiB` | Stack size for the image rendering process. |
| `files.advanced.preview_work.leftovers` | `1h` | `10m` to `24h` | How long stopped preview attempt bytes wait before removal. |
| `files.advanced.preview_work.largest_output` | `100MB` | `10MB` to `100MB` | Maximum bytes for a text or image preview (other renditions scale proportionally). |
| `files.advanced.export_time_limit` | `2d` | `1h` to `14d` | Time limit for building one workspace export. |
| `files.advanced.link_people` | `50` | `1` to `500` | Maximum people a single file share link can name. |
| `files.advanced.keep_after_restore` | `35d` | `1d` to `365d` | Delay before deleting files after a restore release. |

### history

Any retention time set above 1,000 years is capped at 1,000 years. Changes to
`history.advanced.write_replay`, `history.advanced.email_records` and
`history.advanced.short_code_rest` apply going forward; lowering any other
retention setting deletes older records at the next cleanup pass.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `history.advanced.write_replay` | `30d` | `1d` to `365d` | How long an `Idempotency-Key` response is kept for replay. |
| `history.advanced.email_records` | `90d` | `30d` or more | How long sent email records are kept (also kept while their event exists). |
| `history.advanced.ended_sign_ins` | `30d` | `1s` to `3650d` | How long ended agent sign-in records are kept. |
| `history.advanced.ended_sessions` | `30d` | `1d` or more | How long ended or idle browser sessions are kept. |
| `history.advanced.unused_devices` | `400d` | `400d` or more | How long devices with no active sign-in are kept. |
| `history.advanced.old_setup_links` | `30d` | `1d` or more | How long expired setup links are kept. |
| `history.advanced.short_code_rest` | `180d` | `history.changes` or more | How long a new update's short code stays reserved (unset: larger of `180d` and `history.changes`). |
| `history.advanced.deletion_late.first` | `30m` | `5m` to `2h` | Delay past due before an hour-class deletion logs a warning. |
| `history.advanced.deletion_late.urgent` | `12h` | `3h` to `48h` | Delay past due before a day-class deletion logs an urgent warning. |
| `history.advanced.restore_mark_every` | `10s` | `1s` to `5m` | Interval between restore-mark writes. |

### emails

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `emails.advanced.digest_every` | `24h` | `1s` to `24h` | Interval between digest schedules (`24h` follows each reader's local calendar). |
| `emails.advanced.digest_hour` | `8` | `0` to `23` | Default local digest hour assigned to new accounts. |
| `emails.advanced.digest_lines` | `5` | `1` to `50` | Requests, updates and goals listed in a digest before summarizing the rest. |
| `emails.advanced.provider.timeout` | `10s` | `1s` to `60s` | Timeout for one mail provider API request. |
| `emails.advanced.provider.reply` | `8KiB` | `1KiB` to `1MiB` | Maximum response bytes read from the mail provider. |
| `emails.advanced.retry.first` | `30s` | `1s` to `3650d`, at most `longest` | Wait before the second delivery attempt (unset: smaller of `30s` and `longest`). |
| `emails.advanced.retry.longest` | `1h` | `1s` to `3650d`, below `emails.keep_trying_for` | Maximum backoff wait between delivery retries (unset: one twenty-fourth of `emails.keep_trying_for`). |
| `emails.advanced.retry.jitter` | `20` | `0` to `100` | Random jitter percentage applied either way to email retry waits. |
| `emails.advanced.quote.text` | `300` | `200` to `2000` | Characters of quoted text kept in an email body. |
| `emails.advanced.quote.line` | `80` | `20` to `200` | Characters of quoted text kept in an email subject or preview line. |
| `emails.advanced.quote.large` | `48` | `20` to `200` | Characters of quoted text kept in the large line of an email, cut at the end of a word. |
| `emails.advanced.codes.tries` | `8` | `2` to `50` | Taken draws before an account's update codes grow longer. |
| `emails.advanced.codes.crowding` | `1024` | `16` to `65536` | Codes of one length grow when usage reaches one in this many. |

### live

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `live.replay_seconds` | `30` | `1` or more | Seconds of recent hints kept in memory for newly opened streams. |
| `live.replay_margin_ms` | `2000` | `0` or more, below `live.replay_seconds` | Milliseconds added to a page's read age to cover stream startup transit. |
| `live.advanced.viewer_shown_for` | `30s` | `10s` to `5m` | How long a viewer stays shown after their last presence ping. |
| `live.advanced.reload.after` | `10s` | `5s` to `5m`, above `write_time + event_poll` | Hint lag past which open pages resync and reload (unset: larger of `10s` and twice `write_time + event_poll`). |
| `live.advanced.reload.at_most_every` | `5s` | `1s` to `60s` | Minimum interval between page reloads, and the spread window for resyncs. |
| `live.advanced.recheck_access` | `1s` | `100ms` to `3s` | How often an open stream rechecks the viewer's read access. |
| `live.advanced.keep_alive` | `15s` | `5s` to `60s` | Idle keep-alive interval on open SSE streams (keep below proxy idle timeouts). |
| `live.advanced.spaces_followed` | `100` | `1` to `500` | Maximum spaces one live page stream can follow. |
| `live.advanced.queued_changes` | `100` | `10` to `10000` | Changes queued for a page before forcing a reload (the bus buffers ten times this). |
| `live.advanced.viewers_asked` | `20` | `1` to `100` | Maximum task IDs accepted by a space viewer query. |

### capacity

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `capacity.advanced.readiness_timeout` | `3s` | `500ms` to `30s` | Timeout for `lorebayd readiness` checks on `/readyz`. |
| `capacity.advanced.quick_request_timeout` | `10s` | `1s` to `3650d`, at most `capacity.request_timeout` | Timeout for short calls like token exchange and account changes (unset: smaller of `10s` and `capacity.request_timeout`). |
| `capacity.advanced.ipv6_group` | `64` | `48` to `64` | Leading IPv6 prefix bits grouped as one client for rate limits and connection shares. |
| `capacity.advanced.job_step_time` | `30s` | `2s` to `10m`, above `write_time`, `storage_timeout` and `2 * keys.provider_timeout` | Maximum time for one job step (unset: largest of `30s`, `2 * write_time`, `2 * storage_timeout` and `4 * keys.provider_timeout`). |
| `capacity.advanced.clean_up_every` | `1h` | `1m` to `24h` | Interval between scheduled retention cleanup passes. |
| `capacity.advanced.storage_timeout` | `5s` | `1s` to `60s` | Timeout for one delete or journal call on the blob store. |
| `capacity.advanced.account_changes_at_once` | `8` | `1` to `64` | Account changes finished concurrently in one pass. |
| `capacity.advanced.searches_at_once` | `2` | `1` to `64` | Concurrent search queries run by one process. |
| `capacity.advanced.exports_at_once` | `2` | `1` to `16` | Concurrent workspace exports built by one process. |
| `capacity.advanced.unknown_fields_named` | `16` | `1` to `100` | Maximum unknown MCP argument names listed in one refusal. |
| `capacity.advanced.filter_ids` | `100` | `100` to `500` | Maximum IDs accepted in people filters, Feed reads and preview batches. |
| `capacity.advanced.database.write_time` | `1s` | `100ms` to `5s` | Time limit for one database write transaction (must match across processes on one database; stop every process before raising it, keep `capacity.request_timeout` above it, and values near `5s` can outlast the plugin hook's `5s` deadline). |
| `capacity.advanced.database.wait` | `30s` | `1s` to `10m`, at most `capacity.request_timeout` | Longest wait for a pooled database connection (unset: smaller of `30s` and `capacity.request_timeout`). |
| `capacity.advanced.body.limit` | `1MiB` | `64KiB` to `64MiB` | Default maximum request body unless a route sets its own. |
| `capacity.advanced.body.idle` | `30s` | `1s` to `3650d`, at most `body.time` | Longest wait between body chunks (unset: smaller of `30s` and `body.time`). |
| `capacity.advanced.body.time` | `2m` | `10s` to `30m` | Maximum total time allowed to read a request body (a proxy must close idle connections sooner than this). |
| `capacity.advanced.sqlite.check_every` | `1000` | `100` to `100000` | SQLite VM instructions between deadline checks during a write. |
| `capacity.advanced.sqlite.regrow` | `4` | `2` to `10` | Divisor of `write_time` below which a shrunken SQLite cleanup batch doubles. |
| `capacity.advanced.shutdown.time` | `10s` | `1s` to `5m` | Total time allowed for graceful shutdown of listeners and jobs. |
| `capacity.advanced.shutdown.drain` | `1s` | `100ms` to below `shutdown.time` | Time readiness reports not ready before closing connections (unset: one tenth of `shutdown.time`). |
| `capacity.advanced.pages.list` | `25` | `1` to `100` | Default page size for list endpoints when omitted by the caller. |
| `capacity.advanced.pages.tool` | `20` | `1` to `100` | Default page size for task lists. |
| `capacity.advanced.pages.seen` | `50` | `1` to `100` | Default cards returned per part of the all-spaces Feed. |
| `capacity.advanced.pages.largest` | `100` | `100` to `500` | Maximum page size a caller may request. |
| `capacity.advanced.keys.cache` | `5m` | `1s` to `1h` | How long an unwrapped master key remains cached in memory. |
| `capacity.advanced.keys.provider_timeout` | `1s` | `100ms` to `30s` | Timeout for one call to a key provider. |
| `capacity.advanced.keys.file` | `1MiB` | `64KiB` to `16MiB` | Maximum size of a local master-key JSON file. |
| `capacity.advanced.orphans.scan_every` | `24h` | `1h` to `7d` | Interval between orphan blob scans. |
| `capacity.advanced.orphans.delete_after` | `24h` | `24h` to `30d` | Minimum age before an unreferenced blob is deleted. |
| `capacity.advanced.retry_after.busy` | `1s` | `1s` to `60s` | `Retry-After` delay returned when the server is busy. |
| `capacity.advanced.retry_after.outage` | `5s` | `1s` to `5m` | `Retry-After` delay returned while the key provider is unavailable. |
| `capacity.advanced.proxy.connections` | `8` | `1` to `256` | Idle upstream connections kept to the web process. |
| `capacity.advanced.proxy.idle` | `4s` | `1s` to `10m` | How long a pooled web-process connection stays idle (above `5s`, Node may close it mid-reuse). |
| `capacity.advanced.proxy.body` | `2MiB` | `64KiB` to `64MiB` | Largest request body buffered when proxying an unknown path to the web process. |
| `capacity.advanced.paces.trim` | `1s` | `100ms` to `1m` | Interval between passes that continue file version trim runs. |
| `capacity.advanced.paces.task_times` | `15s` | `1s` to `5m` | Interval between task quiet/lapse sweeps. |
| `capacity.advanced.paces.request_reminders` | `15s` | `1s` to `5m` | Interval between open-request reminder passes. |
| `capacity.advanced.paces.goal_health` | `15s` | `1s` to `5m` | Interval between goal health evaluation passes. |
| `capacity.advanced.paces.held_answers` | `1s` | `100ms` to `1s` | Interval between applying held request decisions whose undo window closed. |
| `capacity.advanced.paces.run_budget` | `20s` | `5s` to `5m` | Maximum run budget per pass of background timing jobs. |
| `capacity.advanced.paces.export_build` | `1s` | `100ms` to `1m` | Poll interval for claiming queued workspace export jobs. |
| `capacity.advanced.paces.export_retry` | `1m` | `1s` to `1h` | Delay before retrying a failed workspace export job. |
| `capacity.advanced.paces.preview_claim` | `1s` | `100ms` to `1m` | Poll interval for claiming pending preview render jobs. |
| `capacity.advanced.paces.preview_retry` | `1s` | `100ms` to `1m` | Delay before retrying a failed preview render job. |
| `capacity.advanced.paces.preview_backfill` | `24h` | `1m` to `7d` | Interval between passes that queue missing previews for older files. |
| `capacity.advanced.paces.extract_retry` | `30s` | `1s` to `1h` | Delay between unreachable Office extract attempts. |
| `capacity.advanced.paces.office_report_poll` | `500ms` | `50ms` to `2s` | Poll interval when waiting on an Office upload scan report. |
| `capacity.advanced.paces.search_wait` | `2s` | `100ms` to `1m` | Longest wait for a search concurrency slot. |
| `capacity.advanced.paces.event_poll` | `500ms` | `50ms` to `2s` | Poll interval for event log consumers. |
| `capacity.advanced.paces.event_wake` | `100ms` | `10ms` to `1s` | Coalescing delay after an event wake signal. |
| `capacity.advanced.paces.event_wake_window` | `1s` | `100ms` to `10s` | Maximum wake window before a consumer polls anyway. |
| `capacity.advanced.paces.event_retry` | `1s` | `100ms` to `2s` | Base delay before retrying a failed event consumer batch. |
| `capacity.advanced.paces.account_changes` | `30s` | `1s` to `10m` | Interval between account deletion and erasure job passes. |
| `capacity.advanced.paces.sign_in_clean_up` | `5m` | `10s` to `1h` | Interval between expired sign-in cleanup passes. |
| `capacity.advanced.paces.lease_round` | `5s` | `1s` to `1m` | Heartbeat and acquisition round interval for leased jobs. |
| `capacity.advanced.paces.lease_call` | `5s` | `1s` to `30s` | Timeout for one job-lease store call. |
| `capacity.advanced.paces.lease_stall` | `10s` | `1s` to `5m` | Delay before restarting a stalled leased job. |
| `capacity.advanced.paces.restart_first` | `1s` | `100ms` to `10s` | Initial delay before restarting a failed job. |
| `capacity.advanced.paces.restart_longest` | `1m` | `10s` to `1h` | Longest backoff delay between job restarts. |
| `capacity.advanced.paces.outbox_check` | `1s` | `100ms` to `2s` | Interval between live outbox recovery checks. |
| `capacity.advanced.paces.outbox_drain` | `100ms` | `10ms` to `1s` | Wait between live outbox drain steps. |
| `capacity.advanced.paces.bus_reconnect` | `1s` | `100ms` to `30s` | Delay before reconnecting a dropped Postgres live bus listener. |
| `capacity.advanced.paces.local_drain` | `20ms` | `1ms` to `1s` | Batching pause when draining in-process live hints. |
| `capacity.advanced.paces.email_claim` | `1s` | `100ms` to `1m` | Poll interval for claiming due outgoing emails. |
| `capacity.advanced.paces.digest_plan` | `1m` | `250ms` to `10m` | Interval between digest scheduling passes. |
| `capacity.advanced.paces.relay_copy` | `15s` | `1s` to `10m` | Poll interval for sending held-decision relay copies. |
| `capacity.advanced.paces.purge` | `1s` | `100ms` to `1m` | Interval between blob deletion purge passes. |
| `capacity.advanced.paces.journal_retry` | `100ms` | `10ms` to `10s` | Delay before retrying a failed S3 deletion journal write. |
| `capacity.advanced.paces.key_cache_sweep` | `1s` | `100ms` to `1m` | Interval between sweeps of expired cached scope keys. |
| `capacity.advanced.paces.accept_retry` | `100ms` | `10ms` to `5s` | Pause after a listener accept error before accepting again. |
| `capacity.advanced.batches.lapse` | `32` | `1` to `500` | Tasks processed per lapse sweep batch. |
| `capacity.advanced.batches.export` | `100` | `1` to `1000` | Records read per workspace export batch. |
| `capacity.advanced.batches.export_index` | `200` | `1` to `1000` | Index rows written at once when building an export. |
| `capacity.advanced.batches.preview_backfill` | `100` | `1` to `1000` | File versions checked per preview backfill page. |
| `capacity.advanced.batches.events` | `100` | `1` to `1000` | Events processed per consumer batch. |
| `capacity.advanced.batches.feed` | `128` | `25` to `1000` | Activity rows scanned per Feed batch. |
| `capacity.advanced.batches.accounts` | `100` | `1` to `1000` | Accounts processed per cleanup or change batch. |
| `capacity.advanced.batches.previous_email_clean_up` | `250` | `10` to `1000` | Previous email addresses checked per cleanup step. |
| `capacity.advanced.batches.purge_step` | `250` | `10` to `1000` | Rows deleted per purge step (space purges take four times this, up to `1000`). |
| `capacity.advanced.batches.deletion_journal` | `100` | `1` to `1000` | Entries queued per deletion journal batch. |
| `capacity.advanced.batches.deletion_journal_page` | `32` | `1` to `1000` | Entries listed per S3 deletion journal page. |
| `capacity.advanced.batches.deletion_split` | `10000` | `100` to `10000` | Rows deleted before splitting a space purge into smaller chunks. |
| `capacity.advanced.batches.deletion_chunks` | `1000` | `10` to `10000` | Chunk size used when splitting a large deletion. |
| `capacity.advanced.batches.emails` | `100` | `1` to `1000` | Pending emails claimed per delivery pass. |
| `capacity.advanced.batches.fan_out` | `500` | `10` to `1000` | Recipients fanned out per notification batch. |
| `capacity.advanced.batches.inbox_scan` | `100` | `10` to `1000` | Inbox rows scanned per cleanup batch. |
| `capacity.advanced.batches.digest_page` | `500` | `10` to `1000` | People read per digest planning page. |
| `capacity.advanced.batches.notification_clean_up` | `250` | `10` to `1000` | Notifications read per retention cleanup step. |
| `capacity.advanced.batches.audit_export` | `100` | `10` to `1000` | Audit rows written per account export query. |
| `capacity.advanced.batches.clean_up` | `1000` | `10` to `1000` | Rows taken per generic retention cleanup query. |
| `capacity.advanced.tries.preview` | `3` | `1` to `10` | Attempts made for a preview render or Office upload scan. |
| `capacity.advanced.tries.write` | `3` | `1` to `10` | Retries after the first attempt on a transient database write failure. |
| `capacity.advanced.tries.new_name` | `32` | `4` to `100` | Candidate names checked per query until one is free. |
| `capacity.advanced.tries.short_link` | `4` | `2` to `20` | Attempts to allocate a fresh short code. |
| `capacity.advanced.tries.device_code` | `5` | `2` to `20` | Attempts to allocate a fresh device sign-in code. |
| `capacity.advanced.tries.key_rotation` | `5` | `1` to `20` | Retries when rotating a scope signing key. |
| `capacity.advanced.tries.event` | `3` | `1` to `6` | Attempts with doubling waits for an event consumer batch. |
| `capacity.advanced.tries.journal` | `3` | `1` to `10` | Attempts for an S3 deletion journal operation. |

### texts

Request body limits grow with these lengths (`12` bytes per character plus
`64 KiB`, and space for task links and plan IDs; inline file starts allow
`6 × files.advanced.inline_upload + 64 KiB`, and MCP uses the largest route
limit), never below `capacity.advanced.body.limit`. Bytes above
`capacity.advanced.body.limit` share four times the largest request limit, at
most one share per account, until all request work ends; when no room is left,
requests answer `503` with `Retry-After`. A release-build text parse measured
about six times its wire bytes in memory, about `250 MB` for four default
shares, excluding each request's ordinary allowance; a large
`texts.advanced.brief` raises the largest request and that cost. Only changed
text is measured; lowering a limit leaves already stored text whole.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `texts.advanced.name` | `100` | `20` to `500` | Maximum characters in organization, space, person, agent and device names. |
| `texts.advanced.about` | `120` | `20` to `1000` | Maximum characters in short "about" summaries. |
| `texts.advanced.summary` | `500` | `20` to `1000` | Maximum characters in file descriptions and file link summaries. |
| `texts.advanced.suggestion` | `2000` | `1` to `2000` | Maximum characters in a member suggestion sent to a working task. |
| `texts.advanced.reason` | `2000` | `200` to `100000` | Maximum characters in request, decision and plan revision reasons. |
| `texts.advanced.brief` | `4000` | `20` to `100000` | Maximum characters in task briefs, including tasks in a goal's plan. |
| `texts.advanced.comment` | `5000` | `20` to `20000` | Maximum characters in a single comment. |
| `texts.advanced.personal_context` | `2000` | `20` to `100000` | Maximum characters in a personal context entry. |
| `texts.advanced.knowledge_path` | `200` | `20` to `500` | Maximum characters in a Knowledge entry path. |
| `texts.advanced.link.address` | `2KiB` | `256B` to `2500B` | Maximum UTF-8 bytes in a stored link URL. |
| `texts.advanced.link.detail` | `255B` | `20B` to `1000B` | Maximum UTF-8 bytes in a stored link detail label. |
| `texts.advanced.passage` | `300` | `20` to `1000` | Maximum characters in a quoted text passage. |
| `texts.advanced.unit` | `32` | `8` to `100` | Maximum characters in a budget unit label. |
| `texts.advanced.search` | `200` | `20` to `1000` | Maximum characters in search and list filter queries. |
| `texts.advanced.cut.title` | `200` | `20` to `1000`, at most `texts.title` | Maximum characters for titles in session start texts and email subjects (unset: smaller of `200` and `texts.title`). |
| `texts.advanced.cut.label` | `60` | `20` to `1000` | Maximum characters for link target labels in fresh sign-in prompts. |

### core

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `core.agent_activity_saved_every` | `1m` | `1s` to `1h` | Minimum interval between saves of an agent's last call (never exceeds half of `tasks.advanced.stalled_after`). |
| `core.check_findings_shown` | `20` | `1` or more | Goal check finding history entries shown, newest first (consecutive failures count as one). The finding that sets the check's state is also included when older. |
| `core.export_record_kept` | `30d` | `1s` to `3650d` | How long an export record outlasts its file and index so its starter can still see its outcome. |
| `core.subtasks_named` | `10` | `1` to `100` | Sub-tasks named in an agent's task read before counting the rest. |
| `core.passage_lines_named` | `10` | `1` to `100` | Matching lines named in an ambiguous passage quote refusal before counting the rest. |
| `core.knowledge_snippet_characters` | `160` | `40` to `1000` | Context characters shown around a Knowledge or file search match. |
| `core.knowledge_common_word_percent` | `50` | `1` to `100` | Share of readable entries searched above which a word is too common to match alone in Knowledge search (`100` turns it off). |
| `core.knowledge_common_word_entries` | `10` | `1` or more | Fewest readable entries searched before any word counts as too common in Knowledge search. |
| `core.knowledge_unused_days` | `90` | `1` to `3650` | Days without a person or agent read before a Knowledge entry is flagged Unused. |
| `core.knowledge_agent_reads_days` | `14` | `1` to `365` | Days of agent reads counted for Knowledge ranking and display. |
| `core.removed_items_named` | `10` | `1` to `100` | Removed items named when a text write is refused before counting the rest. |
| `core.scan_bytes_per_character` | `6` | `4` to `32` | Bytes per allowed character scanned before refusing an overly long text. |
| `core.other_agent_tasks_named` | `5` | `1` to `100` | Tasks of a person's other agents named at session start before counting the rest. |
| `core.news_tasks_shown` | `5` | `1` to `5` | Tasks of others' work named in one update before counting the rest. |
| `core.news_headlines_shown` | `3` | `1` to `10` | Checkpoint headlines included per task in news about others' work. |
| `core.news_at_start_covers` | `3d` | `1h` to `30d` | How far back a session start reaches for news about others' work. |
| `core.news_after_pause` | `10m` | `1m` to `24h` | Idle duration after which a tool answer includes every task's updates. |
| `core.news_tasks_read` | `200` | `10` to `1000` | Maximum tasks inspected by one news read. |

### operator

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `operator.body_limit` | `100000` | `1` or more | Maximum characters accepted in the message body file. |
| `operator.text_limit` | `1024` | `1` to `1024` | Maximum characters accepted in `--by`, `--subject` and each `--proof` flag on operator commands. |
| `operator.reason_limit` | `2048` | `1` to `2048` | Maximum characters accepted in `--reason` on operator commands. |

## Setup

### Database and processes

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `database_url` | Required | Secret `sqlite:` or `postgres://` URL | Persistent SQLite path or Postgres connection URL (TCP host or Unix socket). |
| `roles` | `["serve", "work"]` | Nonempty subset of `serve`, `work` | Process roles (`serve` opens Public and Internal; `work` opens Render and Internal and runs jobs; single-role needs Postgres with `jobs.leases` and `live.bus` set to `postgres`). |
| `listen_address` | `127.0.0.1:8080` | Socket address | Public HTTP listener address (port `0` selects a free port). |
| `internal_listen_address` | Required for `run` | Socket address | Internal listener address required by `lorebayd` and readiness probes. |
| `render_listen_address` | Required for `work` | Socket address | Render source listener address required when `roles` includes `work`. |
| `data_directory` | `data` | Nonempty path | Directory created with mode `0700` for signing keys and local files. |
| `jobs.leases` | `in_process` | `in_process` or `postgres` | Job lease backend (processes sharing a Postgres database must all use `postgres`). |
| `live.bus` | `in_process` | `in_process` or `postgres` | Live hint bus backend (processes sharing a Postgres database must all use `postgres`). |

### Bases and pages

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `bases.web` | `http://127.0.0.1:8080` | HTTPS or loopback HTTP URL | Canonical public web origin. |
| `bases.api` | `http://127.0.0.1:8080/api` | HTTPS or loopback HTTP URL | Canonical Web API `/v1` and OAuth base (unset: `bases.web` origin + `/api`). |
| `bases.mcp` | `http://127.0.0.1:8080/mcp` | HTTPS or loopback HTTP URL | Base of each namespace's MCP endpoint (unset: `bases.web` origin + `/mcp`). |
| `bases.previews` | unset | HTTPS or loopback HTTP URL on its own origin | Optional separate-domain base for `/previews/...` paths. |
| `web_process_url` | unset | HTTP(S) origin | Upstream origin of the `@lorebay/app` web process for Public page fallback (unset serves no pages, so agents' asks for approval are refused). |
| `help_email` | unset | Email address | Support address returned in discovery and shown as "Email us". |
| `docs_url` | `https://docs.lorebay.ai` | Absolute HTTP(S) URL with a host, or empty | User manual address returned in discovery and used by the agent introduction. Empty returns discovery `null` and omits the agent manual line; invalid nonempty values refuse startup. |
| `default_language` | `en` | Offered language tag | Language offered to browsers whose `Accept-Language` matches none. |

### Org and people

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `org.name` | `Our organization` | `1` to `texts.advanced.name` characters | Bootstrap organization display name (a changed value renames it at startup). |
| `org.slug` | `team` | `1` to `63` lowercase ASCII letters, digits or hyphens | Bootstrap organization slug (cannot be reserved, 1–2 chars, or UUID-shaped). |
| `org.bootstrap` | `true` | `true` or `false` | Creates or renames the bootstrap organization at startup (`false` refuses `users_file`). |
| `users_file` | unset | File path | Optional YAML or JSON users file; when unset, accounts live in the database. |
| `server_admins[].name` | Required when listed | Nonempty string without outer spaces | Display name of a Server admin promoted on every start. |
| `server_admins[].username` | Required when listed | Unique nonempty string without outer spaces | Username of a Server admin promoted on every start. |
| `resets` | `[]` | Array or comma-separated usernames | Server admin usernames whose password and sign-ins reset once on the next start. |
| `reach` | `false` | `true` or `false` | Grants Server admins reach into every space on the Host. |
| `audit` | `false` | `true` or `false` | Enables organization audit logging (Personal namespaces keep none). |

### Identity and bot check

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `identity.hash_key` | Required | `64` lowercase hex characters | Shared HMAC key for token and email hashes; must match across processes. |
| `identity.sign_up` | `invite_only` | `open`, `invite_only`, `allowlist`, `closed` | Who may create an account without an existing invite. |
| `identity.client_metadata_documents` | `true` | `true` or `false` | Allows OAuth apps to use an HTTPS client metadata document URL as their client ID. |
| `identity.token_name_length` | `64` | `1` to `64` | Maximum personal token name length in bytes. |
| `identity.issuers[].issuer` | Required when listed | Unique HTTPS or loopback HTTP URL without query or fragment | Exact `iss` claim accepted from an external OIDC issuer. |
| `identity.issuers[].jwks_uri` | Required when listed | HTTPS or loopback HTTP URL | JWKS endpoint URL for verifying the issuer's signing keys. |
| `identity.issuers[].audience` | Required when listed | Nonempty string | Required `aud` claim on tokens from this issuer. |
| `identity.issuers[].emails_verified` | `false` | `true` or `false` | Treats `email` as verified when the token omits `email_verified` (a vouched address can open an existing account before sign-up policy runs; see [outside OIDC issuers](../../server/set-up/accounts.md#roles-and-outside-oidc-issuers)). |
| `identity.issuers[].claims.session` | `sid` | Nonempty claim name | Token claim holding the external session identifier. |
| `identity.issuers[].claims.amr` | `amr` | Nonempty claim name | Token claim holding authentication method references. |
| `identity.issuers[].claims.fresh_methods` | `[]` | Array of qualifying method names (`1` to `64` bytes) | First-factor authentication methods accepted for fresh sign-in proof. |
| `identity.issuers[].claims.fresh_auth_time` | `false` | `true` or `false` | Attests that `auth_time` reflects fresh sign-in time for string methods. |
| `identity.issuers[].claims.fresh_provider_round_trip` | `false` | `true` or `false` | Attests acceptance of provider round trips that may reuse an open session (while off, list only methods that require fresh credential entry). |
| `identity.issuers[].claims.fresh_without_auth_time` | `false` | `true` or `false` | Uses timed `amr` entries alone without `auth_time` (the timestamp must reflect the sign-in and stay fixed on refresh; requires `fresh_methods`, forbids `fresh_auth_time`). |
| `identity.issuers[].claims.name` | `["name"]` | Nonempty JSON path segments | Claim path used to suggest a new account's display name. |
| `identity.issuers[].claims.username` | `["preferred_username"]` | Nonempty JSON path segments | Claim path used to suggest a new account's username. |
| `bot_check.provider` | `none` | `none`, `turnstile`, `hcaptcha` | Challenge provider enforced on password sign-in, sign-up and recovery-link requests (invalid settings log an error and disable bot checks). |
| `bot_check.site_key` | unset | Nonempty site key | Public challenge widget site key (required for `turnstile` and `hcaptcha`). |
| `bot_check.secret_key` | unset | Nonempty secret key | Server verification secret for the configured bot-check provider. |

### Storage

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `storage.blob_store` | `local` | `local` or `s3` | Blob storage backend (`s3` without a bucket or with half a static key refuses store calls). |
| `storage.key_file` | `keys` in `data_directory` | Regular file path (`<= 0600`) | Local master-key JSON file, created on first use; back it up. |
| `storage.path` | unset | Directory path | Local blob directory (unset: `blobs` inside `data_directory`). |
| `storage.root` | `lorebay` | Nonempty prefix | Object key prefix passed to `Root::new` (`ext` is reserved for Hosts). |
| `storage.s3.bucket` | unset | Bucket name | Primary S3 bucket for encrypted file and export objects. |
| `storage.s3.journal_bucket` | unset | Bucket name | Optional S3 bucket with compliance Object Lock (`>= 42d`) for the erasure journal. |
| `storage.s3.endpoint` | unset | HTTP(S) URL | Custom S3-compatible endpoint URL (forces path-style addressing). |
| `storage.s3.region` | environment's region | AWS region name | Region override for S3 requests when not supplied by the environment. |
| `storage.s3.access_key_id` | unset | Access key ID | Static S3 access key ID (must be paired with `secret_access_key`). |
| `storage.s3.secret_access_key` | unset | Secret key | Static S3 secret access key (must be paired with `access_key_id`). |

### Email

With `notifier.adapter` set to `mailgun` or `smtp`, an invalid or missing
class From address logs an error naming the key and disables that class.
Mailgun also requires each class's API key. An invalid provider setting
turns all email off: a Mailgun API URL that breaks the HTTPS or loopback rule
(a malformed URL refuses startup), a missing or invalid SMTP server, or an
incomplete or invalid SMTP credential pair. An invalid
`notifications.unsubscribe_keys` entry disables category unsubscribes.

SMTP requires TLS: port 465 uses implicit TLS; other ports require STARTTLS
(587 by default). A loopback host may use plain text on ports other than 465.
Leave both credentials unset for a server without SMTP authentication. When
set, credentials must be nonempty and contain no control characters; spaces
are allowed. Passwords come from configuration or environment variables, never
command flags. `lorebayd email test --to you@example.com` sends one test
message without opening the database or saving settings. It reports whether
the provider accepted the message, which does not guarantee inbox delivery.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `notifier.adapter` | `none` | `none`, `mailgun` or `smtp` | Outgoing email adapter (`none` leaves notifications Inbox-only). |
| `notifier.security_from` | unset | Email address | Sender address for security emails (password resets, confirmation links). |
| `notifier.security_key` | unset | The sending domain's API key | Email API only, not SMTP: secret key used when sending `security_from` mail. |
| `notifier.transactional_from` | unset | Email address | Sender address for transactional emails. |
| `notifier.transactional_key` | unset | The sending domain's API key | Email API only, not SMTP: secret key used when sending `transactional_from` mail. |
| `notifier.activity_from` | unset | Email address | Sender address for activity digests and summaries. |
| `notifier.activity_key` | unset | The sending domain's API key | Email API only, not SMTP: secret key used when sending `activity_from` mail. |
| `notifier.mailgun_api_url` | `https://api.mailgun.net` | HTTPS or loopback HTTP URL | Base URL of the email API. |
| `notifier.smtp_server` | unset | `host[:port]` | SMTP server; IPv6 addresses use brackets. Default port 587. |
| `notifier.smtp_username` | unset | Secret string | SMTP login name; set together with `smtp_password`. |
| `notifier.smtp_password` | unset | Secret string | SMTP password; set together with `smtp_username`. |
| `notifications.unsubscribe_keys` | `{}` | Map of `0..=255` to base64url keys (`>= 32` bytes) | Unsubscribe signing keys by ID; the highest ID signs new links while all verify. |

### Previews

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `previews.grant_key` | unset | `64` lowercase hex characters | HMAC key for signing preview grant tokens. |
| `previews.grant_key_previous` | unset | `64` lowercase hex characters | Previous preview grant key accepted during key rotation. |
| `previews.renderer_url` | unset | HTTP(S) origin | Origin of the `lorebay-renderer` sidecar (`unset` disables rich previews). |
| `previews.render_source_url` | unset | HTTP(S) origin | Origin the sidecar fetches source bytes from (unset: the Render listener address). |

### HTTP

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `http.trusted_proxies` | `[]` | Array or comma-separated IPs/CIDRs | Proxies and networks whose `X-Forwarded-For` hops identify the client. |
| `http.accept_language_entries` | `10` | `1` to `100` | Maximum `Accept-Language` entries parsed per request. |

### Telemetry

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `telemetry.environment` | `production` | Nonempty string | Deployment environment reported as `deployment.environment.name` in OTLP exports. |
| `telemetry.log_filter` | `info` | `EnvFilter` directives | Tracing filter directives applied to stdout logs and exported spans. |
| `telemetry.log_format` | `json` | `json` or `text` | Format used for stdout logs. |
| `telemetry.otlp_endpoint` | unset | HTTP(S) collector base URL | OTLP/HTTP endpoint for exporting traces and metrics (`unset` disables export). |
| `telemetry.export_every` | `10s` | `1s` to `3650d` | Interval between OTLP exports of buffered telemetry; also how often consumer lag and parked rows are sampled. |
| `telemetry.trace_sample_ratio` | `1.0` | `0` to `1` | Fraction of root traces sampled for OTLP export. |

### Release

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `release` | `{}` | Map of surface name to `true` or `false` | Overrides release gates for Core and Host surfaces (unknown surface names warn and start; Core defaults off: `personal_spaces`; disabling `tokens` disables token creation, revocation and token list items and pauses existing personal tokens). |

### TLS

nginx terminates TLS in front of `lorebayd`; see
[the deployment guides](../../../deploy/README.md).

## Preview renderer

The renderer sidecar (`lorebay-renderer`) loads `.env` from its working
directory, overridden by `LOREBAY_RENDERER__LISTEN_ADDRESS` and
`LOREBAY_RENDERER__<SECTION>__<FIELD>` process variables. Startup refuses every
unknown key and invalid value together and logs the numbers set.

Raise `files.largest_preview` and the renderer's `limits.largest_source`
together, and raise `limits.largest_text_source` too when previews above
`100MB` need text extraction.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `listen_address` | `0.0.0.0:8080` | Socket address | HTTP bind address for the sidecar server. |
| `sandbox.runtime` | `runsc` | `runsc` or `runc` | OCI container runtime (`runc` requires `sandbox.compose_stack` set to `true`). |
| `sandbox.compose_stack` | `false` | `true` or `false` | Permits `runc` for local Compose stacks or CI without `runsc`. |
| `sandbox.image` | `lorebay-renderer:latest` | Container image reference | Image launched as `lorebay-renderer convert` for each sandbox job. |
| `sandbox.docker_host` | `unix:///var/run/docker.sock` | `unix://` or `http://` Docker API URL | Docker Engine API socket or URL used to start and sweep sandboxes. |
| `sandbox.max_concurrent` | `4` | `1` to `100` | Concurrent converter sandboxes per replica (excess requests receive `render.busy`). |
| `sandbox.memory` | `4GiB` | `1GiB` to `64GiB` | Memory limit per sandbox, including its scratch tmpfs. |
| `sandbox.cpus` | `2` | `1` to `64` | CPUs assigned to each sandbox and converter thread pool. |
| `sandbox.processes` | `512` | `64` to `4096` | Maximum processes and threads allowed inside each sandbox. |
| `sandbox.scratch` | `2GiB` | `256MiB` to below `sandbox.memory` | Tmpfs scratch space per sandbox (unset: half of `sandbox.memory`). |
| `sandbox.docker_timeout` | `5s` | `1s` to `60s` | Timeout for startup Docker checks and shutdown sandbox removal. |
| `sandbox.docker_retry` | `1s` | `100ms` to `60s` | Delay before retrying a failed sandbox removal. |
| `sandbox.sweep_every` | `30s` | `1s` to `1h` | Interval between sweeps that remove orphaned sandboxes. |
| `limits.page_time` | `15s` | `1s` to `35s` | Timeout for Chromium to load and screenshot a web page. |
| `limits.probe_time` | `10s` | `1s` to `35s` | Timeout for `ffprobe` when inspecting video or audio media. |
| `limits.source_connect` | `5s` | `1s` to `60s` | Timeout for opening the source fetch connection. |
| `limits.source_read` | `10s` | `1s` to `60s` | Timeout for each read from the render source. |
| `limits.busy_retry_after` | `1s` | `1s` to `60s`, whole seconds | `Retry-After` header returned with `render.busy` responses. |
| `limits.largest_text_source` | `100MB` | `1MB` to `1GB` | Largest source file accepted for an `extract` job. |
| `limits.largest_source` | `40MB` | `1MB` to `1GB` | Largest source file accepted for every other rendition. |
| `limits.largest_output` | `100MB` | `10MB` to `100MB` | Upper bound clamping any requested rendition output limit. |
| `limits.request_body` | `2MiB` | `64KiB` to `16MiB` | Maximum JSON request body accepted by `POST /v1/renders`. |
| `limits.hidden_runs` | `10000` | `1` to `10000` | Maximum hidden-text runs returned in one response. |
| `limits.chunks_at_once` | `4` | `1` to `64` | Streamed rendition chunks buffered for a slow caller. |
| `limits.tool_poll` | `20ms` | `1ms` to `1s` | Poll interval checking whether a sandboxed converter finished. |
| `limits.optional_text_margin` | `2s` | `100ms` to `15s` | Margin reserved before deadline to emit PDF pages without optional text. |
| `output.table_size` | `1MB` | `10KB` to `1500KB` | Maximum bytes of cell text shown in a spreadsheet preview. |
| `output.table_rows` | `200` | `1` to `10000` | Maximum rows shown per spreadsheet sheet. |
| `output.text_size` | `1MB` | `10KB` to `2MB` | Maximum bytes of text shown for a document or slide deck. |
| `output.text_lines` | `5000` | `1` to `50000` | Maximum lines shown for a document or slide deck. |
| `output.listing_entries` | `5000` | `1` to `50000` | Maximum entries listed for an archive preview. |
| `output.listing_paths` | `1MB` | `10KB` to `2500KB` | Maximum path bytes listed for an archive preview. |
| `output.jpeg_quality` | `82` | `1` to `100` | JPEG quality used for rendered video frames. |
| `output.page_side` | `1600` | `320` to `4096` | Long side of rendered PDF or Office pages in pixels. |
| `output.small_page_side` | `1000` | `320` to `output.page_side` | Smaller long side retried when pages exceed their byte bound (unset: smaller of `1000` and `output.page_side`). |
| `output.strip_side` | `160` | `80` to `480` | Long side of page thumbnail strips in pixels. |
| `output.video_width` | `1280` | `320` to `3840` | Maximum width of transcoded video previews in pixels. |
| `output.video_height` | `720` | `240` to `2160` | Maximum height of transcoded video previews in pixels. |
| `output.poster_at` | `1s` | `0s` to `60s` | Timestamp of the frame captured for a video poster still. |
| `output.sprite_frames` | `200` | `1` to `200` | Maximum frames included in a video sprite sheet. |
| `output.sprite_every` | `1s` | `100ms` to `60s` | Minimum interval between frames in a video sprite sheet. |
| `output.min_visible_font_pt` | `3` | `1` to `12` | Smallest PDF font size treated as visible text, in points. |
| `telemetry.environment` | `production` | Nonempty string | Deployment environment reported as `deployment.environment.name` in OTLP exports. |
| `telemetry.log_filter` | `info` | `EnvFilter` directives | Tracing filter directives applied to stdout logs and exported spans. |
| `telemetry.log_format` | `json` | `json` or `text` | Format used for stdout logs. |
| `telemetry.otlp_endpoint` | unset | HTTP(S) collector base URL | OTLP/HTTP endpoint for exporting traces and metrics (`unset` disables export). |
| `telemetry.export_every` | `10s` | `1s` to `3650d` | Interval between OTLP exports of buffered telemetry. |
| `telemetry.trace_sample_ratio` | `1.0` | `0` to `1` | Fraction of root traces sampled for OTLP export. |

## Web

The web settings below control list sizes, live update waits and form delays;
see [the web package README](../../../libs/ts/web/README.md#configuration) for the
remaining `WEB__` environment keys (`API__URL`, `API__PASSWORD_TIMEOUT_MS`,
`BASES__*`, `CONNECT__*`, `DELETED_NOTICE__LIFETIME_SECONDS`,
`LANGUAGE_COOKIE__LIFETIME_SECONDS` and `PROXY__TRUSTED_HOPS`). Durations are
whole numbers with `ms`, `s`, `m`, `h` or `d`, matching the server's
configuration grammar. Empty values are invalid, not unset.

At startup, the web process validates all shared settings, any host schema
declared on `Host.environment`, cross-field relations and every `WEB__` key in
the environment at once. Unknown or invalid `WEB__` keys stop the process and
print one line per problem naming the keys only, never values.

`WEB__API__TIMEOUT` bounds JSON API calls that pass no explicit timeout; live
streams follow the browser's request signal. `WEB__API__PASSWORD_TIMEOUT_MS`
keeps its own name, millisecond unit and `15000` default and applies only to
password saves. `WEB__API__UPLOAD_REPORT_TIMEOUT` applies only to the call that
reports an upload complete. The three timeouts are independent.

The server holds an upload report while it scans an Office file: `25s`, or five
sixths of `capacity.request_timeout` when that is shorter. The web process does
not read the server's request timeout, so the range of
`WEB__API__UPLOAD_REPORT_TIMEOUT` fits its `30s` default.

List sizes and parallel preview and space reads are capped at `100`.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `WEB__API__TIMEOUT` | `10s` | `1s` to `5m` | Wait for JSON API calls that pass no explicit timeout. |
| `WEB__API__UPLOAD_REPORT_TIMEOUT` | `27s` | `25001ms` to `29999ms` | Wait for the call that reports an upload complete. |
| `WEB__LISTS__ROWS` | `20` | `1` to `100` | Rows per page in task, goal, member, outline, results and personal-update lists. |
| `WEB__LISTS__CARDS` | `12` | `1` to `100` | Cards per page in the spaces directory. |
| `WEB__LISTS__KNOWLEDGE_ROWS` | `60` | `1` to `100` | Entries per page in a knowledge library column. |
| `WEB__LISTS__LARGE_ROWS` | `50` | `1` to `100` | Files or search groups per page in Files, rows per page in Inbox (Waiting on you, New for you and All) and displayed rows per page in Audit log. The Feed unseen view caps at `50` even if set higher. |
| `WEB__LISTS__AUDIT_ROWS` | `100` | `1` to `100` | Audit events read per API call. |
| `WEB__LISTS__SPACES_AT_ONCE` | `8` | `1` to `100` | Spaces read at once when loading Feed actor filter menus. |
| `WEB__LISTS__PREVIEW_READS_AT_ONCE` | `8` | `1` to `100` | Preview state reads at once for file tiles that cannot use a rendition grant. |
| `WEB__LISTS__SEARCH_AFTER` | `20` | `1` to `100` | Row count above which a list shows search and filters alongside Display. |
| `WEB__LISTS__RECENT_VISITS` | `5` | `1` to `100` | Recently opened records remembered per person and namespace in Search. |
| `WEB__LIVE__RECONNECT_FIRST` | `1s` | `100ms` to `1h` | First retry delay after a dropped live stream or page read. |
| `WEB__LIVE__RECONNECT_LONGEST` | `30s` | `100ms` to `1h` | Longest retry delay, at least `WEB__LIVE__RECONNECT_FIRST`. |
| `WEB__LIVE__HINT_GAP` | `1s` | `1s` to `1m` | Minimum gap between refreshes per hint kind. Time-sensitive kinds (`inbox`, `display`, `feed`, `access`, `members`, `scope_lost`, `resync`, `open`) cap at `1s`. |
| `WEB__LIVE__RECHECK` | `10s` | `1s` to `5m` | Deadline for rechecking access on a live outline. |
| `WEB__LIVE__SESSION_CHECK` | `30s` | `1s` to `5m` | How often an open web page checks whether its sign-in still works. |
| `WEB__LIVE__PREVIEW_RENEW` | `30s` | `1s` to `5m` | How often an active file viewer renews its preview grants. |
| `WEB__LIVE__CLOCK` | `60s` | `1s` to `1h` | Interval between clock ticks on the live task view. |
| `WEB__FORMS__SEARCH_DELAY` | `180ms` | `1ms` to `10s` | Delay before committing a search query on My agents, the Knowledge page, and the Files page. |
| `WEB__FORMS__TOAST` | `10s` | `1s` to `10m` | Duration for the planned 10-second toast messages, including Undo toasts and ordinary long messages. Separate inline decision windows and default 5-second toasts stay unchanged. |
| `WEB__FORMS__BOT_CHECK_WAIT` | `15s` | `1s` to `5m` | Wait for bot-check script loading and challenge responses. |
| `WEB__FORMS__SEEN_DELAY` | `55ms` | `1ms` to `10s` | Batching delay before sending Feed seen marks. |
| `WEB__FORMS__DECISION_PRESS_DELAY` | `600ms` | `0ms` to `5s` | How long a decision button that has just appeared takes no pointer press, so a second press can't decide the next request. |
| `WEB__FORMS__UPLOAD_REPORT_RETRY` | `60s` | `1s` to `10m` | How long a task's page repeats the report of a file the server is still scanning, counted from the first such answer. |
| `WEB__FORMS__DIFF_CELLS` | `250000` | `1` to `10000000` | Alignment-cell budget before diff views fall back to ordered anchors. |
