use std::fmt::{self, Display, Formatter};
use std::time::Duration;

use anyhow::Result;
use futures_util::future::{BoxFuture, ready};
use lorebay_database::Database;
use lorebay_jobs::{JobContext, LeaseKey};
use lorebay_types::Parts;
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::Event;

pub const UNSUPPORTED_VERSION: &str = "unsupported_version";
pub const APPLY_FAILED: &str = "apply_failed";

/// Reacts to events inside the write, after commit from its own position, or both.
pub trait ChangeConsumer: Send + Sync {
    /// Names the consumer and its position row. The name is unique across a server's consumers.
    fn name(&self) -> &str;

    /// Runs inside the write's transaction after its operation. An error fails the write.
    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    /// Returns `None` for a consumer that only runs in writes.
    fn after_commit(&self) -> Option<&dyn LogHandler> {
        None
    }
}

/// Applies the log after commit, from a durable position, under its own lease.
pub trait LogHandler: Send + Sync {
    /// Raised by hand whenever the handler's effects change and never lowered.
    fn handler_version(&self) -> HandlerVersion;

    /// The handler's fixed lease. Library handlers use [`LeaseKey::new`] and Hosts use [`LeaseKey::in_class`].
    fn lease_key(&self) -> LeaseKey;

    fn start(&self) -> Start;

    /// Returns the schema versions this handler applies. `None` passes the kind by. Other versions park.
    fn versions(&self, kind: &str) -> Option<&[i16]>;

    /// Reads what `apply` decides by, outside any transaction.
    /// Handler data errors in `read` and `apply` retry and park. Database outages stop the run.
    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>>;

    /// Applies one bounded part of the recipients in ascending ID order per commit, starting strictly after `after`.
    /// Return [`Applied::Part`] with the last applied recipient when more remain. Its cursor must advance.
    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        read: &'a Parts,
        after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>>;

    /// Runs after each progress commit with the events it applied. The slice is empty when a commit only ignores, parks, or skips events.
    /// Publication may repeat, so repeats must be harmless.
    fn committed<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>>;

    /// Runs `committed` inside the job, returning `true` when publication finished and can be acknowledged.
    fn committed_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            context
                .step(self.committed(context.database(), events))
                .await?;
            Ok(true)
        })
    }

    /// Reconstructs scoped resyncs from unpublished progress after a failed publication or on takeover, even after outbox rows are gone.
    /// On takeover, inherited log and parked publication recover before the handler applies more events.
    /// A skipped range can include kinds the handler passes by. Their scopes still need resyncs.
    /// Repeats must be harmless. A handler with no publication effects can return `Ok(())`.
    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>>;

    /// Runs `resync` inside the job, returning `true` when recovery finished.
    fn resync_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            context
                .step(self.resync(context.database(), events))
                .await?;
            Ok(true)
        })
    }

    /// The key its `LogConsumerJob` runs under, fixed for the handler's lease key; `None` gives `events.<consumer name>`.
    fn job_key(&self) -> Option<&str> {
        None
    }

    /// How long the oldest unapplied event may wait, from its write, before a skip to the head.
    /// A saved fan-out finishes or parks before a skip.
    fn skip_after(&self) -> Option<Duration> {
        None
    }

    /// Runs in the skip's transaction with the result of the bounded scope read.
    /// Resync every live stream on every process on [`EventScopes::TooMany`].
    fn skipped<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _scopes: &'a EventScopes,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Ok(())))
    }
}

/// The library's handler version, then the host's, compared in that order.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HandlerVersion {
    pub library: i32,
    #[builder(default = 0)]
    pub host: i32,
}

/// Where a handler starts when it has no saved position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Start {
    Backfill,
    Head,
}

/// `Part` saves the last applied recipient so the event can resume from there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Applied {
    Done,
    Part { last_recipient: Uuid },
}

/// The result of a bounded read of tenant and optional space scopes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EventScopes {
    /// Every distinct scope in the range from the committed prefix.
    Named(Vec<(Uuid, Option<Uuid>)>),
    /// The scope limit (capped at 1,000) or event candidate budget prevents a complete answer.
    /// Resync every live stream on every process.
    TooMany,
}

/// Names the park code and displays it as `<code>` or `<code>:<step>`.
/// Parking uses [`APPLY_FAILED`] for an empty code, a NUL in either field, or more than 128 rendered characters.
#[derive(Clone, Copy, Debug, Error, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HandlerFailure {
    pub code: &'static str,
    #[builder(default = None)]
    pub step: Option<&'static str>,
}

impl Display for HandlerFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        if let Some(step) = self.step {
            write!(formatter, "{}:{step}", self.code)
        } else {
            formatter.write_str(self.code)
        }
    }
}
