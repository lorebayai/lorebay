#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Scenario helpers fail fast; this module is compiled only into the integration test binary."
)]
mod helpers;

mod agents;
mod audit;
mod cli_sign_in;
mod context;
mod device;
mod exports;
mod login;
mod network;
mod spaces;
mod task_filters;
mod tasks;

mod agent_files;
mod knowledge;
mod person_requests;
mod revisions;
