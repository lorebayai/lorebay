# lorebay-server

`lorebay-server` builds the server from the OSS crates. Hosts call `Server::builder(config)`
to supply adapters and register routes, MCP tools, jobs, consumers, notifications, problem
codes, purges, migrations and surfaces. `run()` binds the configured listeners and handles
SIGINT and SIGTERM. `ServerBuilder::serve(listeners, shutdown)` takes a caller's shutdown
future and pre-bound `ServerListeners`: Public for `Serve`, Internal for either role, and
Render for `Work`. Omit Public and Render when their role is absent. Both entry points
drain connections and jobs for at most ten seconds before closing the database.
`build().await?` opens stores, migrates, loads identity and returns the Public router without
binding listeners. Server assembly registers notification and personal-context purges before
journal replay, inserts absent `server_setting` defaults while keeping existing values and
timestamps, and backfills missing account digest defaults before directory bootstrap.
It registers health, readiness, discovery, OpenAPI and problem fallback routes, plus
notification consumers and jobs backed by `default_notifier` and `ServerNotificationDirectory`.
The defaults give unlimited quotas, allow everyone to create, and allow admins to take ownerless records.
With `org.bootstrap` on, `finish_write` creates or renames the org and writes an empty batch
when unchanged. A `users_file` needs `users_file_accounts` without a custom `account_store`.
`FileStreams` seal content; `jobs` uses opened parts, `initialize` binds host adapters and `mcp_server_name` defaults to `Lorebay`.

`run()` parses `serve`, `allowlist add|remove <address>`, or
`rotate-signing-key` unless the Host sets `.command(ServerCommand)`.
`try_parse_from` returns clap errors.
`.openapi(document)` registers full logical Host paths under its route prefixes;
documents omit disabled operations and unused schemas. Both `/v1/openapi.json`
URLs describe Public `/v1` alone; Internal `/openapi.json` includes Internal routes.
`.request_kinds(kinds)` registers kinds distinct from Core's and each other; one may change people and show details to the request's parties alone.
`.widget_kinds(kinds)` adds kinds to Home's gallery, each named `<prefix>.<name>`.
`.server_words(ServerWords)` overrides or suppresses Core's words at each
`ServerWordPlace`, such as the Inbox tail; missing entries use Core's words.

Register a host migrator with `.migrations(HostMigrations::of::<M>())` from
`lorebay-database`. `OssMigrator` applies every numbered migration into
`lorebay_migration`; the host's migrator uses its own prefixed history table.
One lock and transaction cover both sets. `OSS_TABLES` protects its tables
from Host column changes, drops and incoming foreign keys, using `ServerError`.
Prior history tables, earlier schemas and unknown OSS versions refuse startup.
`MigrationRefusal` stays in the error chain for Host recovery instructions.

