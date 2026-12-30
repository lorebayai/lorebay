use std::time::SystemTime;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use lorebay_core::LibraryState;
use lorebay_database::{Database, begin_read};
use lorebay_messages::AccountLanguage;
use sea_orm::{ActiveEnum, DatabaseTransaction, IntoActiveModel, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::operator::{OperatorAct, OperatorActState, OperatorCommand, account_language, map_act};
use super::write::{PreparedWrite, finish_write};
use crate::entity::{operator_act, operator_act_recipient};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::operator_act::OperatorActRepository;
pub use crate::repository::operator_act_recipient::MessageRecipientState;
use crate::repository::operator_act_recipient::{OperatorActRecipientRepository, RECIPIENT_BATCH};

/// Act ID, fixed recipient account ID, and delivery state, in account ID order.
pub type OperatorActRecipientRow = (Uuid, Uuid, String);

#[derive(Clone, Copy, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MessageCounts {
    pub sent: u64,
    pub possibly_sent: u64,
    pub skipped: u64,
    pub left: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StartMessageInput {
    pub message_hash: String,
    pub confirm: u64,
    pub by_name: String,
    pub reason: String,
    pub now: SystemTime,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MessageLease {
    pub act_id: Uuid,
    pub lease_id: Uuid,
    pub now: SystemTime,
    pub until: SystemTime,
}

#[derive(Clone, Debug)]
pub enum MessageRecipient {
    Ready {
        account_id: Uuid,
        email: String,
        language: AccountLanguage,
    },
    Skipped {
        account_id: Uuid,
    },
}

impl MessageCounts {
    pub fn total(self) -> u64 {
        self.sent + self.possibly_sent + self.skipped + self.left
    }
}

/// Reads the fixed audience for a rerun, or counts eligible accounts without writing.
pub async fn preview_operator_message(
    database: &Database,
    hash: &str,
) -> Result<(Option<OperatorAct>, MessageCounts)> {
    let tx = begin_read(database.connection()).await?;
    let act = OperatorActRepository::builder()
        .connection(&tx)
        .build()
        .by_message_hash(hash)
        .await?;
    let counts = if let Some(act) = &act {
        message_counts_in(&tx, act.id).await?
    } else {
        MessageCounts {
            left: AccountRepository::builder()
                .connection(&tx)
                .build()
                .message_recipient_count()
                .await?,
            ..MessageCounts::default()
        }
    };
    tx.commit().await?;
    Ok((act.map(map_act), counts))
}

/// Fixes recipient account IDs atomically with the confirmed count; a hash race uses its winner.
pub async fn start_operator_message(
    database: &Database,
    library: &LibraryState,
    input: StartMessageInput,
) -> Result<OperatorAct> {
    let tx = database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let id = Uuid::now_v7();
        if acts.by_message_hash(&input.message_hash).await?.is_none() {
            insert_message(&acts, id, &input).await?;
        }
        let row = acts
            .by_message_hash(&input.message_hash)
            .await?
            .context("message act was not recorded")?;
        if row.id == id {
            fix_recipients(&tx, id, &input).await?;
        }
        let counts = message_counts_in(&tx, row.id).await?;
        ensure!(
            counts.total() == input.confirm,
            "recipient count is {}; --confirm was {}",
            counts.total(),
            input.confirm
        );
        Ok::<_, anyhow::Error>(PreparedWrite::empty(map_act(row)))
    }
    .await;
    finish_write(library, tx, outcome, "operator message start").await
}

/// Claims one sending lease; a completed message takes no lease.
pub async fn claim_operator_message(
    database: &Database,
    library: &LibraryState,
    lease: MessageLease,
) -> Result<bool> {
    let tx = database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let row = acts
            .lock_for_update(lease.act_id)
            .await?
            .context("message act no longer exists")?;
        ensure!(
            row.command == OperatorCommand::MessageSend.to_value(),
            "operator act is not a message"
        );
        ensure!(
            row.lease_until
                .is_none_or(|until| until <= DateTime::<Utc>::from(lease.now)),
            "another run is sending this message until {}",
            row.lease_until
                .map_or_else(|| "unknown".to_owned(), |at| at.to_rfc3339())
        );
        let counts = message_counts_in(&tx, lease.act_id).await?;
        if counts.left == 0 {
            let mut active = row.into_active_model();
            active.state = Set(OperatorActState::Done.to_value());
            acts.update(active).await?;
            return Ok::<_, anyhow::Error>(PreparedWrite::empty(false));
        }
        let now = DateTime::<Utc>::from(lease.now).fixed_offset();
        let until = DateTime::<Utc>::from(lease.until).fixed_offset();
        ensure!(
            acts.claim_message_lease(lease.act_id, lease.lease_id, (now, until))
                .await?
                == 1,
            "another run is sending this message until {}",
            row.lease_until
                .map_or_else(|| "unknown".to_owned(), |at| at.to_rfc3339())
        );
        Ok(PreparedWrite::empty(true))
    }
    .await;
    finish_write(library, tx, outcome, "operator message lease").await
}

