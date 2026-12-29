use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::WriteOperation;
use lorebay_types::{hidden_chars, is_unseen, is_visible};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, TransactionTrait};
use uuid::Uuid;

use super::usernames::suggest_username;
use super::{AccountInbound, InboundError, OutsideAccount};
use crate::begin_org_write;
use crate::domain::account::{
    NewAccountRow, PersonalAccountIds, account_scoped_record, write_personal_account,
};
use crate::domain::account_deletion::{refuse_deleted_identity, refuse_inactive_account};
use crate::domain::primary_key;
use crate::domain::sign_up::{address_conflict, unconfirmed};
use crate::domain::sign_up_discard;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, account_identity};
use crate::repository::account::AccountRepository;
use crate::repository::account_identity::AccountIdentityRepository;
use crate::sign_up_policy::address::{address_key, normalized_address};
use crate::sign_up_policy::check_sign_up;

impl AccountInbound {
    /// Finds or makes the account of an outside identity, idempotent on issuer and subject.
    pub async fn ensure_account(&self, outside: OutsideAccount) -> Result<Uuid, InboundError> {
        let database = &self.state.database;
        let read = database.connection().begin().await?;
        let existing = account_id_for(&read, &outside).await?;
        if let Some(account_id) = existing {
            refuse_inactive_account(&read, account_id).await?;
        }
        read.commit().await?;
        if let Some(account_id) = existing {
            return Ok(account_id);
        }

        let address = outside
            .email
            .as_deref()
            .filter(|_| outside.email_verified)
            .and_then(normalized_address)
            .ok_or(InboundError::ProviderEmailUnverified)?;
        let key = address_key(&self.state.identity.hash_key, &address);

        if self.has_discardable_pending(&address, &key).await? {
            sign_up_discard::discard(&self.state, Some(&key), None, None).await?;
        }

        let mut retry = true;
        loop {
            let transaction = begin_org_write(database).await?;
            match self
                .ensure_account_in(transaction, outside.clone(), &address, &key)
                .await
            {
                Err(InboundError::Internal(error)) if address_conflict(&error) && retry => {
                    retry = false;
                    sign_up_discard::discard(&self.state, Some(&key), None, None).await?;
                }
                Err(InboundError::Internal(error)) if address_conflict(&error) => {
                    return Err(InboundError::EmailUnavailable);
                }
                result => return result,
            }
        }
    }

    async fn has_discardable_pending(
        &self,
        address: &str,
        key: &str,
    ) -> Result<bool, InboundError> {
        let read = self.state.database.connection().begin().await?;
        let pending = AccountRepository::builder()
            .connection(&read)
            .build()
            .by_email_key(key)
            .await?
            .is_some_and(|account| unconfirmed(&account));
        if pending {
            check_sign_up(&self.state, &read, address, None).await?;
        }
        read.commit().await?;
        Ok(pending)
    }

    async fn ensure_account_in(
        &self,
        transaction: DatabaseTransaction,
        outside: OutsideAccount,
        address: &str,
        key: &str,
    ) -> Result<Uuid, InboundError> {
        // Another request may have linked this identity before the write lock was acquired.
        if let Some(account_id) = account_id_for(&transaction, &outside).await? {
            lock_active_account(&transaction, account_id).await?;
            self.state.database.commit_write(transaction).await?;
            return Ok(account_id);
        }
        let accounts = AccountRepository::builder()
            .connection(&transaction)
            .build();
        // The holder can disappear or change its address between lookup and lock.
        if let Some(candidate) = accounts.by_verified_email_key(key).await?
            && let Some(holder) = accounts.lock_key_share(candidate.id).await?
            && holder.email_key.as_deref() == Some(key)
            && holder.email_verified_at.is_some()
        {
            refuse_inactive_account(&transaction, holder.id).await?;
            let now = DateTime::<Utc>::from(self.state.clock.now()).fixed_offset();
            link_identity(&transaction, outside, holder.id, now).await?;
            self.state.database.commit_write(transaction).await?;
            return Ok(holder.id);
        }

        let result = async {
            check_sign_up(&self.state, &transaction, address, None).await?;
            self.prepare_account_creation(&transaction, outside, address.to_owned(), key.to_owned())
                .await
        }
        .await;
        finish_write(
            &self.state.library,
            transaction,
            result,
            "inbound account creation",
        )
        .await
    }

