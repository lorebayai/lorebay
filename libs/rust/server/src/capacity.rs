use lorebay_config::{DurationText, SizeText};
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
            .build()
    }
}
