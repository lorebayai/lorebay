# Server and web

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

## Server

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
| `operator.body_limit` | `100000` | `1` or more | Maximum characters accepted in the message body file. |
| `operator.text_limit` | `1024` | `1` to `1024` | Maximum characters accepted in `--by`, `--subject` and each `--proof` flag on operator commands. |
| `operator.reason_limit` | `2048` | `1` to `2048` | Maximum characters accepted in `--reason` on operator commands. |
| `database_url` | Required | Secret `sqlite:` or `postgres://` URL | Persistent SQLite path or Postgres connection URL (TCP host or Unix socket). |
| `roles` | `["serve", "work"]` | Nonempty subset of `serve`, `work` | Process roles (`serve` opens Public and Internal; `work` opens Render and Internal and runs jobs; single-role needs Postgres with `jobs.leases` and `live.bus` set to `postgres`). |
| `listen_address` | `127.0.0.1:8080` | Socket address | Public HTTP listener address (port `0` selects a free port). |
| `internal_listen_address` | Required for `run` | Socket address | Internal listener address required by `lorebayd` and readiness probes. |
| `render_listen_address` | Required for `work` | Socket address | Render source listener address required when `roles` includes `work`. |
| `data_directory` | `data` | Nonempty path | Directory created with mode `0700` for signing keys and local files. |
| `jobs.leases` | `in_process` | `in_process` or `postgres` | Job lease backend (processes sharing a Postgres database must all use `postgres`). |
| `live.bus` | `in_process` | `in_process` or `postgres` | Live hint bus backend (processes sharing a Postgres database must all use `postgres`). |
| `bases.web` | `http://127.0.0.1:8080` | HTTPS or loopback HTTP URL | Canonical public web origin. |
| `bases.api` | `http://127.0.0.1:8080/api` | HTTPS or loopback HTTP URL | Canonical Web API `/v1` and OAuth base (unset: `bases.web` origin + `/api`). |
| `bases.mcp` | `http://127.0.0.1:8080/mcp` | HTTPS or loopback HTTP URL | Base of each namespace's MCP endpoint (unset: `bases.web` origin + `/mcp`). |
| `bases.previews` | unset | HTTPS or loopback HTTP URL on its own origin | Optional separate-domain base for `/previews/...` paths. |
| `web_process_url` | unset | HTTP(S) origin | Upstream origin of the `@lorebay/app` web process for Public page fallback (unset serves no pages, so agents' asks for approval are refused). |
| `help_email` | unset | Email address | Support address returned in discovery and shown as "Email us". |
| `docs_url` | `https://docs.lorebay.ai` | Absolute HTTP(S) URL with a host, or empty | User manual address returned in discovery and used by the agent introduction. Empty returns discovery `null` and omits the agent manual line; invalid nonempty values refuse startup. |
| `default_language` | `en` | Offered language tag | Language offered to browsers whose `Accept-Language` matches none. |
| `org.name` | `Our organization` | `1` to `texts.advanced.name` characters | Bootstrap organization display name (a changed value renames it at startup). |
| `org.slug` | `team` | `1` to `63` lowercase ASCII letters, digits or hyphens | Bootstrap organization slug (cannot be reserved, 1–2 chars, or UUID-shaped). |
| `org.bootstrap` | `true` | `true` or `false` | Creates or renames the bootstrap organization at startup (`false` refuses `users_file`). |
| `users_file` | unset | File path | Optional YAML or JSON users file; when unset, accounts live in the database. |
| `server_admins[].name` | Required when listed | Nonempty string without outer spaces | Display name of a Server admin promoted on every start. |
| `server_admins[].username` | Required when listed | Unique nonempty string without outer spaces | Username of a Server admin promoted on every start. |
| `resets` | `[]` | Array or comma-separated usernames | Server admin usernames whose password and sign-ins reset once on the next start. |
| `reach` | `false` | `true` or `false` | Grants Server admins reach into every space on the Host. |
| `audit` | `false` | `true` or `false` | Enables organization audit logging (Personal namespaces keep none). |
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
| `previews.grant_key` | unset | `64` lowercase hex characters | HMAC key for signing preview grant tokens. |
| `previews.grant_key_previous` | unset | `64` lowercase hex characters | Previous preview grant key accepted during key rotation. |
| `previews.renderer_url` | unset | HTTP(S) origin | Origin of the `lorebay-renderer` sidecar (`unset` disables rich previews). |
| `previews.render_source_url` | unset | HTTP(S) origin | Origin the sidecar fetches source bytes from (unset: the Render listener address). |
| `http.trusted_proxies` | `[]` | Array or comma-separated IPs/CIDRs | Proxies and networks whose `X-Forwarded-For` hops identify the client. |
| `http.accept_language_entries` | `10` | `1` to `100` | Maximum `Accept-Language` entries parsed per request. |
| `telemetry.environment` | `production` | Nonempty string | Deployment environment reported as `deployment.environment.name` in OTLP exports. |
| `telemetry.log_filter` | `info` | `EnvFilter` directives | Tracing filter directives applied to stdout logs and exported spans. |
| `telemetry.log_format` | `json` | `json` or `text` | Format used for stdout logs. |
| `telemetry.otlp_endpoint` | unset | HTTP(S) collector base URL | OTLP/HTTP endpoint for exporting traces and metrics (`unset` disables export). |
| `telemetry.export_every` | `10s` | `1s` to `3650d` | Interval between OTLP exports of buffered telemetry; also how often consumer lag and parked rows are sampled. |
| `telemetry.trace_sample_ratio` | `1.0` | `0` to `1` | Fraction of root traces sampled for OTLP export. |
| `release` | `{}` | Map of surface name to `true` or `false` | Overrides release gates for Core and Host surfaces (unknown surface names warn and start; Core defaults off: `personal_spaces`; disabling `tokens` disables token creation, revocation and token list items and pauses existing personal tokens). |

## Web process

The web process reads these; see [Web](configuration.md#web).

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
