use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{CountText, DurationText, Group, SizeText};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `capacity` section, as written; the crate that reads a key checks it.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Capacity {
    /// Open connections per listener, 64 to 65,536; 2,048 by default.
    pub connections_at_once: Option<i64>,
    /// Requests answered per process, 4 to 10,000; 512 by default.
    pub requests_at_once: Option<i64>,
    /// The database pool's size, 1 to 1,000: 10 by default, and 1 on SQLite, which takes no other.
    pub database_connections: Option<i64>,
    /// The time to answer a call, counted from the end of its body, `1s` to `10m`; `30s` by default.
    pub request_timeout: Option<DurationText>,
    /// Previews one process renders side by side, 1 to 64; 4 by default.
    pub previews_at_once: Option<i64>,
    pub advanced: AdvancedCapacity,
}

/// The `capacity.advanced` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedCapacity {
    pub paces: PacesCapacity,
    pub batches: BatchesCapacity,
    pub tries: TriesCapacity,
    pub database: DatabaseCapacity,
    pub body: BodyCapacity,
    /// The time `readiness` waits for `/readyz`, `500ms` to `30s`; `3s` by default.
    pub readiness_timeout: Option<DurationText>,
    /// The time for a short call, at most `request_timeout`; the smaller of `10s` and that by default.
    pub quick_request_timeout: Option<DurationText>,
    /// The leading bits of an IPv6 address that count as one client, 48 to 64; 64 by default.
    pub ipv6_group: Option<i64>,
    pub sqlite: SqliteCapacity,
    pub shutdown: ShutdownCapacity,
    pub pages: PagesCapacity,
    /// The time one job step may take, `2s` to `10m`; more than the write time, `storage_timeout`
    /// and twice `keys.provider_timeout`.
    pub job_step_time: Option<DurationText>,
    /// The time between clean-up passes, `1m` to `24h`; `1h` by default.
    pub clean_up_every: Option<DurationText>,
    pub keys: KeysCapacity,
    /// The time for one delete or journal call on the blob store, `1s` to `60s`; `5s` by default.
    pub storage_timeout: Option<DurationText>,
    pub orphans: OrphansCapacity,
    /// Account changes one pass finishes side by side, 1 to 64; 8 by default.
    pub account_changes_at_once: Option<i64>,
    /// Searches one process runs side by side, 1 to 64; 2 by default.
    pub searches_at_once: Option<CountText>,
    /// Exports one process builds side by side, each of another namespace, 1 to 16; 2 by default.
    pub exports_at_once: Option<i64>,
    /// The unknown arguments an MCP refusal names, 1 to 100; 16 by default.
    pub unknown_fields_named: Option<i64>,
    /// IDs in a people filter, Feed read or preview batch, 100 to 500; 100 by default.
    pub filter_ids: Option<i64>,
    pub retry_after: RetryAfterCapacity,
    pub proxy: ProxyCapacity,
}

/// The `capacity.advanced.database` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct DatabaseCapacity {
    /// The time a write's work may take, `100ms` to `5s`; `1s` by default. A value over `1s` can
    /// outlast the 2.5 seconds after which the plugin's hook gives up.
    pub write_time: Option<DurationText>,
    /// The longest wait for a connection, `1s` to `10m` and at most `request_timeout`; the smaller of `30s` and that by default.
    pub wait: Option<DurationText>,
}

/// The `capacity.advanced.body` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct BodyCapacity {
    /// The largest body unless a route sets its own, `64KiB` to `64MiB`; `1MiB` by default.
    pub limit: Option<SizeText>,
    /// The longest wait for the next part of a body, at most `time`; the smaller of `30s` and that by default.
    pub idle: Option<DurationText>,
    /// The time to read a whole body, `10s` to `30m`; `2m` by default.
    pub time: Option<DurationText>,
}

/// The `capacity.advanced.sqlite` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct SqliteCapacity {
    /// SQLite instructions between two checks of a write's time, 100 to 100,000; 1,000 by default.
    pub check_every: Option<i64>,
    /// A shrunken batch doubles once its work takes under the write time divided by this, 2 to 10;
    /// 4 by default.
    pub regrow: Option<i64>,
}