    pub(crate) async fn prepare_account_creation(
        &self,
        transaction: &DatabaseTransaction,
        outside: OutsideAccount,
        address: String,
        key: String,
    ) -> Result<PreparedWrite<Uuid>, InboundError> {
        let claimed_name = outside.name.as_deref().and_then(shown_claim);
        let claimed_username = outside.username.as_deref().and_then(shown_claim);
        let username = suggest_username(
            transaction,
            claimed_username.as_deref(),
            claimed_name.as_deref(),
            self.state.library.settings().core.new_name_tries,
        )
        .await
        .map_err(anyhow::Error::from)?;
        let name_limit = self.state.library.settings().core.texts.name;
        let name = claimed_name
            .as_deref()
            .map(|name| {
                let end = name
                    .char_indices()
                    .nth(name_limit)
                    .map_or(name.len(), |(index, _)| index);
                name[..end].trim()
            })
            .unwrap_or(username.as_str());

        let ids = PersonalAccountIds::builder()
            .account_id(primary_key())
            .tenant_id(primary_key())
            .person_id(primary_key())
            .build();
        let now = DateTime::<Utc>::from(self.state.clock.now()).fixed_offset();
        let row = NewAccountRow::builder()
            .name(name)
            .time_zone("UTC")
            .email(Some(address))
            .email_key(Some(key))
            .email_verified_at(Some(now))
            .username_confirmed(false)
            .created_at(now)
            .build();
        let mut outcome = self
            .state
            .library
            .run_write_in_transaction(transaction, async |write| {
                let linked_at = write_personal_account(write, &ids, &username, row).await?;
                link_identity(write.transaction(), outside, ids.account_id, linked_at).await?;
                Ok::<_, InboundError>(ids.account_id)
            })
            .await?;
        outcome.records.insert(
            0,
            account_scoped_record(
                WriteOperation::CreateAccount,
                ids.account_id,
                "account",
                ids.account_id,
            ),
        );
        Ok(PreparedWrite::from(outcome))
    }
}

/// A claim as it may be shown: visible text that holds no email address.
fn shown_claim(claim: &str) -> Option<String> {
    // Control characters (a NUL would fail sign-in) and line/paragraph separators act as word breaks.
    let mut text = claim.replace(
        |character: char| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'),
        " ",
    );
    let hidden: Vec<_> = hidden_chars(&text).map(|(range, _)| range).collect();
    for range in hidden.into_iter().rev() {
        text.replace_range(range, "");
    }
    // Tags stay for regional flag emoji; `is_visible` rejects them on their own.
    text.retain(|character| {
        !is_unseen(character) || matches!(character, '\u{E0000}'..='\u{E007F}')
    });
    let text = text.trim();
    let visible = text.chars().any(is_visible);
    let address = text.split_whitespace().any(has_address);
    (visible && !address).then(|| text.to_owned())
}

// Catches malformed addresses such as `maya@acme.com.` or `maya@acme.com@broker`
// without loosening sign-up's own `normalized_address` check.
fn has_address(word: &str) -> bool {
    let mut parts = word.split('@').filter(|part| !part.is_empty());
    let Some(mut local) = parts.next() else {
        return false;
    };
    for domain in parts {
        let candidate = format!("{local}@{}", domain.trim_matches('.'));
        if normalized_address(&candidate).is_some() {
            return true;
        }
        local = domain;
    }
    false
}

async fn account_id_for(
    transaction: &DatabaseTransaction,
    outside: &OutsideAccount,
) -> Result<Option<Uuid>, InboundError> {
    let identity = AccountIdentityRepository::builder()
        .connection(transaction)
        .build()
        .by_pair(&outside.issuer, &outside.subject)
        .await?;
    if let Some(identity) = identity {
        return Ok(Some(identity.account_id));
    }

    refuse_deleted_identity(transaction, &outside.issuer, &outside.subject).await?;
    Ok(None)
}

async fn lock_active_account(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<account::Model, InboundError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts
        .lock_key_share(account_id)
        .await?
        .ok_or(InboundError::AccountDeleted)?;
    refuse_inactive_account(transaction, account_id).await?;
    Ok(account)
}

pub(crate) async fn link_identity(
    transaction: &DatabaseTransaction,
    outside: OutsideAccount,
    account_id: Uuid,
    linked_at: DateTime<FixedOffset>,
) -> Result<(), DbErr> {
    let identity = account_identity::Model {
        account_id,
        issuer: outside.issuer,
        subject: outside.subject,
        linked_at,
        id: primary_key(),
        provider: None,
        address: None,
    };
    AccountIdentityRepository::builder()
        .connection(transaction)
        .build()
        .insert(identity.into_active_model())
        .await
}
