use std::time::Duration;

pub use addresses::*;
pub use database::{Directory, sqlite_database, wait_for_postgres_locks};
pub use files::*;
pub use fixtures::write_users;
pub use mcp::*;
pub use server::{
    Server, Settings, assert_problem, create_space, list, list_page, list_response, request,
    two_people, walk,
};
pub use sign_in::*;

pub const TEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
pub const TEST_USERNAME: &str = "alice";
pub const TEST_PASSWORD: &str = "correct horse battery staple";

mod addresses;
mod database;
mod files;
mod fixtures;
mod mcp;
mod server;
mod sign_in;
mod worker_events;
