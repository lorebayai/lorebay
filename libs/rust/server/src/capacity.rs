use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group, SizeText};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `capacity` section, as written; the crate that reads a key checks it.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Capacity {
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

impl Capacity {
    /// The keys HTTP reads.
    pub(crate) fn http(&self) -> lorebay_http::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_http::CapacityConfig::builder()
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
            .ipv6_group(self.advanced.ipv6_group)
            .account_changes_at_once(self.advanced.account_changes_at_once)
            .build()
    }

    /// The keys storage reads.
    pub(crate) fn storage(&self) -> lorebay_storage::CapacityConfig {
        let advanced = &self.advanced;
        lorebay_storage::CapacityConfig::builder()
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
            .job_step_time(advanced.job_step_time.clone())
            .clean_up_every(advanced.clean_up_every.clone())
            .sqlite_regrow(advanced.sqlite.regrow)
            .build()
    }

    /// The keys Core reads.
    pub(crate) fn core(&self) -> lorebay_core::CapacityConfig {
        lorebay_core::CapacityConfig::builder()
            .previews_at_once(self.previews_at_once)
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
