mod blob;
#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions and fixture setup must fail the scenario"
)]
mod erasure;
#[expect(
    clippy::unwrap_used,
    reason = "fixture setup that fails must fail the scenario"
)]
mod helpers;
#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions and fixture setup must fail the scenario"
)]
mod journal;
#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions and fixture setup must fail the scenario"
)]
mod keys;
mod ports;
#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail the scenario"
)]
mod sealing;
