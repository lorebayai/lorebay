# Speed and limits

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `capacity.connections_at_once` | `2048` | `64` to `65536` | Open connections kept per listener (one client address gets a quarter; native nginx caps at `640`; allow up to `408 KiB` read and `408 KiB` write buffers per connection, plus three open files per open page). |
| `capacity.requests_at_once` | `512` | `4` to `10000` | Concurrent requests answered per process before streaming begins. |
| `capacity.database_connections` | `10` | `1` to `1000` (`1` on SQLite) | Database connection pool size (`1` on SQLite, which refuses any other value). |
| `capacity.request_timeout` | `30s` | `1s` to `10m` | Time to answer a call once its body has arrived. |
| `capacity.previews_at_once` | `4` | `1` to `64` | Concurrent previews or scans run by one process (allow ~200 MB for JSON parsing and ~100 MB for text per slot: ~800 MB at 4, ~12.8 GB at 64). |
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