/// Rechecks one account and renews our lease in the write that marks it before provider I/O.
pub async fn mark_operator_message_recipient(
    database: &Database,
    library: &LibraryState,
    lease: MessageLease,
    account_id: Uuid,
) -> Result<MessageRecipient> {
    let tx = database.begin_write().await?;
    let outcome = async {
        let recipients = OperatorActRecipientRepository::builder()
            .connection(&tx)
            .build();
        // Eligibility can change between sends; hold account before act, as account close does.
        let account = AccountRepository::builder()
            .connection(&tx)
            .build()
            .lock_for_no_key_update(account_id)
            .await?;
        let mut act = locked_message_lease(&tx, lease).await?.into_active_model();
        let now = DateTime::<Utc>::from(lease.now).fixed_offset();
        act.lease_until = Set(Some(DateTime::<Utc>::from(lease.until).fixed_offset()));
        act.updated_at = Set(now);
        OperatorActRepository::builder()
            .connection(&tx)
            .build()
            .update(act)
            .await?;
        let deleting = AccountChangeRepository::builder()
            .connection(&tx)
            .build()
            .deletion_by_account(account_id)
            .await?
            .is_some();
        let eligible = account
            .filter(|row| row.email_verified_at.is_some() && row.email.is_some() && !deleting);
        let state = if eligible.is_some() {
            MessageRecipientState::Marked
        } else {
            MessageRecipientState::Skipped
        };
        ensure!(
            recipients
                .set_state(
                    (lease.act_id, account_id),
                    (MessageRecipientState::Pending, state),
                    now
                )
                .await?
                == 1,
            "recipient is no longer pending"
        );
        let recipient = match eligible {
            Some(account) => MessageRecipient::Ready {
                account_id,
                language: account_language(&account),
                email: account.email.context("verified account has no address")?,
            },
            None => MessageRecipient::Skipped { account_id },
        };
        Ok::<_, anyhow::Error>(PreparedWrite::empty(recipient))
    }
    .await;
    finish_write(library, tx, outcome, "operator message mark").await
}

/// Records a provider answer only while this run still owns the lease.
pub async fn settle_operator_message_recipient(
    database: &Database,
    library: &LibraryState,
    lease: MessageLease,
    recipient: (Uuid, MessageRecipientState),
) -> Result<()> {
    let tx = database.begin_write().await?;
    let outcome = async {
        locked_message_lease(&tx, lease).await?;
        let now = DateTime::<Utc>::from(lease.now).fixed_offset();
        OperatorActRecipientRepository::builder()
            .connection(&tx)
            .build()
            .set_state(
                (lease.act_id, recipient.0),
                (MessageRecipientState::Marked, recipient.1),
                now,
            )
            .await?;
        Ok::<_, anyhow::Error>(PreparedWrite::empty(()))
    }
    .await;
    finish_write(library, tx, outcome, "operator message answer").await
}

