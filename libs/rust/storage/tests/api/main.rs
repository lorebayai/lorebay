mod blob;
#[expect(
    clippy::unwrap_used,
    reason = "fixture setup that fails must fail the scenario"
)]
mod helpers;
