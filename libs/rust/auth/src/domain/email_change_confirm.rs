use chrono::{DateTime, Utc};
use lorebay_database::begin_read;
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;

use super::account_deletion::account_is_live_in;
use super::account_link::{self, EMAIL_CHANGE, EMAIL_CHANGE_LABEL};
use super::sign_up_discard;
use super::write::{PreparedWrite, finish_write};
use crate::repository::account::AccountRepository;
use crate::repository::account_link::AccountLinkRepository;
use crate::sign_up_policy::address::address_key;
use crate::{AccountInbound, AuthState, InboundError};

pub(crate) async fn confirm(state: &AuthState, code: &Secret<String>) -> Result<(), InboundError> {
    let address = confirmable_address(state, code).await?;
    let key = address_key(&state.identity.hash_key, &address);
    sign_up_discard::discard(state, Some(&key), None, None).await?;
    let mut retry = true;
    loop {
        let tx = state.database.begin_write().await?;
        let result = confirm_in(state, &tx, code).await;
        match finish_write(&state.library, tx, result, "email change confirmation").await {
            Err(InboundError::EmailUnavailable) if retry => {
                retry = false;
                sign_up_discard::discard(state, Some(&key), None, None).await?;
            }
            Err(
                InboundError::EmailUnavailable
                | InboundError::AccountDeleted
                | InboundError::AccountStopped,
            ) => return Err(InboundError::NotFound),
            result => return result,
        }
    }
}

pub(crate) async fn confirmable_address(
    state: &AuthState,
    code: &Secret<String>,
) -> Result<String, InboundError> {
    let tx = begin_read(state.database.connection()).await?;
    let hash = state
        .identity
        .hash_key
        .keyed_hash(EMAIL_CHANGE_LABEL, code.expose());
    let link = (AccountLinkRepository { connection: &tx })
        .by_hash(EMAIL_CHANGE, &hash)
        .await?
        .filter(|link| link.expires_at.to_utc() > DateTime::<Utc>::from(state.clock.now()))
        .ok_or(InboundError::NotFound)?;
    let account = (AccountRepository { connection: &tx })
        .by_id(link.account_id)
        .await?
        .ok_or(InboundError::NotFound)?;
    if account.stopped_at.is_some() || !account_is_live_in(&tx, account.id).await? {
        return Err(InboundError::NotFound);
    }
    let address = link.new_address.ok_or(InboundError::NotFound)?;
    tx.commit().await?;
    Ok(address)
}

async fn confirm_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    code: &Secret<String>,
) -> Result<PreparedWrite<()>, InboundError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let link = account_link::take_in(tx, &state.identity.hash_key, code, EMAIL_CHANGE, now)
        .await?
        .ok_or(InboundError::NotFound)?;
    let address = link.new_address.ok_or(InboundError::NotFound)?;
    AccountInbound::new(state.clone())
        .change_account_email_in_write(tx, link.account_id, &address, now)
        .await
        .map(PreparedWrite::from)
}