/// Releases only this run's lease and marks an audience with no pending recipients done.
pub async fn release_operator_message(
    database: &Database,
    library: &LibraryState,
    lease: MessageLease,
) -> Result<MessageCounts> {
    let tx = database.begin_write().await?;
    let outcome = async {
        let acts = OperatorActRepository::builder().connection(&tx).build();
        let row = acts
            .lock_for_update(lease.act_id)
            .await?
            .context("message act no longer exists")?;
        ensure!(
            row.command == OperatorCommand::MessageSend.to_value(),
            "operator act is not a message"
        );
        let counts = message_counts_in(&tx, lease.act_id).await?;
        if row.lease_id == Some(lease.lease_id) {
            let mut active = row.into_active_model();
            active.lease_id = Set(None);
            active.lease_until = Set(None);
            active.updated_at = Set(DateTime::<Utc>::from(lease.now).fixed_offset());
            if counts.left == 0 {
                active.state = Set(OperatorActState::Done.to_value());
            }
            acts.update(active).await?;
        }
        Ok::<_, anyhow::Error>(PreparedWrite::empty(counts))
    }
    .await;
    finish_write(library, tx, outcome, "operator message release").await
}

/// Batch-loads the fixed audience and states for operator output, keeping erased account IDs.
pub async fn operator_act_recipients(
    database: &Database,
    ids: &[Uuid],
) -> Result<Vec<OperatorActRecipientRow>> {
    Ok(OperatorActRecipientRepository::builder()
        .connection(database.connection())
        .build()
        .for_acts(ids)
        .await?)
}

async fn insert_message(
    acts: &OperatorActRepository<'_, DatabaseTransaction>,
    id: Uuid,
    input: &StartMessageInput,
) -> Result<()> {
    let now = DateTime::<Utc>::from(input.now).fixed_offset();
    acts.insert_if_absent(operator_act::ActiveModel {
        id: Set(id),
        command: Set(OperatorCommand::MessageSend.to_value()),
        account_id: Set(None),
        proof_one: Set(None),
        proof_two: Set(None),
        by_name: Set(input.by_name.clone()),
        reason: Set(input.reason.clone()),
        state: Set(OperatorActState::Started.to_value()),
        message_hash: Set(Some(input.message_hash.clone())),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    })
    .await?;
    Ok(())
}

async fn fix_recipients(
    tx: &DatabaseTransaction,
    id: Uuid,
    input: &StartMessageInput,
) -> Result<()> {
    let ids = AccountRepository::builder()
        .connection(tx)
        .build()
        .message_recipient_ids()
        .await?;
    ensure!(
        u64::try_from(ids.len())? == input.confirm,
        "recipient count is {}; --confirm was {}",
        ids.len(),
        input.confirm
    );
    let repository = OperatorActRecipientRepository::builder()
        .connection(tx)
        .build();
    for batch in ids.chunks(RECIPIENT_BATCH) {
        let rows = batch
            .iter()
            .map(|account_id| operator_act_recipient::ActiveModel {
                act_id: Set(id),
                account_id: Set(*account_id),
                state: Set(MessageRecipientState::Pending.to_value()),
                created_at: Set(DateTime::<Utc>::from(input.now).fixed_offset()),
                updated_at: Set(DateTime::<Utc>::from(input.now).fixed_offset()),
            })
            .collect();
        repository.insert_many(rows).await?;
    }
    Ok(())
}

async fn message_counts_in(tx: &DatabaseTransaction, id: Uuid) -> Result<MessageCounts> {
    let mut counts = MessageCounts::default();
    for (state, count) in OperatorActRecipientRepository::builder()
        .connection(tx)
        .build()
        .counts(id)
        .await?
    {
        let target = match state.as_str() {
            "marked" => &mut counts.possibly_sent,
            "sent" => &mut counts.sent,
            "skipped" => &mut counts.skipped,
            _ => &mut counts.left,
        };
        *target = count.try_into()?;
    }
    Ok(counts)
}

async fn locked_message_lease(
    tx: &DatabaseTransaction,
    lease: MessageLease,
) -> Result<operator_act::Model> {
    let row = OperatorActRepository::builder()
        .connection(tx)
        .build()
        .lock_for_update(lease.act_id)
        .await?
        .context("message act no longer exists")?;
    ensure!(
        row.lease_id == Some(lease.lease_id)
            && row
                .lease_until
                .is_some_and(|at| at > DateTime::<Utc>::from(lease.now)),
        "message sending lease was lost"
    );
    Ok(row)
}
