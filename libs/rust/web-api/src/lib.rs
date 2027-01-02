//! The core Web API's handlers.

pub use caller::*;
pub use comments::comment_routes;
pub use error::*;
pub use feed::feed_routes;
pub use figures::figure_routes;
pub use files::{UploadSlots, routes as file_routes};
pub use home::home_routes;
pub use knowledge::knowledge_entry_routes;
pub use live_mode::live_scripts_on;
pub use messages::*;
pub use mutes::mute_routes;
pub use openapi::openapi;
pub use pins::pin_routes;
pub use preview_grants::{
    ClientHints, GrantPurpose, GrantRefusal, GrantRequest, IssueItem, IssuedGrant, RenewItem,
};
pub use preview_route::{
    LiveSettings, preview_image_routes, preview_live_routes, preview_media_routes,
};
pub use preview_tab::preview_tab_routes;
pub use previews::preview_routes;
pub use routes::*;
pub use search::search_routes;
pub use seen_state::seen_state_routes;
pub use space_layouts::space_layout_routes;
pub use view_choices::view_choice_routes;
pub use web_api_state::*;
pub use write_operation::write_operation_for_route;

mod caller;
mod comments;
mod error;
mod exports;
mod extract;
mod feed;
mod figures;
mod files;
mod goals;
mod home;
mod idempotency;
mod knowledge;
mod live_mode;
mod messages;
mod mutes;
mod namespaces;
mod openapi;
mod pagination;
mod person_requests;
mod personal_context;
mod pins;
mod preview_grants;
mod preview_route;
mod preview_tab;
mod previews;
mod problems;
mod routes;
mod search;
mod seen_state;
mod space_layouts;
mod space_members;
mod spaces;
mod task_outline;
mod tasks;
mod times;
mod view_choices;
mod web_api_state;
mod write_keys;
mod write_operation;

mod person_requests_actions;

pub use person_requests_actions::ask_for_change;
