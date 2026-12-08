//! The server builder, its registries, router and discovery.

pub use app_state::*;
pub use builder::*;
pub use command::*;
pub use config::*;
pub use host_route::*;
// TODO(#350): replace the URL-based store with BlobStore.
pub use local_files::*;
pub use migration::*;
pub use migrations::*;
pub use org_directory::*;
pub use refusals::ServerError;
pub use signature::*;
pub use timers::*;

mod app_state;
mod bases;
mod builder;
mod capabilities;
mod command;
mod config;
mod consumers;
mod data_directory;
mod discovery;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod fallback;
mod health;
mod host_route;
mod jobs;
mod library;
mod listeners;
mod local_files;
mod migration;
mod migrations;
mod org_directory;
mod previews;
mod refusals;
mod release_gate;
mod release_gates;
mod repository;
mod router;
mod server_setting;
mod signature;
mod timers;
mod web_api_state;
mod web_proxy;
