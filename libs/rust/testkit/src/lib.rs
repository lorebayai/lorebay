//! Helpers for tests, taken as a dev-dependency only.

pub mod database;
pub mod mailpit;
pub mod object_store;

#[doc(hidden)]
pub mod hold_messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[File::new(
        "en",
        "holds",
        "review-required = This space is read-only while the review is open.\n",
    )];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

pub use fixture::*;
pub use mail_stub::*;
pub use passkey::*;
pub use password::*;
pub use shared::*;
pub use start::*;
pub use sweep::{
    assert_isolation_problem, call_isolation_tool, cross_org_isolation,
    host_cases as run_host_cases, read_isolation_json, text as isolation_text,
};
pub use task_time::*;

#[doc(hidden)]
pub use sweep::{
    ArchivedWriteCase, Ledger as IsolationLedger, WriteDriver as IsolationWriteDriver,
    WriteEvidence as IsolationWriteEvidence, WriteResult as IsolationWriteResult,
    run as run_isolation_sweep, run_with_peer_org as run_isolation_sweep_with_peer,
};

mod conformance;
mod container;
mod fixture;
mod mail_stub;
mod passkey;
mod password;
mod shared;
mod start;
mod sweep;
mod task_time;
