use chrono::{DateTime, Utc};
use lorebay_core::WriteOperation;
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;

use super::account::account_scoped_record;
use super::account_deletion::account_is_live_in;
use super::account_link::{self, SIGN_UP, SIGN_UP_LABEL};
use super::session::{
    SessionCreated, SessionError, SessionStart, SignInLanguages, write_session_and_device,
};
use super::write::{PreparedWrite, finish_write};
use crate::hosted::DeviceHeaders;
use crate::repository::account::AccountRepository;
use crate::repository::account_link::AccountLinkRepository;
use crate::sign_up_policy::address::address_key;
use crate::{AccountInbound, AuthState, InboundError};

pub(crate) async fn create_session(
    state: &AuthState,
    code: &Secret<String>,
    device: &DeviceHeaders<'_>,
    languages: SignInLanguages,
) -> Result<SessionCreated, SessionError> {
    let key = confirmable_address(state, code).await?;
    if let Some(key) = &key {
        super::sign_up_discard::discard(state, Some(key), None, None).await?;
    }
    let mut retry = true;
    loop {
        let tx = state.database.begin_write().await?;
        let result = confirm_in(state, &tx, code, device, &languages).await;
        match finish_write(&state.library, tx, result, "email confirmation").await {
            Err(SessionError::Inbound(InboundError::EmailUnavailable)) if retry => {
                retry = false;
                if let Some(key) = &key {
                    super::sign_up_discard::discard(state, Some(key), None, None).await?;
                }
            }
            Err(SessionError::Inbound(InboundError::EmailUnavailable)) => {
                return Err(SessionError::NotFound);
            }
            result => return result,
        }
    }
}

async fn confirmable_address(
    state: &AuthState,
    code: &Secret<String>,
) -> Result<Option<String>, SessionError> {
    let tx = lorebay_database::begin_read(state.database.connection()).await?;
    let hash = state
        .identity
        .hash_key
        .keyed_hash(SIGN_UP_LABEL, code.expose());
    let link = (AccountLinkRepository { connection: &tx })
        .by_hash(SIGN_UP, &hash)
        .await?
        .filter(|link| link.expires_at.to_utc() > DateTime::<Utc>::from(state.clock.now()))
        .ok_or(SessionError::NotFound)?;
    let account = (AccountRepository { connection: &tx })
        .by_id(link.account_id)
        .await?
        .ok_or(SessionError::NotFound)?;
    if account.stopped_at.is_some() || !account_is_live_in(&tx, account.id).await? {
        return Err(SessionError::NotFound);
    }
    let key = if account.email_key.is_none() {
        account
            .email
            .map(|email| address_key(&state.identity.hash_key, &email))
    } else {
        None
    };
    tx.commit().await?;
    Ok(key)
}

async fn confirm_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    code: &Secret<String>,
    device: &DeviceHeaders<'_>,
    languages: &SignInLanguages,
) -> Result<PreparedWrite<SessionCreated>, SessionError> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let link = account_link::take_in(tx, &state.identity.hash_key, code, SIGN_UP, now)
        .await?
        .ok_or(SessionError::NotFound)?;
    let account = (AccountRepository { connection: tx })
        .by_id(link.account_id)
        .await?
        .ok_or(SessionError::NotFound)?;
    let email = account.email.ok_or(SessionError::NotFound)?;
    let outcome = AccountInbound::new(state.clone())
        .change_account_email_in_write(tx, link.account_id, &email, now)
        .await?;
    let created = write_session_and_device(
        state,
        tx,
        link.account_id,
        device,
        SessionStart::builder()
            .method("email_link")
            .languages(languages.clone())
            .build(),
    )
    .await?;
    let mut prepared = PreparedWrite::from(outcome).with_value(created);
    prepared.records.push(account_scoped_record(
        WriteOperation::CreateSession,
        link.account_id,
        "session",
        prepared.value.session_id,
    ));
    Ok(prepared)
}
