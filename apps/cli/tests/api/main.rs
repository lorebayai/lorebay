#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Scenario helpers fail fast; this module is compiled only into the integration test binary."
)]
mod helpers;

mod account;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod audit;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod cli_sign_in;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod context;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the saved sign-ins and CLI output fields."
)]
mod current_namespace;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod device;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod exports;
mod feed;
mod goals;
mod login;
mod namespaces;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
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
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod unattended_run;

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod agent_files;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records, plugin outputs, and CLI JSON fields."
)]
mod agent_shell;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod agent_uploads;
mod knowledge;
mod person_requests;
#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the server's records and CLI output fields."
)]
mod revisions;

#[expect(
    clippy::unwrap_used,
    reason = "The scenarios require the daemon's token responses and CLI output."
)]
mod tokens;
