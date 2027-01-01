//! Library operations for tenants, spaces, tasks, and files.

pub use caller_policy::*;
pub use config::*;
pub use consumers::*;
pub use domain::*;
pub use entitlements::*;
pub use events::*;
pub use idempotency::*;
pub use jobs::*;
pub use live_bus::*;
pub use members::*;
pub use messages::*;
pub use migration::*;
pub use operation::*;
pub use org_role::*;
pub use problems::*;
pub use rate_limit::*;
pub use request_kinds::*;
pub use request_sizes::*;
pub use retention::*;
pub use search_text::{fold as fold_search_text, fold_letters, folded_words, slug_from_name};
pub use server_words::*;
pub use storage::*;
pub use text_length::*;
pub use text_safety::*;
pub use transaction::*;
pub use vendors::*;

/// Approval poll advice agrees with the pace used by older clients.
pub const APPROVAL_POLL_INTERVAL_SECONDS: u64 = 1;
/// Export poll advice agrees with the pace used by older clients.
pub const EXPORT_POLL_INTERVAL_SECONDS: u64 = 2;

mod caller_policy;
mod config;
mod consumers;
mod domain;
mod entitlements;
#[expect(
    clippy::arbitrary_source_item_ordering,
    clippy::enum_variant_names,
    clippy::struct_excessive_bools,
    reason = "sea-orm-cli emits columns in database order, relation variants after tables, and table flags as bool fields"
)]
mod entity;
mod events;
mod idempotency;
mod jobs;
mod live_bus;
mod members;
mod messages;
mod migration;
mod operation;
mod person_time_zones;
pub use person_time_zones::PersonTimeZones;
mod org_role;
mod problems;
mod rate_limit;
mod repository;
mod request_kinds;
mod request_sizes;
mod retention;
mod search_text;
mod server_words;
mod storage;
mod text_length;
mod text_safety;
mod token_policy;
mod transaction;
mod vendors;
