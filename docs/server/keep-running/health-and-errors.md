# Monitoring and operations

Monitor Lorebay using `/healthz`, `/readyz`, structured stdout logs, and
optional OTLP/HTTP export.

## Check health and status

```bash
# Native readiness CLI probe (exits 0 on HTTP 200, 1 otherwise)
runuser -u lorebay -- /opt/lorebay/lorebayd readiness --config /etc/lorebay/lorebayd.json

# Docker Compose readiness CLI probe
docker compose --env-file /srv/lorebay/server/lorebay.env -f /srv/lorebay/server/release/deploy/docker/compose.yml exec lorebayd \
  /usr/local/bin/lorebayd readiness --config /etc/lorebay/lorebayd.json

# Public HTTPS readiness check
curl https://lorebay.example.com/readyz

# Native services and logs
systemctl status lorebay lorebay-web nginx
journalctl -u lorebay -u lorebay-web

# Docker Compose services and logs
docker compose --env-file /srv/lorebay/server/lorebay.env -f /srv/lorebay/server/release/deploy/docker/compose.yml ps
docker compose --env-file /srv/lorebay/server/lorebay.env -f /srv/lorebay/server/release/deploy/docker/compose.yml logs
```

- `GET /healthz` and `GET /readyz` return `{"status":"ok"}` (`200`) when
  healthy/ready. `/readyz` returns `503` while shutting down or unready.
- Health routes bypass ordinary connection and request admission layers and use
  the reserved sixteenth of `capacity.connections_at_once` on Public and
  Internal listeners.
