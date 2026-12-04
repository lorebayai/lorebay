//! Notifications, the Inbox and its routes, and delivery.

pub use codes::*;
pub use config::*;
pub use consumers::*;
pub use directory::*;
pub use ids::*;
pub use inbox::*;
pub use jobs::*;
pub use migration::*;
pub use notifier::*;
pub use pipeline::*;
pub use preferences::*;
pub use retention::*;
pub use routes::*;
pub use state::*;
pub use types::*;

mod code_allocation;
mod codes;
mod config;
mod consumers;
mod directory;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod ids;
mod inbox;
mod jobs;
mod migration;
mod notifier;
mod pipeline;
mod preferences;
mod repository;
mod retention;
mod routes;
mod state;
mod types;
mod zone;