/// The `capacity.advanced.shutdown` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ShutdownCapacity {
    /// The time a shutdown may take, `1s` to `5m`; `10s` by default.
    pub time: Option<DurationText>,
    /// The time readiness answers "not ready" before connections stop, `100ms` or more and less
    /// than `time`; a tenth of it by default.
    pub drain: Option<DurationText>,
}

/// The `capacity.advanced.pages` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct PagesCapacity {
    /// The rows of a page whose size the caller leaves out, 1 to 100; 25 by default.
    pub list: Option<i64>,
    /// The tasks of a page of an agent's or the Web API's task list, 1 to 100; 20 by default.
    pub tool: Option<i64>,
    /// The cards of one part of the Feed across all spaces, 1 to 100; 50 by default.
    pub seen: Option<i64>,
    /// The largest page a caller may ask for, 100 to 500; 100 by default.
    pub largest: Option<i64>,
}

/// The `capacity.advanced.keys` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct KeysCapacity {
    /// The time an unwrapped key stays in memory, `1s` to `1h`; `5m` by default.
    pub cache: Option<DurationText>,
    /// The time for one try of a key provider's call, `100ms` to `30s`; `1s` by default.
    pub provider_timeout: Option<DurationText>,
    /// The largest local key file, `64KiB` to `16MiB`; `1MiB` by default.
    pub file: Option<SizeText>,
}

/// The `capacity.advanced.orphans` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct OrphansCapacity {
    /// The time between orphan scans, `1h` to `7d`; `24h` by default.
    pub scan_every: Option<DurationText>,
    /// The age at which an unnamed blob is deleted, `24h` to `30d`; `24h` by default.
    pub delete_after: Option<DurationText>,
}

/// The `capacity.advanced.retry_after` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct RetryAfterCapacity {
    /// The delay an answer asks for when the server is busy, `1s` to `60s`; `1s` by default.
    pub busy: Option<DurationText>,
    /// The delay while the key provider is unavailable, `1s` to `5m`; `5s` by default.
    pub outage: Option<DurationText>,
}

/// The `capacity.advanced.proxy` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ProxyCapacity {
    /// The idle connections kept to the web process, 1 to 256; 8 by default.
    pub connections: Option<i64>,
    /// How long such a connection stays idle, `1s` to `10m`; `4s` by default. Above `5s`, Node may
    /// close a connection just as it is used again, and a request fails.
    pub idle: Option<DurationText>,
    /// The largest body read for an unknown path, `64KiB` to `64MiB`; `2MiB` by default.
    pub body: Option<SizeText>,
}

