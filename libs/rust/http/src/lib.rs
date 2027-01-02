//! HTTP serving, idempotency records and the rate limiter.

pub use admission::*;
pub use capacity::*;
pub use config::*;
pub use contract::*;
pub use error_slot::*;
pub use idempotency::*;
pub use messages::*;
pub use migration::*;
pub use observe::*;
pub use rate_limit::*;
pub use rate_limit_port::*;
pub use readiness::*;
pub use retention::*;
pub use serve::*;
pub use write_outcome::*;

mod admission;
mod capacity;
mod config;
mod contract;
#[expect(
    dead_code,
    reason = "idempotency_item stays unused until follow-up schema cleanup"
)]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod error_slot;
mod idempotency;
mod messages;
mod migration;
mod observe;
mod rate_limit;
mod rate_limit_port;
mod readiness;
mod retention;
mod serve;
mod write_outcome;
