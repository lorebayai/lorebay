//! HTTP serving, idempotency records and the rate limiter.

pub use config::*;
pub use contract::*;
pub use envelope::*;
pub use idempotency::*;
pub use migration::*;
pub use pagination::*;
pub use rate_limit::*;
pub use rate_limit_port::*;
pub use readiness::*;
pub use retention::*;
pub use serve::*;

mod config;
mod contract;
#[expect(
    dead_code,
    reason = "The migration is available before the sea-orm-cli entities have store callers"
)]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod envelope;
mod idempotency;
mod migration;
mod pagination;
mod rate_limit;
mod rate_limit_port;
mod readiness;
mod retention;
mod serve;
