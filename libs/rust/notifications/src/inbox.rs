use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_auth::raise_display_revision_in;
use lorebay_core::{Hint, LiveBus, Scope};
use lorebay_database::{Database, WriteError};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::pipeline::BusPublish;
use crate::repository::notification::{NotificationRows, StoredUpdate};
use crate::repository::notification_read::NotificationReadRows;
use crate::types::{ANSWER_NOT_SENT_KEY, SPACES_REMOVED, UpdateKind};
use crate::{Fields, INBOX_KIND};

pub(crate) use read::{
    InboxListOptions, InboxMarkError, InboxMarkTarget, InboxOrder, InboxReadError, MarkInboxCall,
    inbox_counts, list_inbox_page, mark_inbox_read, parse_inbox_code, show_inbox_update,
};
pub(crate) use render::{
    InboxActionResponse, InboxAgentResponse, InboxListItemResponse, InboxNamedResponse,
    InboxPageResponse, InboxRecordResponse, InboxSpaceResponse, InboxUpdateResponse,
};

/// Selects stored Inbox candidates for the account in one namespace.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxQuery {
    pub account_id: Uuid,
    /// The namespace's tenant. Its rows come with the account's own rows.
    pub tenant_id: Uuid,
    #[builder(default = None)]
    pub space_id: Option<Uuid>,
    /// The exact stored kind key, including any Host prefix.
    #[builder(default = None)]
    pub kind: Option<String>,
    #[builder(default = None)]
    pub agent_id: Option<Uuid>,
    /// Selects updates with IDs strictly below this ID.
    #[builder(default = None)]
    pub before: Option<Uuid>,
    pub limit: u64,
}

/// A stored candidate for presentation in the Inbox.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxUpdate {
    pub id: Uuid,
    pub code: String,
    pub type_key: String,
    /// The stored kind key, which can outlive its registration.
    pub kind: Option<String>,
    pub tenant_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub event_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub space_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub fields: Fields,
    pub read: bool,
}