## Usage

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
moon run root:generate-entities-server
moon run root:entities-check-server
```

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `roles` | `["serve", "work"]` | Nonempty list: `serve` opens Public and Internal; `work` opens Render and Internal for health and runs jobs. A server on SQLite runs one process with both roles; one role alone refuses the start, naming `roles`: add the other role, or use Postgres with `jobs.leases` and `live.bus` at `postgres` |
| `internal_listen_address`, `render_listen_address` | None, None | Required by `run`: Internal's, and Render's when roles include `work`; port 0 selects a free port |
| `listen_address` | `127.0.0.1:8080` | Public listener address used by `run` |
| `database_url` | Required | Secret file-backed SQLite or Postgres URL (TCP host or Unix socket) |
| `data_directory` | `data` | Signing keys and local file storage |
| `web_process_url` | None | HTTP(S) upstream origin (default ports normalize) for streamed Public web fallback; unset serves no page, and a Host with none calls `serves_pages(false)` so asks for approval are refused; native health and API/MCP win; Internal/Render never forward |
| `bases.web` | `http://127.0.0.1:8080` | Public web base; omission logs one notice |
| `bases.api`, `bases.mcp` | Web origin + `/api`, `/mcp` | Base of Web API `/v1`, OAuth protocol and issuer; base of each namespace's MCP address, `<base>/<namespace>`, and allowed Origin |
| `bases.previews` | None | Separate-domain base for `/previews/…` paths; omission uses the web base, and sharing another base's origin refuses start. `{token}/still/{width}`, `/display`, `/pages/{n}[/strip]` and `/sprite` serve a grant's images (501 with `previews` off), and `/media`, `/live`, `/tab` and `/tab/renewals` its media, isolated frame and tab (501 with `rich_previews` off) |
| `users_file`, `server_admins`, `resets`, `reach` | None, `[]`, `[]`, `false` | Optional YAML or JSON users file; without one, the default store keeps accounts in the database. `server_admins` lists each username once. Each start joins or promotes them as org admins and demotes no one; a users file must hold each. On database accounts it makes missing accounts, refuses a username another account holds, and prints a setup link on stdout to each admin with no password and no live link; each username in `resets` has that admin's password and sign-ins reset, once. A Host applies `reach` to its Server admins |
| `help_email`, `default_language` | None, `en` | Email address for help, given by discovery to anyone who reaches the server; the web's "Email us" writes to it and isn't shown without it. Any other value refuses start. `default_language` is an offered language that discovery gives, for pages whose browser asks for none; an unoffered one refuses start |
| `org.name`, `org.slug`, `org.bootstrap` | `Our organization`, `team`, `true` | Name and slug of the bootstrap org. On, `bootstrap` creates or renames the org at start; off refuses a users file |
| `capacity.<name>`, `capacity.advanced.<name>` | `database_connections=10` (SQLite `1`), `request_timeout=30s`; advanced `database.write_time=1s`, `database.wait=30s`, `quick_request_timeout=10s`, `body.limit=1MiB`, `body.idle=30s`, `body.time=2m`, `readiness_timeout=3s`, `ipv6_group=64`, `sqlite.check_every=1000` | The pool's size, `1` to `1000`; SQLite takes `1` alone. `request_timeout`, `1s` to `10m`, is the time to answer a page, Web API or agent call once its body has arrived; the transfer of an upload, a download or a live stream isn't counted. The web gives up after 10 seconds and the CLI after 35 whatever it says. `database.write_time`, `100ms` to `5s`, bounds a write's work; SQLite's lock wait, the slow-write log and the waits before a deletion follow it. The plugin's hook gives up after 2.5 seconds, so a value over `1s` can outlast it. Set it alike in every process on one database, stop them all before raising it, and keep `request_timeout` above it, or a confirm link answers a timeout though its email is sent. `database.wait`, `1s` to `10m`, is the longest wait for a connection; `quick_request_timeout` bounds token calls, account changes and marking seen. Both are at most `request_timeout`; unset, each takes the smaller of its default and that. `body.limit`, `64KiB` to `64MiB`, holds where a route sets no limit of its own. `body.idle` is the longest wait for the next part of a body, at most `body.time`, `10s` to `30m` for all of it. `readiness_timeout`, `500ms` to `30s`, is how long `readiness` waits; above `4s`, raise the container's health check too. `ipv6_group`, `48` to `64`, is the leading bits of an IPv6 address that rate limits count as one client; nginx in front keeps /64. `sqlite.check_every`, `100` to `100000`, is the SQLite instructions between two checks of a write's time |
| `identity` | 900s access tokens, 7862400s refresh tokens | Required `hash_key` (64 lowercase hex characters, shared across processes); token lifetimes, sign-in and registration limits. A CLI sign-in ends after 90 days unused. The renewal lifetime is a day longer by default, so that rule decides while access tokens live less than a day; a shorter renewal lifetime ends an unused sign-in sooner |
| `bot_check.provider`, `bot_check.site_key`, `bot_check.secret_key` | `none`, unset keys | `turnstile` and `hcaptcha` both require a site key and secret key. The server logs invalid settings and disables bot checks. |
| `release.<surface>` | Surface default | Overrides for Core and host surfaces. Default-off surfaces include `comments`, `personal_spaces` and `overview`; turn off rich previews with `release.rich_previews = false`. With `release.pins = false` pin routes answer `501 server.feature_unsupported` and discovery and OpenAPI omit them. Unknown names are ignored and logged |
| `audit` | `false` | On keeps an audit log for every org; a Personal namespace keeps none |
| `live.bus`, `live.replay_seconds`, `live.replay_margin_ms`, `live.advanced.<name>` | `in_process`, `30`, `2000` | `in_process` or `postgres`; share `postgres` across processes on one Postgres database; single-role Postgres with `in_process` refuses start, naming `live.bus`. The `replay_*` keys bound what a page's stream is sent from before it opened, and the `advanced` keys pace a page's reloads, access checks and followed records ([live](../live/README.md#configuration)) |
| `history.<name>`, `history.advanced.<name>` | `changes=90d`, `audit_log=400d`, `catch_up=14d`; advanced `write_replay=30d`, `email_records=90d`, `ended_sign_ins=30d`, `ended_sessions=30d`, `unused_devices=400d`, `old_setup_links=30d`, `short_code_rest=180d`, `deletion_late.first=30m`, `deletion_late.urgent=12h` | How long records are kept. A shorter `changes`, `audit_log`, `catch_up`, `ended_sign_ins`, `ended_sessions`, `unused_devices` or `old_setup_links` deletes the older rows for good at the next cleanup; `write_replay`, `email_records` and `short_code_rest` hold for what is written from then on. `changes` (events and Inbox updates), `audit_log`, `ended_sessions` and `old_setup_links` take `1d` or more, `email_records` `30d` or more, `unused_devices` `400d` or more (an unused session is kept 400 days and `ended_sessions` more), `ended_sign_ins` `1s` to `3650d`, and `write_replay`, how long an `Idempotency-Key`'s outcome is kept, `1d` to `365d`. `catch_up`, what catch-up shows as new, is at most `changes`, and `short_code_rest`, how long a new update's short code stays held, at least `changes`; unset, `catch_up` takes the smaller of `14d` and `changes`, and `short_code_rest` the larger of `180d` and `changes`. `deletion_late.first`, `5m` to `2h`, and `.urgent`, `3h` to `48h`, are how far past due an hour-class and a day-class deletion is logged |
| `jobs.leases`, `timers.digest` | `in_process`, `24h` | `in_process` serves one process with both roles. `postgres` needs a Postgres `database_url`. Several processes on one Postgres database, split by role or each with both, need `postgres` in every process. One role alone on Postgres with `in_process` refuses the start, naming `jobs.leases`. Several with both roles start without it, since a process can't see the others, but each then runs every leased job itself. `timers.digest`, `1s` to `3650d`, is the time between digests |
| `agents.<name>`, `agents.advanced.<name>` | `writes_per_minute=60`, `sign_ins_per_person=25`, `disconnect_unused_after=90d`; advanced `flag_unused_after=45d`, `sign_in_starts_per_hour=20`, `chats_per_sign_in=128`, `ended_shown_for=30d`, `unused_app_after=7d`, `use_saved_every=1m`, `start_tasks_considered=200`, `waiting_considered=100`, `checkpoint_preview=20000` | `writes_per_minute`, 1 to 10,000, is the writes an agent makes in a minute before it waits. `sign_ins_per_person`, live sign-ins per account in a tenant, and `sign_in_starts_per_hour`, new ones per account, take 1 to 1,000. An unused sign-in is flagged after `flag_unused_after` and disconnected after `disconnect_unused_after`, `2s` to `3650d`; the flag is earlier, half of it when unset. A sign-in keeps an agent for `chats_per_sign_in` chats, 8 to 10,000. `ended_shown_for`, how long an ended sign-in is listed, is at most `history.advanced.ended_sign_ins`, and that when unset. An app that never had a sign-in stays registered `unused_app_after`. `use_saved_every` is how often a sign-in's last use is saved, never used above half of either unused time; a failed save never fails the call. A session start picks its tasks from `start_tasks_considered` of them and its waiting requests from `waiting_considered`, 10 to 1,000 each. An agent's read of a task with its outline gives `checkpoint_preview` characters of checkpoints, 2,000 to 100,000. Durations without a range take `1s` to `3650d` |
| `http`, `telemetry`, `storage` | Each crate's defaults | HTTP proxies, telemetry, and storage's key file (under the data directory by default), object root and S3 settings |
| `notifier`, `notifications`, `previews` | Empty | Owning crate's config (`notifications`/`unsubscribe`/`inbox` on; `/v1/me/notification-settings` checks auth before email; `/inbox` & `{update}` `web_api`+`inbox`, counts & mark-read Internal, Public 404; `previews.grant_key`/`previews.grant_key_previous` take 64 lowercase hex chars, unset logs when `previews` is on and refuses grants with 500 and preview images with 403, invalid refuses start; `previews.renderer_url` is the renderer sidecar's origin, and `previews.render_source_url` the one it reads files from (default: the Render listener; a sidecar in its own container needs a `render_listen_address` it can reach and this key); `previews.tab_renewed_every` (`30s`, from `1s` to `59s`) is how often an open tab page renews its grant, which lasts 1 minute) |
| `tasks.<name>`, `tasks.advanced.<name>` | `claim_lease=30m`, `lapse=24h`, `quiet=4h`, `done_shown_for=7d`; advanced `quiet_early=30m`, `quiet_factor=2`, `quiet_samples=5`, `stalled_after=24h`, `goals_done_shown_for=30d`, `goal_items_shown=20`, `links_per_task=100`, `outline_changes=500` | Durations from `1s` to `3650d`, but `stalled_after` from `1h` to `30d` and `goals_done_shown_for` from `1d` to `365d`; counts from 1, but `quiet_factor` to 20, `quiet_samples` and `goal_items_shown` to 100, `links_per_task` to 1,000, and `outline_changes` from 10 to 5,000. `claim_lease` and `quiet` are at most `lapse`, `quiet_early` at most `quiet`; unset, each takes the smaller of its default and that. The plugin renews a claim every 5 minutes, so a shorter `claim_lease` lapses while its agent works |
| `requests.<name>`, `requests.advanced.<name>` | `remind_after=4h`, `undo=10s`; advanced `typical_wait.history=90d`, `typical_wait.until_known=2h`, `typical_wait.samples=10`, `reminder_factor=2`, `answered_shown_for=90d`, `answered_shown=5`, `collapse_after=5` | `remind_after` from `1s` to `3650d`, `undo` from `1s` to `60s`, `history` from `1d` to `365d`, `until_known` from `1m` to `7d`, `answered_shown_for` from `1d` to `3650d`; `samples` from 1 to 1,000, `reminder_factor` from 1 to 20, `answered_shown` and `collapse_after` from 1 to 100. `collapse_after` is the number of open requests past which an agent's count is given |
| `core.agent_activity_saved_every`, `core.check_findings_shown`, `core.kept_slugs_max`, `core.exports_at_once`, `core.export_record_kept`, `core.subtasks_named`, `core.passage_lines_named`, `core.other_agent_tasks_named`, `core.upload_store_lifetime`, `core.file_purge_step_rows`, `core.purge_batch_rows`, `core.news_tasks_shown`, `core.news_headlines_shown`, `core.news_at_start_covers`, `core.news_after_pause`, `core.news_tasks_read` | `1m`, `20`, `10`, `2`, `30d`, `10`, `10`, `5`, `1h`, `250`, `1000`, `5`, `3`, `3d`, `10m`, `200` | Least time between saves of an agent's last call, a duration from `1s` to `1h`: a task can show "agent silent" up to that much early, it is never used above half of `tasks.advanced.stalled_after`, and a failed save never fails the call. Entries of finding history each goal check shows, newest first; a run of failures counts as one. Old addresses a namespace keeps, past which a change to a new one is refused. Those two are positive whole numbers. Exports one process builds side by side, each of a different namespace, from `1` to `16`. How long an export's record outlasts its file and contents index, so its starter can still learn that it expired, was voided or failed, a duration from `1s` to `3650d`; deleting the account, organization or space removes it sooner. Sub-tasks an agent's read of a task names before it counts the rest, from `1` to `100`. Matching lines a refused ambiguous passage quote names before it counts the rest, from `1` to `100`. Tasks of a person's other agents a session start names before it counts the rest, from `1` to `100`. How long a started file upload and its address last, a duration from `1s` to `24h`; a file not reported by then is uploaded again. Files or versions one step of a deletion reads, from `1` to one below the batch size. Rows of Home one step of a space's or record's deletion takes, and the most rows one step takes for files, from `2` to `1000`. The last five bound what an agent is told of others' work in a space. Tasks named before the rest are counted, from `1` to `5`. Checkpoint headlines in one task's line, from `1` to `10`. How far a session start reaches back, a duration from `1h` to `30d`. The time without a call after which a tool answer covers every task, from `1m` to `24h`. Tasks one read looks at, from `10` to `1000` |

Public answers 404 to `…/preview[/text|/listing]` and
`…/preview-grants[/renewals]`; Public `/previews/…` carries no `exit_code`.

`ServerConfig::load` and `check(&mut Group)` report all; start logs numbers set.
Builder entry points refuse non-HTTPS bases outside loopback, unreserved first
segments and overlapping bases (except root web) before directory or database effects.
Duplicate job or lease keys among known jobs are refused before setup; collisions
with the purge job or orphan scan are checked after the store opens.
`release.<surface>` takes `true` or `false`, quoted or not, from JSON, dotenv or the environment; other values refuse loading with the full key.
`.release(&[Surface("host_surface")])` adds host surfaces, on by default. `.catalogs(…)` adds a Host's messages.
Core defaults remain fixed; config overrides apply to both tables. Routes and jobs read `lorebay_types::Released` from state or `Parts`.

`HostRoute.listener` selects `Public` or `Internal`; unsigned Public `/v1/` entries also
answer on Internal. Namespaced paths use `/v1/namespaces/{namespace}/<prefix>` off reserved
Core areas. `surface` gates the router; `method_surfaces` gates individual methods and paths.
Unset limits are `capacity`'s; `Unbounded` stays. Unsigned closed gates
answer 501 `server.feature_unsupported` (`exit_code: 7`) after bearer verification and before
method/media/body checks. Signed callbacks stay on their declared listener, read within body
limits, then check the signature before either gate, returning its 401 as is. `internal_only`
requires `apply_problems` and `Listener::Internal`, and cannot be surfaced. Health stays ungated.
Internal sign-in, CLI sign-in and consent routes omit `exit_code`, 501 included.
`HostRoute.confirm_link_page` can choose the web path for an emailed confirm link; `second_step` admits sessions held at that step.
