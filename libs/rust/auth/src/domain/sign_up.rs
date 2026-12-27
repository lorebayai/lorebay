use chrono::{DateTime, Utc};
use lorebay_core::{TenantSlug, WriteOperation};
use lorebay_messages::Locale;
use lorebay_types::Secret;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use thiserror::Error;

use crate::AuthState;
use crate::database_accounts::PreparedPassword;
use crate::entity::setup_link;
use crate::hosted::DeviceHeaders;
use crate::repository::account::AccountRepository;
use crate::repository::setup_link::SetupLinkRepository;
use crate::sign_up_policy::{SignUpError as PolicyError, check_sign_up};

use super::account::{NewAccountRow, account_scoped_record, create_database_account};
use super::session::{
    SessionCreated, SessionError, SessionStart, SignInLanguages, write_session_and_device,
};
use super::write::{PreparedWrite, finish_write};

pub(crate) struct SignUp<'a> {
    pub details: SignUpDetails,
    pub code: &'a Secret<String>,
    pub code_hash: String,
    pub password: PreparedPassword,
    pub device: DeviceHeaders<'a>,
    pub language_detected: Option<Locale>,
    pub languages: SignInLanguages,
}

pub(crate) struct SignUpDetails {
    pub name: String,
    pub email: String,
    pub email_key: String,
    pub username: TenantSlug,
    pub time_zone: String,
}

#[derive(Debug, Error)]
pub(crate) enum SignUpError {
    #[error(transparent)]
    Account(anyhow::Error),
    #[error("An account already uses this address")]
    EmailInUse,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("This setup link has ended")]
    LinkEnded,
    #[error("Sign-up is not allowed")]
    NotAllowed,
    #[error(transparent)]
    Session(#[from] SessionError),
}

pub(crate) async fn sign_up(
    state: &AuthState,
    sign_up: &SignUp<'_>,
) -> Result<SessionCreated, SignUpError> {
    let transaction = state
        .database
        .begin_write()
        .await
        .map_err(anyhow::Error::from)?;
    let result = write_sign_up(state, &transaction, sign_up).await;
    finish_write(&state.library, transaction, result, "sign-up").await
}

pub(crate) async fn check_policy(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    address: &str,
    code: &Secret<String>,
) -> Result<(), SignUpError> {
    check_sign_up(state, transaction, address, Some(code))
        .await
        .map_err(|error| match error {
            PolicyError::NotAllowed => SignUpError::NotAllowed,
            PolicyError::Internal(error) => error.into(),
        })
}

pub(crate) fn check_link(
    state: &AuthState,
    link: Option<setup_link::Model>,
    email_key: Option<&str>,
) -> Result<setup_link::Model, SignUpError> {
    let link = link
        .filter(|link| link.account_id.is_none())
        .ok_or(SignUpError::NotAllowed)?;
    if link.used_at.is_some()
        || link.expires_at <= DateTime::<Utc>::from(state.clock.now())
        || link.signed_up_account_id.is_some()
    {
        return Err(SignUpError::LinkEnded);
    }
    if link
        .email_key
        .as_deref()
        .is_some_and(|key| Some(key) != email_key)
    {
        return Err(SignUpError::NotAllowed);
    }
    Ok(link)
}

pub(crate) async fn confirmed_address_in_use(
    transaction: &DatabaseTransaction,
    email_key: &str,
) -> Result<bool, anyhow::Error> {
    Ok(AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_verified_email_key(email_key)
        .await
        .map_err(anyhow::Error::from)?
        .is_some())
}

async fn write_sign_up(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    sign_up: &SignUp<'_>,
) -> Result<PreparedWrite<SessionCreated>, SignUpError> {
    let details = &sign_up.details;
    let links = SetupLinkRepository::builder()
        .connection(transaction)
        .build();
    let link = links
        .lock_by_code_hash(&sign_up.code_hash)
        .await
        .map_err(anyhow::Error::from)?;
    let link = check_link(state, link, Some(&details.email_key))?;
    check_policy(state, transaction, &details.email, sign_up.code).await?;
    if confirmed_address_in_use(transaction, &details.email_key).await? {
        return Err(SignUpError::EmailInUse);
    }

    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let verified = link.email_key.is_some();
    let row = NewAccountRow::builder()
        .name(details.name.clone())
        .email(Some(details.email.clone()))
        .email_key(verified.then(|| details.email_key.clone()))
        .email_verified_at(verified.then_some(now))
        .username_confirmed(true)
        .time_zone(details.time_zone.clone())
        .language_detected(sign_up.language_detected)
        .created_at(now)
        .build();
    let mut account = create_database_account(
        &state.library,
        transaction,
        &details.username,
        row,
        Some(&sign_up.password),
    )
    .await
    .map_err(SignUpError::Account)?;
    let mut update = link.into_active_model();
    update.signed_up_account_id = Set(Some(account.value));
    update.updated_at = Set(now);
    links.update(update).await.map_err(anyhow::Error::from)?;
    let session = write_session_and_device(
        state,
        transaction,
        account.value,
        &sign_up.device,
        SessionStart::builder()
            .languages(sign_up.languages.clone())
            .build(),
    )
    .await?;
    account.records.push(account_scoped_record(
        WriteOperation::CreateSession,
        account.value,
        "session",
        session.session_id,
    ));
    Ok(account.with_value(session))
}
