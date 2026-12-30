use chrono::{DateTime, Utc};
use lorebay_core::{WriteOperation, WriteOutcome};
use sea_orm::{DatabaseTransaction, Set, SqlErr};
use serde_json::{Map, json};
use uuid::Uuid;

use super::events::{AccountEvent, AccountEventKind, append_account_event};
use super::{AccountInbound, InboundError};
use crate::domain::account::account_scoped_record;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::account_link::{self, RECOVERY};
use crate::domain::operator::invalidate_waiting_close_in;
use crate::domain::sign_up_discard;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::account;
use crate::previous_email::keep_previous_account_address;
use crate::repository::account::AccountRepository;
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::sign_up_policy::address::{address_key, normalized_address};
use crate::{AuthState, EMAIL_HAD_PREVIOUS_ADDRESS};

impl AccountInbound {
    /// Sets a verified address and records an account event when the address changes.
    /// Discards a competing unconfirmed sign-up in a separate write and retries once.
    pub async fn change_account_email(
        &self,
        account: Uuid,
        email: &str,
        verified_at: DateTime<Utc>,
    ) -> Result<(), InboundError> {
        let email = normalized_address(email).ok_or(InboundError::EmailUnavailable)?;
        let key = address_key(&self.state.identity.hash_key, &email);
        let mut retry = true;
        loop {
            let transaction = self.state.database.begin_write().await?;
            let result = self
                .prepare_email_change(&transaction, account, email.clone(), verified_at)
                .await;
            match finish_write(
                &self.state.library,
                transaction,
                result,
                "account email change",
            )
            .await
            {
                Err(InboundError::EmailUnavailable) if retry => {
                    retry = false;
                    sign_up_discard::discard(&self.state, Some(&key), None, None).await?;
                }
                result => return result,
            }
        }
    }

    /// Sets the verified address in the Host's write. Finish with the returned records or roll back on error.
    /// Pending sign-ups return `EmailUnavailable`; roll back, call `discard_unconfirmed_email`, then retry once.
    pub async fn change_account_email_in_write(
        &self,
        transaction: &DatabaseTransaction,
        account: Uuid,
        email: &str,
        verified_at: DateTime<Utc>,
    ) -> Result<WriteOutcome<()>, InboundError> {
        let email = normalized_address(email).ok_or(InboundError::EmailUnavailable)?;
        self.prepare_email_change(transaction, account, email, verified_at)
            .await
            .map(PreparedWrite::into_outcome)
    }

    /// For an address the Host verified, discards its unconfirmed sign-up in a separate write and journals its erasure.
    /// Finish or roll back any active write first; returns false for confirmed, setup-link or absent accounts.
    pub async fn discard_unconfirmed_email(&self, email: &str) -> Result<bool, InboundError> {
        let email = normalized_address(email).ok_or(InboundError::EmailUnavailable)?;
        let key = address_key(&self.state.identity.hash_key, &email);
        Ok(sign_up_discard::discard(&self.state, Some(&key), None, None).await?)
    }

    async fn prepare_email_change(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        email: String,
        verified_at: DateTime<Utc>,
    ) -> Result<PreparedWrite<()>, InboundError> {
        let prepared = self
            .apply_email_change(transaction, account_id, email.clone(), verified_at)
            .await?;
        AccountEmailChangeRepository::builder()
            .connection(transaction)
            .build()
            .delete_confirmed(account_id, &email, verified_at.fixed_offset())
            .await?;
        Ok(prepared)
    }

    async fn apply_email_change(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        email: String,
        verified_at: DateTime<Utc>,
    ) -> Result<PreparedWrite<()>, InboundError> {
        let accounts = AccountRepository::builder().connection(transaction).build();
        let account = accounts
            .lock_for_no_key_update(account_id)
            .await?
            .ok_or(InboundError::NotFound)?;
        refuse_inactive_account(transaction, account_id).await?;

        let key = address_key(&self.state.identity.hash_key, &email);
        let same_address = account.email_key.as_deref() == Some(key.as_str());
        if same_address && account.email_verified_at.is_some() {
            return Ok(PreparedWrite::empty(()));
        }

        account_link::end_in(
            transaction,
            account_id,
            &[RECOVERY, account_link::SIGN_UP, account_link::EMAIL_CHANGE],
        )
        .await?;

        let previous = account
            .email
            .clone()
            .filter(|_| account.email_verified_at.is_some());
        let mut update: account::ActiveModel = account.into();
        update.email_verified_at = Set(Some(verified_at.fixed_offset()));
        if same_address {
            accounts.update(update).await?;
            return Ok(PreparedWrite::empty(()));
        }

        let now = DateTime::<Utc>::from(self.state.clock.now());
        update.email = Set(Some(email));
        update.email_key = Set(Some(key));
        update.updated_at = Set(now.fixed_offset());
        accounts
            .update(update)
            .await
            .map_err(|error| match error.sql_err() {
                Some(SqlErr::UniqueConstraintViolation(_)) => InboundError::EmailUnavailable,
                _ => error.into(),
            })?;

        invalidate_waiting_close_in(transaction, account_id, self.state.clock.now()).await?;
        record_email_change(&self.state, transaction, account_id, previous, now).await?;
        let record = account_scoped_record(
            WriteOperation::ChangeProfile,
            account_id,
            "account",
            account_id,
        );
        Ok(PreparedWrite::records((), vec![record]))
    }
}

async fn record_email_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account: Uuid,
    previous: Option<String>,
    now: DateTime<Utc>,
) -> Result<(), InboundError> {
    let event = AccountEvent::builder()
        .account_id(account)
        .operation("ChangeProfile")
        .kind(AccountEventKind::EmailChanged)
        .metadata(Map::from_iter([(
            EMAIL_HAD_PREVIOUS_ADDRESS.into(),
            json!(previous.is_some()),
        )]))
        .occurred_at(now)
        .build();
    let id = append_account_event(&state.library, transaction, event).await?;
    if let Some(address) = previous {
        keep_previous_account_address(transaction, id, account, address, now).await?;
    }
    Ok(())
}