/// The `capacity.advanced.paces` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct PacesCapacity {
    /// `1s` to `5m`; `15s` by default.
    pub task_times: Option<DurationText>,
    /// `1s` to `5m`; `15s` by default.
    pub request_reminders: Option<DurationText>,
    /// `1s` to `5m`; `15s` by default.
    pub goal_health: Option<DurationText>,
    /// `100ms` to `1s`; `1s` by default.
    pub held_answers: Option<DurationText>,
    /// `5s` to `5m`; `20s` by default.
    pub run_budget: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub export_build: Option<DurationText>,
    /// `1s` to `1h`; `1m` by default.
    pub export_retry: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub preview_claim: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub preview_retry: Option<DurationText>,
    /// `1s` to `1h`; `1m` by default, before retrying a preview whose renderer couldn't be reached.
    pub preview_down_wait: Option<DurationText>,
    /// `1s` to `1h`; `55s` by default, pause in claiming rich previews while the renderer is down.
    pub preview_outage_pause: Option<DurationText>,
    /// `1s` to `1h`; `1m` by default, least time between warnings that the renderer is down.
    pub preview_warning_gap: Option<DurationText>,
    /// `1m` to `7d`; `24h` by default, between passes that make missing previews.
    pub preview_backfill: Option<DurationText>,
    /// `1s` to `1h`; `30s` by default, between unreachable Office extract attempts.
    pub extract_retry: Option<DurationText>,
    /// `50ms` to `2s`; `500ms` by default, between Office upload report checks.
    pub office_report_poll: Option<DurationText>,
    /// `100ms` to `1m`; `2s` by default, longest wait for a search slot.
    pub search_wait: Option<DurationText>,
    /// `50ms` to `2s`; `500ms` by default.
    pub event_poll: Option<DurationText>,
    /// `10ms` to `1s`; `100ms` by default.
    pub event_wake: Option<DurationText>,
    /// `100ms` to `10s`; `1s` by default.
    pub event_wake_window: Option<DurationText>,
    /// `100ms` to `2s`; `1s` by default.
    pub event_retry: Option<DurationText>,
    /// `1s` to `10m`; `30s` by default.
    pub account_changes: Option<DurationText>,
    /// `10s` to `1h`; `5m` by default.
    pub sign_in_clean_up: Option<DurationText>,
    /// `1s` to `1m`; `5s` by default.
    pub lease_round: Option<DurationText>,
    /// `1s` to `30s`; `5s` by default.
    pub lease_call: Option<DurationText>,
    /// `1s` to `5m`; `10s` by default.
    pub lease_stall: Option<DurationText>,
    /// `100ms` to `10s`; `1s` by default.
    pub restart_first: Option<DurationText>,
    /// `10s` to `1h`; `1m` by default.
    pub restart_longest: Option<DurationText>,
    /// `100ms` to `2s`; `1s` by default.
    pub outbox_check: Option<DurationText>,
    /// `100ms` to `2s`; `1s` by default, age at which an unsent live hint is picked up (`outbox_age + outbox_check <= 2500ms`).
    pub outbox_age: Option<DurationText>,
    /// `10ms` to `1s`; `100ms` by default.
    pub outbox_drain: Option<DurationText>,
    /// `100ms` to `30s`; `1s` by default.
    pub bus_reconnect: Option<DurationText>,
    /// `1ms` to `1s`; `20ms` by default.
    pub local_drain: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub email_claim: Option<DurationText>,
    /// `250ms` to `10m`; `1m` by default.
    pub digest_plan: Option<DurationText>,
    /// `1s` to `10m`; `15s` by default.
    pub relay_copy: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub purge: Option<DurationText>,
    /// `10ms` to `10s`; `100ms` by default.
    pub journal_retry: Option<DurationText>,
    /// `10ms` to `10s`; `200ms` by default, between signing-key rotation tries.
    pub key_rotation_retry: Option<DurationText>,
    /// `100ms` to `1m`; `1s` by default.
    pub key_cache_sweep: Option<DurationText>,
    /// `10ms` to `5s`; `100ms` by default.
    pub accept_retry: Option<DurationText>,
}

/// The `capacity.advanced.batches` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct BatchesCapacity {
    /// 1 to 500; 32 by default.
    pub lapse: Option<i64>,
    /// 1 to 1,000; 100 by default.
    pub export: Option<i64>,
    /// 1 to 1,000; 200 by default, rows of an export's index written at a time.
    pub export_index: Option<CountText>,
    /// 1 to 1,000; 100 by default, versions read per preview backfill page.
    pub preview_backfill: Option<CountText>,
    /// 1 to 1,000; 100 by default.
    pub events: Option<i64>,
    /// 25 to 1,000; 128 by default.
    pub feed: Option<i64>,
    /// 1 to 1,000; 100 by default.
    pub accounts: Option<i64>,
    /// 10 to 1,000; 250 by default, previous email addresses read per clean-up step.
    pub previous_email_clean_up: Option<CountText>,
    /// Rows per deletion step, 10 to 1,000; 250 by default. Space rows take four times this, at most 1,000.
    pub purge_step: Option<i64>,
    /// 1 to 1,000; 100 by default.
    pub deletion_journal: Option<i64>,
    /// 1 to 1,000; 32 by default, entries listed per S3 deletion journal page.
    pub deletion_journal_page: Option<CountText>,
    /// 100 to 10,000; 10,000 by default.
    pub deletion_split: Option<i64>,
    /// 10 to 10,000; 1,000 by default.
    pub deletion_chunks: Option<i64>,
    /// 1 to 1,000; 100 by default.
    pub emails: Option<i64>,
    /// 10 to 1,000; 500 by default.
    pub fan_out: Option<i64>,
    /// 10 to 1,000; 100 by default.
    pub inbox_scan: Option<i64>,
    /// 10 to 1,000; 500 by default, people read per digest planning page.
    pub digest_page: Option<CountText>,
    /// 10 to 1,000; 250 by default, notifications read per clean-up step.
    pub notification_clean_up: Option<CountText>,
    /// 10 to 1,000; 500 by default, live hints sent per outbox batch.
    pub live_outbox: Option<CountText>,
    /// 10 to 1,000; 100 by default.
    pub audit_export: Option<i64>,

    /// Rows taken at a time by clean-up queries, 10 to 1,000; 1,000 by default.
    pub clean_up: Option<i64>,
}

