use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use lorebay_core::{LibraryState, Position, applied_event_ids_in, event_positions_in};
use lorebay_database::Database;
use lorebay_types::Secret;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::account_previous_email::ActiveModel;
use crate::repository::account_previous_email::AccountPreviousEmailRepository;

/// Whether an email-change event replaces a verified address.
pub const EMAIL_HAD_PREVIOUS_ADDRESS: &str = "had_previous_address";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviousEmailCleanup {
    /// Continues beyond this batch, including addresses that are not yet safe to remove.
    pub next: Option<Uuid>,
    pub removed: u64,
}

/// Reads retained recipients for trusted notification intake; debug output redacts addresses.
pub async fn previous_account_addresses_in(
    connection: &impl ConnectionTrait,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, Secret<String>>, DbErr> {
    let ids = event_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let rows = AccountPreviousEmailRepository::builder()
        .connection(connection)
        .build();
    let mut addresses = HashMap::new();
    for batch in ids.chunks(READ_BATCH) {
        addresses.extend(
            rows.by_events(batch)
                .await?
                .into_iter()
                .map(|row| (row.event_id, Secret::from(row.address))),
        );
    }
    Ok(addresses)
}

/// Commits nonempty address cleanup through the Host's transaction adapter.
pub async fn remove_applied_previous_account_addresses(
    database: &Database,
    library: &LibraryState,
    consumer: &str,
    after: Option<Uuid>,
    batch: u64,
) -> anyhow::Result<PreviousEmailCleanup> {
    let transaction = database.begin_write().await?;
    let result =
        remove_applied_previous_account_addresses_in(&transaction, consumer, after, batch).await;
    if result.as_ref().is_ok_and(|page| page.removed == 0) {
        transaction.rollback().await?;
        return result.map_err(Into::into);
    }
    finish_write(
        library,
        transaction,
        result
            .map(PreparedWrite::empty)
            .map_err(anyhow::Error::from),
        "previous-address retention",
    )
    .await
}

/// Claims one bounded batch after the supplied active consumer has fully applied each event.
// No database parameter limit requires 250: delete binds at most one ID per row,
// and `applied_event_ids_in` chunks its lookups at 500.
pub async fn remove_applied_previous_account_addresses_in(
    transaction: &DatabaseTransaction,
    consumer: &str,
    after: Option<Uuid>,
    batch: u64,
) -> Result<PreviousEmailCleanup, DbErr> {
    let repository = AccountPreviousEmailRepository::builder()
        .connection(transaction)
        .build();
    let rows = repository.page(after, batch).await?;
    let next = rows
        .last()
        .filter(|_| rows.len() as u64 == batch)
        .map(|row| row.event_id);
    let positions = rows
        .iter()
        .map(|row| {
            (
                row.event_id,
                Position {
                    xid: row.event_xid,
                    seq: row.event_seq,
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let eligible = applied_event_ids_in(transaction, consumer, &positions).await?;
    let removed = if eligible.is_empty() {
        0
    } else {
        repository.delete_ids(eligible).await?
    };
    Ok(PreviousEmailCleanup { next, removed })
}

pub(crate) async fn keep_previous_account_address(
    transaction: &DatabaseTransaction,
    event: Uuid,
    account: Uuid,
    address: String,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let position = event_positions_in(transaction, &[event])
        .await?
        .get(&event)
        .copied()
        .ok_or_else(|| DbErr::RecordNotFound("email-change event position".into()))?;
    AccountPreviousEmailRepository::builder()
        .connection(transaction)
        .build()
        .insert(ActiveModel {
            event_id: Set(event),
            account_id: Set(account),
            address: Set(address),
            event_xid: Set(position.xid),
            event_seq: Set(position.seq),
            created_at: Set(now.fixed_offset()),
        })
        .await
}

const READ_BATCH: usize = 500;
