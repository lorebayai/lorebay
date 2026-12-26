# lorebay-live

`lorebay-live` delivers scoped change hints, presence and log-consumer wakes
through `lorebay_core::LiveBus`. Hosts use it to deliver committed changes
to authorized page streams and track viewers of a live view.

## Usage

Run from the repository root:

```bash
moon run libs/rust/live:format libs/rust/live:lint libs/rust/live:build
moon run libs/rust/live:integration
moon run libs/rust/live:integration-postgres
moon run root:generate-entities-live
moon run root:entities-check-live
```

The Postgres scenarios and entity generation use Docker. For direct use on
SQLite, enable `sqlite` on `lorebay-core` and `lorebay-database`.
Use `InProcessLiveBus` for a single process, or call `default_live_bus` to
select `live.bus` with the database and optional connection URL, returning
`Result<Arc<dyn LiveBus>>`. For delivery across Postgres processes,
enable `lorebay-live`'s `postgres` feature and construct `PostgresLiveBus`
with the database handle and connection URL.
Its `LISTEN` connection runs outside the application pool and needs a direct
or session-pooled connection. A transaction-mode pooler cannot preserve the
subscription. The ordered `OssMigrator` from `lorebay-server` creates
`live_outbox` along with the Core event and Jobs tables before use.

If the PostgreSQL listener task ends, its subscriptions close. Use a new
`PostgresLiveBus` to subscribe again. A dropped connection on a running
listener still reconnects and sends a resync.

Call `publish` inside the write transaction and `drain` with `Duration::ZERO`
after commit. Each call to `drain` waits for delivery to the bus through its
original cutoff. Cancelling the call allows a claim already in progress to
finish and leaves later claims for another drain. Register `LiveOutboxJob`
on work processes to drain rows created at least one second ago, once per
second. `announce` and `wake` deliver presence and wake messages directly.

Start one `Hub` per serving process with the bus and local `EventWake`.
Startup waits for the subscription and returns an error if stopped first.
Open streams with the page's scopes and a `ScopeCheck`. For a live view,
supply the object ID and the viewer's person ID. Set `StreamScopes::read_age`
to the age of the page's read, and the stream first sends what the hub heard
since then, or one resync when the read is older than what the hub remembers.
`Config::check` checks the `live` keys and builds `Settings`, which holds
`Replay`; `Hub::start` and `Hub::start_with_revisions` take it.
Use `LiveStream::into_sse` to serve authorized hints and resync events as
server-sent events. A hint names one scope and includes the zero-based `at`
for a switcher space. A resync lists unique authorized scope names, with one
`switcher` entry for any number of switcher spaces in the resync.

To turn Core events into scoped hints, construct `LiveHintConsumer` with the
bus and the event kinds and schema versions it reads. Register its position
before accepting writes and run it with `LogConsumerJob`.
When the oldest pending event was written more than `reload_after`
ago, the consumer skips to the log head and resyncs all authorized
stream scopes.

`Server::builder` constructs one configured bus and shares it with event
wakes, audit, the live-hint consumer, `LiveOutboxJob` and `Hub`. The outbox
job recovers committed hints left unsent by a stopped writer.

`routes` serves Internal-only namespace and space `changes` SSE routes for
web sessions; their `read_ms_ago` query parameter, the milliseconds since the
page's read began, sets `read_age`. `viewer_routes` serves task `viewers`,
which names each space member there with their username, name and role, and
space `viewers?ids=...`, which lists person IDs. The latter accepts 1 to 20 task
IDs, preserves their order and omits unreadable IDs. `state` requires `Hub` and `Released`
in `Parts`. Hosts mount streams behind `live` and viewer reads behind
`presence`, with `web_api` required for both. `StreamPresence::Withheld` keeps
ordinary live-view hints while suppressing presence announcements and delivery.

## Configuration

| Key | Default | Values |
| --- | --- | --- |
| `live.bus` | `in_process` | `in_process` or `postgres`; processes on one database share `postgres` |
| `live.replay_seconds` | `30` | How long a process remembers what it heard, for a stream that opens late; at least 1 |
| `live.replay_margin_ms` | `2000` | Added to a page's read age to cover its stream's request; below `live.replay_seconds` |
| `live.advanced.viewer_shown_for` | `30s` | How long a viewer is shown after the last word of them, `10s` to `5m` |
| `live.advanced.reload.after` | `10s` | How late hints may run before every open page reloads, `5s` to `5m` and more than `capacity.advanced.database.write_time` and 500ms together; unset, the larger of `10s` and twice that sum |
| `live.advanced.reload.at_most_every` | `5s` | The least time between two reloads of a page, and the time pages spread one over, `1s` to `60s` |
| `live.advanced.recheck_access` | `1s` | How often a stream checks again that its person may read it, `100ms` to `3s` |
| `live.advanced.keep_alive` | `15s` | How long an idle stream waits to send a keep-alive, `5s` to `60s`; keep it under the proxy's idle limit |
| `live.advanced.spaces_followed` | `100` | Spaces one page follows, `1` to `500` |
| `live.advanced.queued_changes` | `100` | Changes a page queues before it reloads, `10` to `10000`; the live bus holds ten times this |
| `live.advanced.viewers_asked` | `20` | People one question about viewers names, `1` to `100` |