/// The `capacity.advanced.tries` keys.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TriesCapacity {
    /// 1 to 10; 3 by default.
    pub preview: Option<i64>,
    /// Repeats after the first try, 1 to 10; 3 by default (four attempts).
    pub write: Option<i64>,
    /// Names checked per query until one is free, 4 to 100; 32 by default.
    pub new_name: Option<i64>,
    /// 2 to 20; 4 by default.
    pub short_link: Option<i64>,
    /// 2 to 20; 5 by default.
    pub device_code: Option<i64>,
    /// 1 to 20; 5 by default.
    pub key_rotation: Option<i64>,

    /// 1 to 6 attempts, with doubling waits; 3 by default.
    pub event: Option<i64>,
    /// 1 to 10 attempts; 3 by default.
    pub journal: Option<i64>,
}

impl Capacity {
    /// The keys notifications reads.
    pub(crate) fn notifications(&self) -> lorebay_notifications::CapacityConfig {
        let paces = &self.advanced.paces;
        lorebay_notifications::CapacityConfig {
            emails_batch: self.advanced.batches.emails,
            fan_out: self.advanced.batches.fan_out,
            inbox_scan: self.advanced.batches.inbox_scan,
            digest_page: self.advanced.batches.digest_page.clone(),
            notification_clean_up_batch: self.advanced.batches.notification_clean_up.clone(),
            email_claim: paces.email_claim.clone(),
            digest_plan: paces.digest_plan.clone(),
            relay_copy: paces.relay_copy.clone(),
        }
    }

    /// The pace and batch keys live reads.
    pub(crate) fn live(&self) -> lorebay_live::CapacityConfig {
        let paces = &self.advanced.paces;
        lorebay_live::CapacityConfig {
            outbox_check: paces.outbox_check.clone(),
            outbox_age: paces.outbox_age.clone(),
            outbox_drain: paces.outbox_drain.clone(),
            bus_reconnect: paces.bus_reconnect.clone(),
            local_drain: paces.local_drain.clone(),
            outbox_batch: self.advanced.batches.live_outbox.clone(),
        }
    }