/// The write or subsequent handoff that failed when marking Inbox updates.
#[derive(Debug, Error)]
pub enum MarkError {
    /// The read state change committed. Draining the queued hints can be retried.
    #[error("Inbox read state committed, but draining hints failed")]
    Drain(#[source] anyhow::Error),
    /// The bounded write failed before the handoff.
    #[error(transparent)]
    Write(#[from] WriteError<MarkOperationError>),
}

/// An operation that failed inside the mark write.
#[derive(Debug, Error)]
pub enum MarkOperationError {
    #[error("{0}")]
    Database(#[from] DbErr),
    #[error("publishing the Inbox hint failed")]
    Publish(#[source] anyhow::Error),
}

impl TryFrom<StoredUpdate> for InboxUpdate {
    type Error = DbErr;

    fn try_from(update: StoredUpdate) -> Result<Self, DbErr> {
        let StoredUpdate { row, read } = update;
        Ok(Self {
            id: row.id,
            code: row.code,
            type_key: row.type_key,
            kind: row.kind,
            tenant_id: row.tenant_id,
            person_id: row.person_id,
            event_id: row.event_id,
            occurred_at: row.occurred_at.to_utc(),
            space_id: row.space_id,
            agent_id: row.agent_id,
            fields: serde_json::from_value(row.fields)
                .map_err(|error| DbErr::Json(error.to_string()))?,
            read,
        })
    }
}

/// Lists active candidates newest first by ID.
/// The caller checks account and namespace access and decides which candidates to expose.
pub async fn list_inbox(
    connection: &impl ConnectionTrait,
    query: &InboxQuery,
) -> Result<Vec<InboxUpdate>, DbErr> {
    NotificationRows::new(connection)
        .list(query)
        .await?
        .into_iter()
        .map(InboxUpdate::try_from)
        .collect()
}

/// Finds an active candidate within the account by canonical code, returning `None` if absent.
/// Supply a code in the form returned by [`parse_update_code`](crate::parse_update_code).
/// The caller checks the candidate's namespace and access rights before exposing it.
pub async fn find_update(
    connection: &impl ConnectionTrait,
    account_id: Uuid,
    code: &str,
) -> Result<Option<InboxUpdate>, DbErr> {
    NotificationRows::new(connection)
        .find_code(account_id, code)
        .await?
        .map(InboxUpdate::try_from)
        .transpose()
}

/// Marks the account's active updates read and queues an Inbox hint when state changes.
/// The caller checks account and current namespace access before choosing IDs to mark.
pub async fn mark_read(
    database: &Database,
    bus: &dyn LiveBus,
    account_id: Uuid,
    ids: &[Uuid],
) -> Result<(), MarkError> {
    mark(database, bus, account_id, ids, ReadState::Read(Utc::now())).await
}

/// Marks the account's active updates unread and queues an Inbox hint when state changes.
/// The caller checks account and current namespace access before choosing IDs to mark.
pub async fn mark_unread(
    database: &Database,
    bus: &dyn LiveBus,
    account_id: Uuid,
    ids: &[Uuid],
) -> Result<(), MarkError> {
    mark(database, bus, account_id, ids, ReadState::Unread).await
}

/// Counts unread updates in the namespace with no space, a visible space, or removal from a space.
/// The caller checks account and namespace access before exposing a count.
pub async fn unread_count(
    connection: &impl ConnectionTrait,
    account_id: Uuid,
    tenant_id: Uuid,
    visible: &HashSet<Uuid>,
) -> Result<u64, DbErr> {
    NotificationRows::new(connection)
        .unread_count(account_id, tenant_id)
        .await?
        .into_iter()
        .filter(|(space, key, kind, _)| {
            space.is_none_or(|id| visible.contains(&id))
                || key == ANSWER_NOT_SENT_KEY
                || (key == SPACES_REMOVED && kind.as_deref() != Some(UpdateKind::Org.key()))
        })
        .try_fold(0_u64, |total, (_, _, _, count)| {
            u64::try_from(count)
                .map(|count| total + count)
                .map_err(|error| DbErr::Type(error.to_string()))
        })
}

mod read;
mod render;

// Leave room for ownership, generation and timestamp parameters under SQLite's bind limit.
const MARK_BATCH: usize = 500;

#[derive(Clone, Copy)]
pub(crate) enum ReadState {
    Read(DateTime<Utc>),
    Unread,
}

#[derive(Debug, Error)]
pub(crate) enum MarkWork {
    #[error("{0}")]
    Database(#[from] DbErr),
    #[error(transparent)]
    Publish(#[from] BusPublish),
}

impl From<WriteError<MarkWork>> for MarkError {
    fn from(error: WriteError<MarkWork>) -> Self {
        let error = match error {
            WriteError::Database(error) => WriteError::Database(error),
            WriteError::Operation(MarkWork::Database(error)) => {
                WriteError::Operation(MarkOperationError::Database(error))
            }
            WriteError::Operation(MarkWork::Publish(BusPublish(error))) => {
                WriteError::Operation(MarkOperationError::Publish(error))
            }
            WriteError::Timeout(error) => WriteError::Timeout(error),
        };
        Self::Write(error)
    }
}

async fn mark(
    database: &Database,
    bus: &dyn LiveBus,
    account_id: Uuid,
    ids: &[Uuid],
    state: ReadState,
) -> Result<(), MarkError> {
    database
        .write(async |tx| {
            mark_in(tx, bus, account_id, ids, state).await?;
            Ok::<_, MarkWork>(())
        })
        .await?;
    bus.drain(database, Duration::ZERO)
        .await
        .map_err(MarkError::Drain)
}

pub(crate) async fn mark_in(
    tx: &DatabaseTransaction,
    bus: &dyn LiveBus,
    account_id: Uuid,
    ids: &[Uuid],
    state: ReadState,
) -> Result<Vec<Uuid>, MarkWork> {
    let ids: Vec<_> = ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = NotificationReadRows::new(tx);
    let mut changed = Vec::new();
    for batch in ids.chunks(MARK_BATCH) {
        let updated = match state {
            ReadState::Read(now) => rows.insert(account_id, batch, now.fixed_offset()).await?,
            ReadState::Unread => rows.delete(account_id, batch).await?,
        };
        changed.extend(updated);
    }
    if !changed.is_empty() {
        let revision = raise_display_revision_in(tx, account_id).await?;
        let hint = Hint {
            scope: Scope::Account { account_id },
            // The revision makes a stream drop older display hints still on their way, so send `display` too.
            kinds: BTreeSet::from(["display".to_owned(), INBOX_KIND.to_owned()]),
        };
        bus.publish(tx, &[hint.with_display_revision(revision)])
            .await
            .map_err(BusPublish)?;
    }
    Ok(changed)
}
