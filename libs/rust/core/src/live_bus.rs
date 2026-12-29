use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use lorebay_database::Database;
use lorebay_jobs::JobContext;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// A kind that asks a stream to refetch what it shows of the scope.
pub const RESYNC_KIND: &str = "resync";

/// Fans hints out to every process's streams.
pub trait LiveBus: Send + Sync {
    fn capabilities(&self) -> LiveBusCapabilities;

    /// Writes hints to the live outbox in the publisher's transaction, so they exist exactly when it commits.
    fn publish<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>>;

    /// Hands outbox rows older than `age` to every process once each; a publisher calls it after its commit with `Duration::ZERO`.
    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>>;

    /// Hands at most one paced batch of outbox rows at or before `cutoff` to every process;
    /// returns `true` when callers should call again (may include after the last batch on in-process).
    /// Implementations without per-batch draining fall back to a full `drain` and return `Ok(false)`.
    fn drain_step<'a>(
        &'a self,
        database: &'a Database,
        cutoff: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        let age = Utc::now()
            .signed_duration_since(cutoff)
            .to_std()
            .unwrap_or(Duration::ZERO);
        Box::pin(async move {
            self.drain(database, age).await?;
            Ok(false)
        })
    }

    /// Hands a presence to every process, with no row.
    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>>;

    /// Wakes every process's log consumers.
    fn wake(&self) -> BoxFuture<'_, Result<()>>;

    /// Yields every message the bus carries from now on, from any process.
    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>>;
}

/// Says what kinds of thing changed in one scope; never an ID, key, text or count reaches a page.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder, Serialize, Deserialize)]
#[builder(field_defaults(setter(into)))]
pub struct Hint {
    pub scope: Scope,
    pub kinds: BTreeSet<String>,
}

const DISPLAY_REVISION: &str = "_display_revision=";

impl Hint {
    /// Attaches account delivery metadata that the hub removes before sending the hint.
    pub fn with_display_revision(mut self, revision: Option<i64>) -> Self {
        if let Some(revision) = revision {
            self.kinds.insert(format!("{DISPLAY_REVISION}{revision}"));
        }
        self
    }

    /// Removes delivery metadata, returning the highest revision covered by coalesced hints.
    pub fn take_display_revision(&mut self) -> Option<i64> {
        let mut highest = None;
        self.kinds.retain(|kind| {
            let Some(revision) = kind.strip_prefix(DISPLAY_REVISION) else {
                return true;
            };
            highest = highest.max(revision.parse().ok());
            false
        });
        highest
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveBusCapabilities {
    /// Whether a hint published on one process reaches the streams of every other.
    pub multi_replica: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveMessage {
    Hints(Vec<Hint>),
    Presence(Presence),
    Resync(Resync),
    Wake,
}

/// Who has a live view open, held in memory alone.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder, Serialize, Deserialize)]
#[builder(field_defaults(setter(into)))]
pub struct Presence {
    pub stream_id: Uuid,
    pub person_id: Uuid,
    pub live_view: Uuid,
    #[builder(default = PresenceState::default())]
    pub state: PresenceState,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceState {
    #[default]
    Here,
    Leaving,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Resync {
    All,
    Scopes(Vec<Scope>),
    Tenants(Vec<Uuid>),
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "scope")]
pub enum Scope {
    Account {
        account_id: Uuid,
    },
    /// Every stream on every process; only with the `resync` kind.
    All,
    LiveView {
        tenant_id: Uuid,
        object_id: Uuid,
    },
    Space {
        tenant_id: Uuid,
        space_id: Uuid,
    },
    Tenant {
        tenant_id: Uuid,
    },
}

/// Drains outbox rows at or before `cutoff` with one bounded `context.step` per paced claim.
/// Returns `true` when drained, or `false` if the job began stopping before finishing.
pub async fn drain_in_steps(
    bus: &dyn LiveBus,
    context: &JobContext,
    cutoff: DateTime<Utc>,
) -> Result<bool> {
    while !context.is_stopping() {
        if !context
            .step(bus.drain_step(context.database(), cutoff))
            .await?
        {
            return Ok(true);
        }
    }
    Ok(false)
}
