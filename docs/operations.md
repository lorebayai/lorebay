# Monitoring and operations

Monitor Lorebay using `/healthz`, `/readyz`, structured stdout logs, and
optional OTLP/HTTP export.

## Check health and status

```bash
# Native readiness CLI probe (exits 0 on HTTP 200, 1 otherwise)
runuser -u lorebay -- /opt/lorebay/lorebayd readiness --config /etc/lorebay/lorebayd.json

# Docker Compose readiness CLI probe (from the extracted bundle directory)
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml exec lorebayd \
  /usr/local/bin/lorebayd readiness --config /etc/lorebay/lorebayd.json

# Public HTTPS readiness check
curl https://lorebay.example.com/readyz

# Native services and logs
systemctl status lorebay lorebay-web nginx
journalctl -u lorebay -u lorebay-web

# Docker Compose services and logs (from the extracted bundle directory)
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml ps
docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml logs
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
  requests return `503 server.restored`. See [Backup and restore](backup.md).

## Logs

Configure structured logs in `telemetry.*` (see
[Telemetry configuration](configuration.md#telemetry)):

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
- Shutdown emits a `stopped` line with `drain_ms` (measured from shutdown
  start) and `deadline_reached` (`true` if connections or jobs hit the shutdown
  deadline).
- Unhandled panics emit an `ERROR` `panic` line with `location` and `thread`
  only, never the panic payload.

HTTP requests, except `/healthz` and `/readyz`, emit a `request finished`
summary with `http_request_id`, `method`, `http.route`, `status`, `duration_ms`,
`listener`, `error_code` for problem responses, and `trace_id`/`span_id` when
the request span has a sampled OpenTelemetry context. `request finished` logs
at `WARN` on `503` or when `duration_ms` exceeds half the request's deadline,
`ERROR` on other `5xx` statuses except `501`, and `INFO` otherwise; problem
refusals log at `DEBUG` (`request refused`), and `WebProxy` upstream failures
log at `ERROR` with `http_request_id`. MCP tool failures and slow calls
exceeding half the request's deadline log `WARN` with `http_request_id`, `tool`,
`duration_ms`, and `outcome` (never tool arguments).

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
redaction rules in [nginx.conf.in](../deploy/common/nginx.conf.in). Only Docker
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
and metrics.

| Metric | Type | Scope / attributes | Meaning |
| --- | --- | --- | --- |
| `http.server.request.duration` | Histogram (`s`) | `lorebay-http`, `http.request.method`, `http.route`, `http.response.status_code`, `listener`, `error.type` on 5xx | Time to the response head, with explicit HTTP second-based buckets. Routes use templates, `_web` for proxied pages or `_unmatched`; unknown methods use `_OTHER`. |
| `http.server.active_requests` | UpDownCounter (`{request}`) | `lorebay-http`, `http.request.method`, `listener` | Requests waiting for response heads, excluding health probes. |
| `lorebay.http.active_connections` | UpDownCounter (`{connection}`) | `lorebay-http`, `listener` | Accepted HTTP connections until their tasks finish. |
| `lorebay.http.admission.rejected` | Counter (`{request}`) | `lorebay-http`, `listener`, `key` | Requests or connections rejected by admission control (`capacity.requests_at_once` or `capacity.connections_at_once`). |
| `lorebay.web_proxy.duration` | Histogram (`s`) | `lorebay-server` | Time to the web upstream response head (or failure), with explicit HTTP second-based buckets. |
| `lorebay.web_proxy.errors` | Counter | `lorebay-server` | Web proxy upstream request failures. |
| `lorebay.mcp.tool.calls` | Counter | `lorebay-mcp`, `tool`, `outcome` | MCP `call_tool` calls; `tool` is the registered name or `_unknown`, and `outcome` is `ok`, `client_error`, `auth_error`, `timeout`, `internal_error`, or `unsupported`. |
| `lorebay.mcp.tool.duration` | Histogram (`s`) | `lorebay-mcp`, `tool`, `outcome` | MCP `call_tool` duration, with explicit long-running second-based buckets. |
| `lorebay.live.streams.active` | UpDownCounter | `lorebay-live` | Currently open live streams. |
| `lorebay.live.streams.closed` | Counter | `lorebay-live`, `end_reason` | Closed live streams (`scope_lost`, `shutdown`, `token_expired`, or `client_closed`). |
| `lorebay.live.mailbox.resyncs` | Counter | `lorebay-live`, `reason` | Stream mailbox resync causes: `overflow` (100-hint queue cap), `lag` (broadcast lag), or `gap` (Postgres reconnect, unreadable notification, opening past the replay window, or display-revision recovery). |
| `lorebay.live.bus.disconnects` | Counter | `lorebay-live` | PostgreSQL `LISTEN` connection drops before reconnect. |
| `lorebay.live.outbox.drain.duration` | Histogram (`s`) | `lorebay-live` | Time per outbox drain batch that hands off hints, with explicit long-running second-based buckets. |
| `database.write_transactions.slow` | Counter | `lorebay-database` | Write open past half of `database.write_time` (also logs warning with `open_ms`, `begin_ms`). |
| `lorebay.storage.purge.overdue` | Counter | `lorebay-storage`, `class` | Overdue purge target (also logs error `purge target overdue` with `class`, `purge_id`, `overdue_seconds`). |
| `notifications.deliveries.oldest_pending_age` | Gauge (`s`) | `lorebay-notifications`, priority and standard queues | Age of oldest due pending notification delivery. |
| `notifications.deliveries.outcomes` | Counter | `lorebay-notifications`, `state`, `reason` | Notification delivery outcomes. |

## Background jobs

Each job declares a role (`Serve` or `Work`) and a run mode (`ClaimsRows`, or
`Leased` via `jobs.leases`: `in_process` or `postgres`). Multiple processes on
one Postgres database must set `jobs.leases = "postgres"` and
`live.bus = "postgres"`.

| Role | Mode | Job keys |
| --- | --- | --- |
| `Serve` | `ClaimsRows` | `signing_keys`, `events.wake` |
| `Work` | `ClaimsRows` | `storage.purge`, `live_outbox`, `notification_delivery`, `core.end_abandoned_stores`, `core.preview_dispatch`, `events.wake` |
| `Work` | `Leased` | `account_changes`, `sign_in_cleanup`, `retention`, `event_retention`, `storage.orphan_scan`, `storage.restore_mark`, `notifications_digest`, `notifications_relay_copy`, `notifications_retention`, `server.retain_preview_grants`, `core.add_request_reminders`, `core.add_file_texts`, `core.settle_held_decisions`, `core.change_goal_health`, `core.change_lapsed_claims`, `core.change_quiet_flags`, `core.build_exports`, `core.revoke_exports`, `core.retain_exports`, `core.preview_backfill`, and `LogConsumerJob` consumers (audit, live hints, notifications, change index, previews) |

`storage.restore_mark` publishes restore marks every
`history.advanced.restore_mark_every` (default `10s`). `storage.orphan_scan`
runs at startup and then every `capacity.advanced.orphans.scan_every` (default
`24h`), deleting unnamed blobs older than `orphans.delete_after` (default `24h`).

## Shutdown and operator commands

Maintenance commands open the database, so run them as the service user (or
inside the Compose container from the extracted bundle directory):

- On `SIGINT` or `SIGTERM`, `/readyz` turns `503` for
  `capacity.advanced.shutdown.drain` (default `1s`), then connections and jobs
  drain within `capacity.advanced.shutdown.time` (default `10s`, `1s`–`5m`).
  `lorebay-web` exits `143` on clean `SIGTERM`.
- Manage the sign-up allowlist (database accounts with `identity.sign_up = "allowlist"`):

  ```bash
  # Native
  runuser -u lorebay -- /opt/lorebay/lorebayd allowlist add you@example.com --config /etc/lorebay/lorebayd.json
  runuser -u lorebay -- /opt/lorebay/lorebayd allowlist remove you@example.com --config /etc/lorebay/lorebayd.json

  # Docker Compose (from the extracted bundle directory)
  docker compose --env-file /srv/lorebay.env -f deploy/docker/compose.yml exec lorebayd \
    /usr/local/bin/lorebayd allowlist add you@example.com --config /etc/lorebay/lorebayd.json
  ```

- Rotate signing keys and TLS certificates: [Security hardening](security.md).
- Hold or inspect a restored database: [Backup and restore](backup.md).
