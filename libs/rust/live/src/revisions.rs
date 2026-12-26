use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::hub::{State, wake_mailboxes};

/// Reads the current revisions of accounts with open streams.
pub trait DisplayRevisions: Send + Sync {
    fn read<'a>(&'a self, accounts: &'a [Uuid]) -> BoxFuture<'a, Result<HashMap<Uuid, i64>>>;
}

impl DisplayRevisions for Database {
    fn read<'a>(&'a self, accounts: &'a [Uuid]) -> BoxFuture<'a, Result<HashMap<Uuid, i64>>> {
        Box::pin(async move {
            Ok(lorebay_auth::display_revisions_in(self.connection(), accounts).await?)
        })
    }
}

pub(crate) async fn poll(
    state: Weak<State>,
    stop: CancellationToken,
    (revisions, every): (Arc<dyn DisplayRevisions>, Duration),
) {
    let mut tick = interval_at(Instant::now() + every, every);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => return,
            _ = tick.tick() => {}
        }
        let Some(hub) = state.upgrade() else { return };
        let accounts = hub.edit(|registry| registry.accounts());
        drop(hub);
        if accounts.is_empty() {
            continue;
        }
        let result = tokio::select! {
            biased;
            () = stop.cancelled() => return,
            result = revisions.read(&accounts) => result,
        };
        match (state.upgrade(), result) {
            (Some(hub), Ok(revisions)) => {
                wake_mailboxes(hub.edit(|registry| registry.advance(&revisions)))
            }
            (_, Err(error)) => tracing::warn!(%error, "Could not read stream display revisions"),
            (None, _) => return,
        }
    }
}
