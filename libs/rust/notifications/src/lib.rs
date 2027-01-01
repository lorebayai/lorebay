//! Notifications, the Inbox and its routes, and delivery.

pub use codes::*;
pub use config::*;
pub use consumers::*;
pub use delivery::*;
pub use digest::*;
pub use directory::*;
pub use generation::*;
pub use host_mail::*;
pub use ids::*;
pub use inbox::*;
pub use jobs::*;
pub use mailgun::*;
pub use messages::*;
pub use migration::*;
pub use notifier::*;
pub use notifier_config::*;
pub use openapi::*;
pub use pipeline::*;
pub use preferences::*;
pub use purge::*;
pub use relay::*;
pub use retention::*;
pub use routes::*;
pub use settings::{ExportEmailSettings, read_export_settings_in};
pub use smtp::*;
pub use state::*;
pub use types::*;
pub use unsubscribe::*;
pub use worker::*;

mod batching;
mod card;
mod code_allocation;
mod codes;
mod config;
mod consumers;
mod delivery;
mod digest;
mod directory;
mod email;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod erasure;
mod generation;
mod host_mail;
mod ids;
mod inbox;
mod jobs;
mod mailgun;
mod messages;
mod metrics;
mod migration;
mod notifier;
mod notifier_config;
mod openapi;
mod pipeline;
mod preferences;
mod purge;
mod relay;
mod repository;
mod retention;
mod routes;
mod settings;
mod smtp;
mod state;
mod types;
mod unsubscribe;
mod worker;
mod zone;
