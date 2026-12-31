#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Scenario helpers fail fast; this module is compiled only into the integration test binary."
)]
mod helpers;

mod account;
mod agents;
mod audit;
mod cli_sign_in;
mod comments;
mod context;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the saved sign-ins and CLI output fields."
)]
mod current_namespace;
mod device;
mod exports;
mod feed;
mod goals;
#[expect(
    clippy::unwrap_used,
    reason = "The scenario requires the server's records and CLI output fields."
)]
mod inbox;
mod login;
mod namespaces;
mod network;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod not_me;
mod people;
mod space_use;
mod spaces;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod status;
mod tasks;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod unattended_run;

mod agent_files;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records, plugin outputs, and CLI JSON fields."
)]
mod agent_shell;
mod knowledge;
mod person_requests;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the daemon's receipts and CLI output fields."
)]
mod pins;
mod revisions;
mod search;

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the daemon's token responses and CLI output."
)]
mod tokens;