    /// The keys HTTP reads.
    pub(crate) fn http(&self) -> lorebay_http::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_http::CapacityConfig::builder()
            .connections_at_once(self.connections_at_once)
            .requests_at_once(self.requests_at_once)
            .ipv6_group(advanced.ipv6_group)
            .accept_retry(self.advanced.paces.accept_retry.clone())
            .request_timeout(self.request_timeout.clone())
            .quick_request_timeout(advanced.quick_request_timeout.clone())
            .readiness_timeout(advanced.readiness_timeout.clone())
            .body_limit(advanced.body.limit.clone())
            .body_idle(advanced.body.idle.clone())
            .body_time(advanced.body.time.clone())
            .proxy_body(advanced.proxy.body.clone())
            .retry_busy(advanced.retry_after.busy.clone())
            .pages_list(advanced.pages.list)
            .pages_tool(advanced.pages.tool)
            .pages_seen(advanced.pages.seen)
            .pages_largest(advanced.pages.largest)
            .build()
    }

    /// The keys the database reads.
    pub(crate) fn database(&self) -> lorebay_database::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_database::CapacityConfig::builder()
            .database_connections(self.database_connections)
            .write_time(advanced.database.write_time.clone())
            .wait(advanced.database.wait.clone())
            .sqlite_check_every(advanced.sqlite.check_every)
            .build()
    }

    /// The keys auth reads.
    pub(crate) fn auth(&self) -> lorebay_auth::CapacityConfig {
        lorebay_auth::CapacityConfig::builder()
            .accounts_batch(self.advanced.batches.accounts)
            .previous_email_clean_up_batch(self.advanced.batches.previous_email_clean_up.clone())
            .device_code_tries(self.advanced.tries.device_code)
            .key_rotation_tries(self.advanced.tries.key_rotation)
            .key_rotation_retry(self.advanced.paces.key_rotation_retry.clone())
            .account_changes(self.advanced.paces.account_changes.clone())
            .sign_in_clean_up(self.advanced.paces.sign_in_clean_up.clone())
            .account_changes_at_once(self.advanced.account_changes_at_once)
            .build()
    }

    /// The keys storage reads.
    pub(crate) fn storage(&self) -> lorebay_storage::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_storage::CapacityConfig::builder()
            .purge_step(self.advanced.batches.purge_step)
            .deletion_journal(self.advanced.batches.deletion_journal)
            .deletion_journal_page(self.advanced.batches.deletion_journal_page.clone())
            .deletion_split(self.advanced.batches.deletion_split)
            .deletion_chunks(self.advanced.batches.deletion_chunks)
            .journal_tries(self.advanced.tries.journal)
            .purge(self.advanced.paces.purge.clone())
            .journal_retry(self.advanced.paces.journal_retry.clone())
            .key_cache_sweep(self.advanced.paces.key_cache_sweep.clone())
            .storage_timeout(advanced.storage_timeout.clone())
            .keys_cache(advanced.keys.cache.clone())
            .keys_provider_timeout(advanced.keys.provider_timeout.clone())
            .keys_file(advanced.keys.file.clone())
            .orphans_scan_every(advanced.orphans.scan_every.clone())
            .orphans_delete_after(advanced.orphans.delete_after.clone())
            .retry_outage(advanced.retry_after.outage.clone())
            .build()
    }

    /// The keys jobs read.
    pub(crate) fn jobs(&self) -> lorebay_jobs::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_jobs::CapacityConfig::builder()
            .clean_up(self.advanced.batches.clean_up)
            .lease_round(self.advanced.paces.lease_round.clone())
            .lease_call(self.advanced.paces.lease_call.clone())
            .lease_stall(self.advanced.paces.lease_stall.clone())
            .restart_first(self.advanced.paces.restart_first.clone())
            .restart_longest(self.advanced.paces.restart_longest.clone())
            .job_step_time(advanced.job_step_time.clone())
            .clean_up_every(advanced.clean_up_every.clone())
            .sqlite_regrow(advanced.sqlite.regrow)
            .build()
    }

    /// The keys Core reads.
    pub(crate) fn core(&self) -> lorebay_core::CapacityConfig {
        lorebay_core::CapacityConfig::builder()
            .lapse_batch(self.advanced.batches.lapse)
            .export_batch(self.advanced.batches.export)
            .export_index_batch(self.advanced.batches.export_index.clone())
            .events_batch(self.advanced.batches.events)
            .feed_batch(self.advanced.batches.feed)
            .preview_backfill_batch(self.advanced.batches.preview_backfill.clone())
            .preview_tries(self.advanced.tries.preview)
            .write_tries(self.advanced.tries.write)
            .new_name_tries(self.advanced.tries.new_name)
            .short_link_tries(self.advanced.tries.short_link)
            .event_tries(self.advanced.tries.event)
            .task_times(self.advanced.paces.task_times.clone())
            .request_reminders(self.advanced.paces.request_reminders.clone())
            .goal_health(self.advanced.paces.goal_health.clone())
            .held_answers(self.advanced.paces.held_answers.clone())
            .run_budget(self.advanced.paces.run_budget.clone())
            .export_build(self.advanced.paces.export_build.clone())
            .export_retry(self.advanced.paces.export_retry.clone())
            .preview_claim(self.advanced.paces.preview_claim.clone())
            .preview_retry(self.advanced.paces.preview_retry.clone())
            .preview_down_wait(self.advanced.paces.preview_down_wait.clone())
            .preview_outage_pause(self.advanced.paces.preview_outage_pause.clone())
            .preview_warning_gap(self.advanced.paces.preview_warning_gap.clone())
            .preview_backfill(self.advanced.paces.preview_backfill.clone())
            .extract_retry(self.advanced.paces.extract_retry.clone())
            .office_report_poll(self.advanced.paces.office_report_poll.clone())
            .search_wait(self.advanced.paces.search_wait.clone())
            .event_poll(self.advanced.paces.event_poll.clone())
            .event_wake(self.advanced.paces.event_wake.clone())
            .event_wake_window(self.advanced.paces.event_wake_window.clone())
            .event_retry(self.advanced.paces.event_retry.clone())
            .previews_at_once(self.previews_at_once)
            .searches_at_once(self.advanced.searches_at_once.clone())
            .exports_at_once(self.advanced.exports_at_once)
            .filter_ids(self.advanced.filter_ids)
            .build()
    }

    /// The keys MCP reads.
    pub(crate) fn mcp(&self) -> lorebay_mcp::CapacityConfig {
        lorebay_mcp::CapacityConfig::builder()
            .unknown_fields_named(self.advanced.unknown_fields_named)
            .build()
    }

    /// Checks the keys the server itself reads through the `capacity` group.
    pub(crate) fn check_server(&self, group: &mut Group<'_>) -> ServerLimits {
        let mut advanced = group.group("advanced");
        let mut shutdown = advanced.group("shutdown");
        let time = shutdown.duration(
            "time",
            self.advanced.shutdown.time.as_ref(),
            DEFAULT_SHUTDOWN_TIME,
            SHUTDOWN_TIME_RANGE,
        );
        let drain = shutdown.duration(
            "drain",
            self.advanced.shutdown.drain.as_ref(),
            time.value / 10,
            LEAST_SHUTDOWN_DRAIN..,
        );
        shutdown.less_than(&drain, &time);
        let mut proxy = advanced.group("proxy");
        let connections = proxy.count(
            "connections",
            self.advanced.proxy.connections,
            DEFAULT_PROXY_CONNECTIONS,
            PROXY_CONNECTIONS_RANGE,
        );
        let idle = proxy.duration(
            "idle",
            self.advanced.proxy.idle.as_ref(),
            DEFAULT_PROXY_IDLE,
            PROXY_IDLE_RANGE,
        );
        ServerLimits {
            shutdown_time: time.value,
            shutdown_drain: drain.value,
            proxy_connections: connections.value,
            proxy_idle: idle.value,
        }
    }
}

/// The numbers the server itself runs under.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ServerLimits {
    pub shutdown_time: Duration,
    pub shutdown_drain: Duration,
    pub proxy_connections: usize,
    pub proxy_idle: Duration,
}

const DEFAULT_SHUTDOWN_TIME: Duration = Duration::from_secs(10);
const SHUTDOWN_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(300);
const LEAST_SHUTDOWN_DRAIN: Duration = Duration::from_millis(100);
const DEFAULT_PROXY_CONNECTIONS: usize = 8;
const PROXY_CONNECTIONS_RANGE: RangeInclusive<usize> = 1..=256;
// Node closes an idle connection after 5 s; reusing one as it closes fails the request.
const DEFAULT_PROXY_IDLE: Duration = Duration::from_secs(4);
const PROXY_IDLE_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(600);
