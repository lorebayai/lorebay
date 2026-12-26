use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, DurationText, Group};
use typed_builder::TypedBuilder;

use crate::Backend;

/// The `capacity` keys the database reads, as written; `DatabaseOptions::check` builds the numbers.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    /// The pool's size, 1 to 1,000: 10 by default, and 1 on SQLite, which takes no other.
    pub database_connections: Option<i64>,
    /// The time a write's work may take, `100ms` to `5s`; `1s` by default.
    pub write_time: Option<DurationText>,
    /// The longest wait for a connection, `1s` to `10m` and at most the request timeout; the smaller of `30s` and that by default.
    pub wait: Option<DurationText>,
    /// SQLite instructions between two checks of a write's time, 100 to 100,000; 1,000 by default.
    pub sqlite_check_every: Option<i64>,
}

/// The write time unless `database.write_time` sets another.
pub const DEFAULT_WRITE_TIME: Duration = Duration::from_secs(1);

/// The numbers a pool is built with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PoolLimits {
    #[cfg(feature = "postgres")]
    pub connections: u32,
    pub write_time: Duration,
    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    pub wait: Duration,
    #[cfg(feature = "sqlite")]
    pub check_every: i32,
}

impl Default for PoolLimits {
    fn default() -> Self {
        Self {
            #[cfg(feature = "postgres")]
            connections: DEFAULT_CONNECTIONS,
            write_time: DEFAULT_WRITE_TIME,
            #[cfg(any(feature = "postgres", feature = "sqlite"))]
            wait: DEFAULT_WAIT,
            #[cfg(feature = "sqlite")]
            check_every: DEFAULT_CHECK_EVERY,
        }
    }
}

impl CapacityConfig {
    /// Checks the keys under `capacity`; `backend` is `None` while the URL doesn't name one.
    pub(crate) fn check(
        &self,
        backend: Option<Backend>,
        request_timeout: &Checked<Duration>,
        root: &mut Group<'_>,
    ) -> (PoolLimits, Checked<Duration>) {
        let mut capacity = root.group("capacity");
        let sqlite = backend == Some(Backend::Sqlite);
        let connections = capacity.count(
            "database_connections",
            self.database_connections,
            if sqlite { 1 } else { DEFAULT_CONNECTIONS },
            CONNECTIONS_RANGE,
        );
        if sqlite && connections.value != 1 {
            capacity.refuse_number(&connections, "1 on SQLite", &[]);
        }
        let mut advanced = capacity.group("advanced");
        let mut database = advanced.group("database");
        let write_time = database.duration(
            "write_time",
            self.write_time.as_ref(),
            DEFAULT_WRITE_TIME,
            WRITE_TIME_RANGE,
        );
        let wait = database.duration(
            "wait",
            self.wait.as_ref(),
            DEFAULT_WAIT.min(request_timeout.value),
            WAIT_RANGE,
        );
        database.at_most(&wait, request_timeout);
        #[cfg_attr(
            not(feature = "sqlite"),
            expect(unused_variables, reason = "checked in every build, used by SQLite")
        )]
        let check_every = advanced.group("sqlite").count(
            "check_every",
            self.sqlite_check_every,
            DEFAULT_CHECK_EVERY,
            CHECK_EVERY_RANGE,
        );
        let limits = PoolLimits {
            #[cfg(feature = "postgres")]
            connections: connections.value,
            write_time: write_time.value,
            #[cfg(any(feature = "postgres", feature = "sqlite"))]
            wait: wait.value,
            #[cfg(feature = "sqlite")]
            check_every: check_every.value,
        };
        (limits, write_time)
    }
}

const DEFAULT_CONNECTIONS: u32 = 10;
const CONNECTIONS_RANGE: RangeInclusive<u32> = 1..=1_000;
const WRITE_TIME_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(5);
const DEFAULT_WAIT: Duration = Duration::from_secs(30);
const WAIT_RANGE: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(600);
const DEFAULT_CHECK_EVERY: i32 = 1_000;
const CHECK_EVERY_RANGE: RangeInclusive<i32> = 100..=100_000;
