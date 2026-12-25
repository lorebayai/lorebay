//! The job trait, job leases and the jobs this crate runs.

pub use capacity::*;
pub use config::*;
pub use in_process::*;
pub use job::*;
pub use jobs::*;
pub use leases::*;
pub use migration::*;
pub use periodic::*;
pub use postgres::*;
pub use retention::*;
pub use runner::*;

mod capacity;
mod config;
#[expect(
    dead_code,
    reason = "job_cursor stays unused until follow-up schema cleanup"
)]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits columns in database order"
)]
mod entity;
mod in_process;
mod job;
mod jobs;
mod leases;
mod migration;
mod periodic;
mod postgres;
mod retention;
mod runner;
mod supervisor;