- `readiness` probes `http://<internal_listen_address>/readyz` (substituting
  loopback for a wildcard bind such as Compose's `0.0.0.0:8081`) and waits up
  to `capacity.advanced.readiness_timeout` (default `3s`, `500ms`–`30s`). Above
  `4s`, raise the container health check timeout too.
- On a held database after restore, health probes pass while application
  requests return `503 server.restored`. See [Backup and restore](back-up-and-restore.md).

## Logs

Configure structured logs in `telemetry.*` (see
[Telemetry configuration](../../reference/server-owners/configuration.md#telemetry)):

- `telemetry.log_filter` (default `info`): tracing filter for logs and spans.
- `telemetry.log_format` (default `json`): `json` or `text`.

JSON log lines emitted inside an active, sampled OpenTelemetry span include
top-level `trace_id` and `span_id` fields so operators can jump directly to
`/v1/traces`.

Process lifecycle and panic logs:

- Startup emits one `starting` summary line with `version`, `roles`,
  `database` (`sqlite` or `postgres`), `blob_store` (`local` or `s3`),
  `live_bus`, `leases`, `otlp` and `renderer` (adapter kinds and booleans only,
  never URLs or keys).
- Startup database migrations emit a `migrations finished` line with
  `duration_ms` and `backend` (`sqlite` or `postgres`).
- Shutdown emits a `stopped` line with `drain_ms` (whole milliseconds from
  shutdown start) and `deadline_reached` (`true` if connections or jobs hit the
  shutdown deadline).
- Refused credentials or rate limits (`429` responses and device-flow
  `slow_down`) in sign-in, OAuth token, device-code, and step-up flows emit a
  `WARN` `auth refused` line with `http_request_id` (when present), `flow`, and
  `outcome` (never logins, passwords, tokens, codes, or email addresses).
- Unhandled panics emit an `ERROR` `panic` line with `location` and `thread`
  only, never the panic payload.

HTTP requests, except `/healthz` and `/readyz`, emit a `request finished`
summary with `http_request_id`, `method`, `http.route`, `status`, `duration_ms`,
`listener`, `error_code` for problem responses, `error` (the failed operation
and its cause) on `ERROR` lines, and `trace_id`/`span_id` when the request span
has a sampled OpenTelemetry context. `request finished` logs at `WARN` on `503`
or when `duration_ms` exceeds half the request's deadline, `ERROR` on other
`5xx` statuses except `501` (with no separate `ERROR` line for that request),
and `INFO` otherwise; problem refusals log at `DEBUG` (`request refused`). MCP
tool failures and slow calls exceeding half the request's deadline log `WARN`
with `http_request_id`, `tool`, `duration_ms`, and `outcome` (never tool
arguments).

Request correlation uses `X-Request-Id`:

- nginx overwrites `X-Request-Id` with `$request_id` on every `proxy_pass`
  location and records `$request_id` in `lorebay_redacted`.
- `lorebayd` keeps an inbound `X-Request-Id` only when it parses as a UUID on
  the Internal listener or from a Public peer in `http.trusted_proxies` (never
  on Render); otherwise it generates a UUIDv7. Every observed response echoes
  `X-Request-Id`.
- `WebProxy` replaces any inbound `X-Request-Id` with the request's ID before
  forwarding to the BFF, and the BFF forwards it to the Internal API.
- BFF `500`, `502`, and `503` responses emit one JSON line (`level`, `message`,
  `http_request_id`, `status`, `code`, `cause` with `name`/`code` only).

Structured telemetry omits secrets, passwords, tokens and raw configs, and
filters out `rmcp` payload fields (`result`, `request`, `message`,
`notification`, `evt`). However, **raw stdout is not always secret-free**: on
database-account admin setup or reset, `lorebayd` prints the live setup URL
directly to stdout (captured in `journalctl` or container logs). Restrict access
to service output and redact it before sharing.

On nginx, the shipped `lorebay_redacted` format omits query strings and preview
tokens under `/previews/`; custom `bases.previews` prefixes need matching
redaction rules in [nginx.conf.in](../../../deploy/common/nginx.conf.in). Only Docker
Compose suppresses loopback `GET /readyz` from nginx access logs.

## OpenTelemetry

Set `telemetry.otlp_endpoint` to a collector base URL (export is disabled when
unset). `lorebay-telemetry` sends OTLP/HTTP binary spans to `/v1/traces` and
metrics to `/v1/metrics` every `telemetry.export_every` (default `10s`,
`1s`–`3650d`), and samples root traces with `TraceIdRatioBased` at
`telemetry.trace_sample_ratio` (default `1.0`, `0`–`1`). Resource attributes are
`service.name=lorebayd`, `service.version`,
`deployment.environment.name` (from `telemetry.environment`, default
`production`), and a per-process UUIDv7 `service.instance.id` shared by traces
and metrics. The renderer sidecar exports the same way with
`service.name=lorebay-renderer` when its `telemetry.otlp_endpoint` is set.

| Metric | Type | Scope / attributes | Meaning |
| --- | --- | --- | --- |
| `http.server.request.duration` | Histogram (`s`) | `lorebay-http`, `http.request.method`, `http.route`, `http.response.status_code`, `listener`, `error.type` on 5xx | Time to the response head, with explicit HTTP second-based buckets. Routes use templates, `_web` for proxied pages or `_unmatched`; unknown methods use `_OTHER`. |
| `http.server.active_requests` | UpDownCounter (`{request}`) | `lorebay-http`, `http.request.method`, `listener` | Requests waiting for response heads, excluding health probes. |
| `lorebay.http.active_connections` | UpDownCounter (`{connection}`) | `lorebay-http`, `listener` | Accepted HTTP connections until their tasks finish. |
| `lorebay.http.admission.rejected` | Counter (`{request}`) | `lorebay-http`, `listener`, `key` | Requests or connections rejected by admission control (`capacity.requests_at_once` or `capacity.connections_at_once`). |
| `lorebay.rate_limit.decisions` | Counter (`{decision}`) | `lorebay-auth`, `bucket`, `decision` | Auth rate-limit decisions (`decision`: `allowed`, `limited`, or `unavailable`), counting every `hit` answer and `check` answers that refuse. |
| `lorebay.auth.events` | Counter (`{event}`) | `lorebay-auth`, `flow`, `outcome` | Auth flow outcomes (`flow`: `sign_in`, `oauth_token`, `device_code`, `step_up`, `bot_check`, `session_end`, or `caller_auth`; `outcome`: `ok`, `invalid_credentials`, `rate_limited`, `denied`, or `expired`). |
| `lorebay.web_proxy.duration` | Histogram (`s`) | `lorebay-server` | Time to the web upstream response head (or failure), with explicit HTTP second-based buckets. |
| `lorebay.web_proxy.errors` | Counter | `lorebay-server` | Web proxy upstream request failures. |
| `lorebay.mcp.tool.calls` | Counter | `lorebay-mcp`, `tool`, `outcome` | MCP `call_tool` calls; `tool` is the registered name or `_unknown`, and `outcome` is `ok`, `client_error`, `auth_error`, `timeout`, `internal_error`, or `unsupported`. |
| `lorebay.mcp.tool.duration` | Histogram (`s`) | `lorebay-mcp`, `tool`, `outcome` | MCP `call_tool` duration, with explicit long-running second-based buckets. |
| `lorebay.live.streams.active` | UpDownCounter | `lorebay-live` | Currently open live streams. |
| `lorebay.live.streams.closed` | Counter | `lorebay-live`, `end_reason` | Closed live streams (`scope_lost`, `shutdown`, `token_expired`, or `client_closed`). |
| `lorebay.live.mailbox.resyncs` | Counter | `lorebay-live`, `reason` | Stream mailbox resync causes: `overflow` (100-hint queue cap), `lag` (broadcast lag), or `gap` (Postgres reconnect, unreadable notification, opening past the replay window, or display-revision recovery). |
| `lorebay.live.bus.disconnects` | Counter | `lorebay-live` | PostgreSQL `LISTEN` connection drops before reconnect. |
| `lorebay.live.outbox.drain.duration` | Histogram (`s`) | `lorebay-live` | Time per outbox drain batch that hands off hints, with explicit long-running second-based buckets. |
| `lorebay.db.write.slow` | Counter | `lorebay-database` | Write open past half of `database.write_time` (also logs warning with `open_ms`, `begin_ms`). |
| `lorebay.db.write.duration` | Histogram (`s`) | `lorebay-database`, `backend`, `pool` | Time an opened write transaction stayed open, with explicit database second-based buckets. |
| `lorebay.db.write.begin_wait` | Histogram (`s`) | `lorebay-database`, `backend`, `pool` | Wait for a database connection and SQLite write lock before a write starts, with explicit database second-based buckets. |
| `lorebay.db.write.errors` | Counter | `lorebay-database`, `backend`, `pool`, `kind` | Write failures (`kind`: `timeout`, `busy`, `deadlock`, or `other`), excluding domain refusals. |
| `lorebay.db.pool.connections` | ObservableGauge (`{connection}`) | `lorebay-database`, `backend`, `pool`, `state` | Active and idle pool connections (`state`: `active` or `idle`), including file-backed SQLite's `durable` pool. |
| `lorebay.storage.purge.overdue` | Counter | `lorebay-storage`, `class` | Overdue purge target (also logs error `purge target overdue` with `class`, `purge_id`, `overdue_seconds`). |
| `lorebay.storage.operation.duration` | Histogram (`s`) | `lorebay-storage`, `backend`, `operation` | Blob store call duration (`read` covers opening the stream), with explicit HTTP second-based buckets (`backend` is `local` or `s3`). |
| `lorebay.storage.operation.errors` | Counter | `lorebay-storage`, `backend`, `operation`, `error_kind` | Blob store errors, excluding `NotFound`, `AlreadyExists`, and `Conflict`. |
| `lorebay.storage.orphan_scan.objects` | Counter | `lorebay-storage`, `result` | Objects handled by completed `OrphanScan` runs (`deleted` or `kept`). |
| `lorebay.storage.orphan_scan.duration` | Histogram (`s`) | `lorebay-storage` | Completed `OrphanScan` run duration, with explicit long-running second-based buckets. |
| `lorebay.exports.builds` | Counter | `lorebay-core`, `outcome` | Export build attempts (`ok`, `skipped`, `failed`, or `panicked`). |
| `lorebay.exports.build.duration` | Histogram (`s`) | `lorebay-core`, `outcome` | Export build duration, with explicit long-running second-based buckets. |
| `lorebay.previews.attempts` | Counter | `lorebay-core`, `outcome` | Preview dispatch attempts (`ok`, `stopped`, `skipped`, `scan_refused`, `busy`, `failed`, `locked`, `over_bound`, `refused`, `source_too_large`, or `unreached`). |
| `lorebay.previews.attempt.duration` | Histogram (`s`) | `lorebay-core`, `outcome` | Preview dispatch attempt duration, with explicit long-running second-based buckets. |
| `lorebay.files.scans` | Counter | `lorebay-core`, `outcome` | Upload file scans (`clean`, `secret`, or `cannot_scan`). |
| `lorebay.files.scan.duration` | Histogram (`s`) | `lorebay-core`, `outcome` | Upload file scan duration, with explicit HTTP second-based buckets. |
| `lorebay.renderer.renders` | Counter | `lorebay-renderer`, `preview_kind`, `rendition_kind`, `outcome` | Sidecar render requests (`ok`, `busy`, `timeout`, `unrenderable`, `password_protected`, `source_failed`, `sandbox_failed`, `no_sandbox`, `shutting_down`, `text_changed`, or `cut`). |
| `lorebay.renderer.duration` | Histogram (`s`) | `lorebay-renderer`, `preview_kind`, `rendition_kind`, `outcome` | Sidecar render duration through stream end, with explicit long-running second-based buckets. |
| `lorebay.renderer.sandboxes.active` | UpDownCounter | `lorebay-renderer` | Currently active sandbox containers until removal completes. |
| `lorebay.renderer.orphans_removed` | Counter | `lorebay-renderer` | Orphaned sandbox containers removed by the sweeper. |
| `lorebay.notifications.deliveries.oldest_pending_age` | Gauge (`s`) | `lorebay-notifications`, `lane` (`priority`, `standard`) | Age of oldest due pending notification delivery. |
| `lorebay.notifications.deliveries.outcomes` | Counter | `lorebay-notifications`, `state`, `reason` | Notification delivery outcomes. |
| `lorebay.notifications.provider.duration` | Histogram (`s`) | `lorebay-notifications`, `class`, `outcome` | Outbound email provider send duration (`outcome`: `sent`, `retry`, or `failed`), with explicit HTTP second-based buckets. |
| `lorebay.notifications.pending` | Gauge (`{delivery}`) | `lorebay-notifications`, `lane` (`priority`, `standard`) | Due pending notification deliveries per lane. |
| `lorebay.jobs.restarts` | Counter | `lorebay-jobs`, `job`, `reason` | Job restarts before shutdown (`reason`: `failed`, `returned`, `stalled`, or `panicked`). |
| `lorebay.jobs.ticks` | Counter | `lorebay-jobs`, `job`, `outcome` | Periodic job ticks (`outcome`: `ok` or `error`). |
| `lorebay.jobs.stalls` | Counter | `lorebay-jobs`, `job` | Job steps cancelled after exceeding `capacity.advanced.job_step_time`. |
| `lorebay.jobs.lease_losses` | Counter | `lorebay-jobs`, `job` | Leased job runs cut off by session loss or missing advisory lock on release. |
| `lorebay.jobs.step.duration` | Histogram (`s`) | `lorebay-jobs`, `job` | Completed `JobContext::step` duration, with explicit long-running second-based buckets. |
| `lorebay.jobs.last_success_age` | ObservableGauge (`s`) | `lorebay-jobs`, `job` | Seconds since the last `ok` periodic tick (or loop start before the first success) while the loop runs. |
| `lorebay.events.consumer.applied` | Counter | `lorebay-core`, `consumer` | Events committed by a log consumer. |
| `lorebay.events.consumer.batch.duration` | Histogram (`s`) | `lorebay-core`, `consumer` | Log consumer batch, retry, or replay read-and-write duration on commit, with explicit long-running second-based buckets. |
| `lorebay.events.consumer.lag` | ObservableGauge (`s`) | `lorebay-core`, `consumer` | Age of the oldest committed event a log consumer has not applied (`0` when caught up). |
| `lorebay.events.consumer.parked` | ObservableGauge (`{event}`) | `lorebay-core`, `consumer` | Unapplied parked events per log consumer. |

Metric attributes are limited to the keys in the table above; no metric carries
tenant, account, person, agent, space, task, or request IDs, tokens, client
addresses, or URLs.

## Golden signals and alerts

Starter queries and alert thresholds for the metrics above (no bundled vendor
dashboards or alert files; adapt queries to your OTLP backend):

| Signal | Metric | Starter query or alert |
| --- | --- | --- |
| Latency | `http.server.request.duration` | p50/p99 per `http.route`, **filtered to `http.response.status_code` < 500**, so fast failures do not hide slow successes; watch `5xx` latency separately. |
| Latency | `lorebay.mcp.tool.duration`, `lorebay.db.write.duration` | p99 per `tool` with `outcome` = `ok`; p99 write time per `pool`. |
| Traffic | `http.server.request.duration` (count), `lorebay.mcp.tool.calls` | Rate per `listener` and `http.route`; rate per `tool`. |
| Errors | `http.server.request.duration` (count) | Error ratio = `5xx` except `501` over all requests. Multi-window burn-rate against your SLO (example 99.9% over 30 days): page when both 1h and 5m burn faster than 14.4×, or both 6h and 30m faster than 6×; ticket when both 3d and 6h burn faster than 1×. |
| Errors | `lorebay.mcp.tool.calls`, `lorebay.renderer.renders` | Share of non-`ok` `outcome` in the total. Watch operational failures (`timeout`, `internal_error`; `sandbox_failed`, `no_sandbox`, `source_failed`) apart from caller refusals. |
| Errors | `lorebay.db.write.errors`, `lorebay.storage.operation.errors` | Error rate per `kind` or `error_kind`, or as a ratio over the count of `lorebay.db.write.duration` or `lorebay.storage.operation.duration`. |
| Errors | `lorebay.notifications.deliveries.outcomes` | Alert on any `state` = `failed` with `reason` = `expired`; watch sustained `failed` or `retried` rates (`skipped` is normal). |
| Saturation | `lorebay.http.active_connections`, `http.server.active_requests`, `lorebay.http.admission.rejected` | Connections against `capacity.connections_at_once` per `listener`, requests against `capacity.requests_at_once` per process; any rejection. |
| Saturation | `lorebay.db.pool.connections`, `lorebay.db.write.begin_wait` | `active` near `capacity.database_connections` with `idle` at `0`; rising p99 begin wait. |
| Saturation | `lorebay.events.consumer.lag`, `lorebay.events.consumer.parked` | Lag rising over several samples; parked above `0`. |
| Saturation | `lorebay.jobs.last_success_age` | Several times the job's interval. |
| Saturation | `lorebay.notifications.deliveries.oldest_pending_age` | Above `60s` for 5 minutes on `lane` = `priority`, or above `3600s` for 15 minutes on `lane` = `standard`. |
| Saturation | `lorebay.renderer.sandboxes.active` | At `sandbox.max_concurrent` (requests then receive `503 render.busy`). |

### Log-level contract

See [Logs](#logs) for field details, `X-Request-Id` propagation, and filters:

- `ERROR`: an operator must act (a `5xx` other than `501` or `503`, unhandled
  panics, overdue purge targets).
- `WARN`: degradation or saturation (`503`, slow requests or MCP tool calls,
  refused auth or rate limits, MCP tool failures).
- `INFO`: lifecycle lines (`starting`, `migrations finished`, `stopped`) and the
  per-request `request finished` summary (`/healthz` and `/readyz` emit no
  `request finished` line).
- `DEBUG`: problem refusals (`request refused`).

## Background jobs

Each job declares a role (`Serve` or `Work`) and a run mode (`ClaimsRows`, or
`Leased` via `jobs.leases`: `in_process` or `postgres`). Multiple processes on
one Postgres database must set `jobs.leases = "postgres"` and
`live.bus = "postgres"`.

| Role | Mode | Job keys |
| --- | --- | --- |
| `Serve` | `ClaimsRows` | `signing_keys`, `events.wake` |
| `Work` | `ClaimsRows` | `storage.purge`, `live_outbox`, `notification_delivery`, `core.end_abandoned_stores`, `core.preview_dispatch`, `events.wake` |
| `Work` | `Leased` | `account_changes`, `sign_in_cleanup`, `retention`, `event_retention`, `events.consumer_lag` (only when `telemetry.otlp_endpoint` is set), `storage.orphan_scan`, `storage.restore_mark`, `notifications_digest`, `notifications_relay_copy`, `notifications_retention`, `server.retain_preview_grants`, `core.add_request_reminders`, `core.add_file_texts`, `core.settle_held_decisions`, `core.change_goal_health`, `core.change_lapsed_claims`, `core.change_quiet_flags`, `core.build_exports`, `core.revoke_exports`, `core.retain_exports`, `core.preview_backfill`, and `LogConsumerJob` consumers (audit, live hints, notifications, change index, previews) |

`storage.restore_mark` publishes restore marks every
`history.advanced.restore_mark_every` (default `10s`). `storage.orphan_scan`
runs at startup and then every `capacity.advanced.orphans.scan_every` (default
`24h`), deleting unnamed blobs older than `orphans.delete_after` (default `24h`).

## Shutdown and operator commands

Maintenance commands open the database, so run them as the service user (or
inside the Compose container):

- On `SIGINT` or `SIGTERM`, `/readyz` turns `503` for
  `capacity.advanced.shutdown.drain` (default `1s`), then connections and jobs
  drain within `capacity.advanced.shutdown.time` (default `10s`, `1s`–`5m`).
  `lorebay-web` exits `143` on clean `SIGTERM`.
- Manage the sign-up allowlist (database accounts with `identity.sign_up = "allowlist"`):

  ```bash
  # Native
  runuser -u lorebay -- /opt/lorebay/lorebayd allowlist add you@example.com --config /etc/lorebay/lorebayd.json
  runuser -u lorebay -- /opt/lorebay/lorebayd allowlist remove you@example.com --config /etc/lorebay/lorebayd.json

  # Docker Compose
  docker compose --env-file /srv/lorebay/server/lorebay.env \
    -f /srv/lorebay/server/release/deploy/docker/compose.yml exec lorebayd \
    /usr/local/bin/lorebayd allowlist add you@example.com --config /etc/lorebay/lorebayd.json
  ```

- Rotate signing keys ([Make it secure](../set-up/security.md)) and TLS
  certificates ([Web address and HTTPS](../set-up/https.md)).
- Hold or inspect a restored database: [Backup and restore](back-up-and-restore.md).

## Startup refusals

| Message or symptom | Cause | Fix |
| --- | --- | --- |
| `written by an earlier release` (`MigrationRefusal::EarlierSchema`) | Database holds an earlier schema (`space_migration`, `seaql_migrations`, `space_artifact`, `m20261201_01_create_tenancy`, or `lorebay_migration` without `space_tenant`). | Preserve the old set and start with a new empty database, new empty data directory and unused storage root. See [Upgrades](update.md). |
| `written by a newer build` (`MigrationRefusal::NewerBuild`) | `lorebay_migration` lists a version this binary does not have. | Run the matching newer release. |
| Unknown configuration keys refused together | Typo or removed key in JSON, dotenv, or `LOREBAY__` env. | Fix or remove the listed keys. (`release.<surface>` only warns and starts.) |
| Refuses `roles` on SQLite, or `in_process` on Postgres | Single-role process on SQLite, or single-role Postgres without Postgres leases/bus. | Run both `serve` and `work` on SQLite; on Postgres, set `jobs.leases = "postgres"` and `live.bus = "postgres"`. |
| Needs at least one Server admin, or `org.bootstrap` error | `server_admins` empty with `org.bootstrap` on, admin missing from `users_file`, or `users_file` set with `org.bootstrap = false`. | List valid usernames in `server_admins`, or disable `org.bootstrap` without a `users_file`. |
| `bases.*` refused | Non-HTTPS URL outside loopback, unreserved first path segment, disallowed path overlap, or `bases.previews` sharing another base's origin. | Defaults share one origin (`/`, `/api`, `/mcp`); keep paths non-overlapping (except root web) and give an explicitly configured `bases.previews` its own origin. |
| `expected a regular file with mode no wider than 0600` | `storage.key_file` is wider than `0600`, or is a symlink/special file. | For a regular file, fix ownership and run `chmod 0600 <key_file>` in place; never delete it (a missing path generates fresh keys). Replacing a symlink or special file without the original key contents is unsupported. |
| Erasure journal lock check error or `NoSuchBucket` | `storage.s3.journal_bucket` check failed or timed out (anything other than `ObjectLockConfigurationNotFoundError`). | Fix the bucket name, Object Lock, IAM permissions, or `capacity.advanced.storage_timeout`. |
| `startup paused because restore marks could not be listed` | Blob store could not list restore marks at startup. | Check storage connectivity and credentials. Server answers health probes and exits after `retry_after.outage` for retry. |
| `install.py` refuses data directory, path, or ports | Non-empty data directory, invalid path characters, writable ancestor, or ports `8080`–`8083` in use. | Use a new empty persistent local directory, absolute `[A-Za-z0-9_./-]` paths, root-owned non-group/other-writable ancestors, and free ports. |

## Runtime statuses and symptoms

| Status or symptom | Cause | Fix |
| --- | --- | --- |
| `503 server.restored` (`exit_code: 8`) | Database is under a restore hold; `/healthz` and `/readyz` still pass. | Inspect with `restore status` (native: `runuser -u lorebay -- /opt/lorebay/lorebayd restore status --config /etc/lorebay/lorebayd.json`; Compose: see [Backup and restore](back-up-and-restore.md)). This build has no release command. |
| `501 server.feature_unsupported` (`exit_code: 7`) | Route's `release.<surface>` gate is off (for example `pins`, `file_search`, `previews`, `rich_previews`). | Enable the corresponding `release.<surface>` key if intended. |
| `429` with no Lorebay error code or `Retry-After` | nginx rejected the request: on native, active `limit_conn` (`200` on older installs, `640` on current ones) or a burst on `POST /api/oauth/device` (`10r/m`, `burst=9`); on Compose, only the device burst (no per-source `limit_conn`). | Check the route and active config (native: `/etc/nginx/conf.d/lorebay.conf`; Compose: `/etc/nginx/conf.d/default.conf` inside nginx). Only if native `limit_conn` is `200`, follow [Upgrades](update.md#native-nginx-and-nodejs-maintenance). |
| Preview grants return `500`, preview images return `403` | `previews.grant_key` is unset while `previews` is on. | Set `previews.grant_key` to 64 lowercase hex characters and restart. |
| Office uploads fail with `file.scan_unfinished` or `file.store_ended` | Renderer sidecar unreachable/down, or `files.advanced.unfinished_upload` shorter than the retry window. | Check `previews.renderer_url`, `previews.render_source_url`, `render_listen_address`, and renderer logs. |
| `503 render.busy` or `503 render.unavailable` | All renderer slots busy, or sandbox container failed to start. | Check `sandbox.max_concurrent`, `sandbox.docker_host`, `sandbox.image`, and `sandbox.runtime`. |
| Agent ask for approval is refused | `web_process_url` unset, `release.web` disabled, or required page surface missing (`inbox` for org-level approvals such as `change_person`; `inbox` or `space_pages` for space-scoped approvals). | Set `web_process_url`, enable `release.web`, and enable `inbox` (or `space_pages` for space-scoped approvals only). An unreachable web upstream instead logs a `request finished` `ERROR` line whose `error` starts with `web process request:` on page requests. |
| Password recovery or sign-up confirmation fails | Either using `users_file` (offers no recovery or confirmation flows), or database accounts lack Security email. | Check account mode first; on database accounts, configure `notifier.security_from` and delivery credentials. |
| Occasional failed proxied requests to web process | `capacity.advanced.proxy.idle` set above `5s` (Node may close the idle socket). | Keep `capacity.advanced.proxy.idle` at `4s` (default) or at most `5s`. |
| All Docker clients share one rate limit | Userland proxy, address-specific publishes, or IPv6 without Docker IPv6 hides real client IPs. | Check nginx access logs for client addresses and fix Docker networking. |
