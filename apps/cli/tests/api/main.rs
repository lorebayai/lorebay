#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Scenario helpers fail fast; this module is compiled only into the integration test binary."
)]
// TODO(#352): the parked scenario modules use these helpers again once the CLI addresses namespaces.
#[expect(
    dead_code,
    unused_imports,
    reason = "Parked scenario modules are the only callers of some helpers."
)]
mod helpers;

mod agents;
mod cli_sign_in;
mod device;
mod login;
mod network;
mod spaces;
mod task_filters;
mod tasks;
