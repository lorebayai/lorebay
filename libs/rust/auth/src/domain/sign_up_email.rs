use std::collections::HashMap;

use chrono::{DateTime, Utc};
use lorebay_database::DatabaseTimeout;
use lorebay_http::RateLimitReservation;
use sea_orm::DatabaseTransaction;
use tokio::time::{Instant, timeout_at};

use super::account::{NewAccountRow, create_database_account};
use super::account_deletion::account_is_live_in;
use super::account_link::{self, IssueLink, SIGN_UP};
use super::sign_up::{SignUpDetails, SignUpError, unconfirmed};
use super::sign_up_discard;
use super::write::{PreparedWrite, finish_write};
use crate::database_accounts::PreparedPassword;
use crate::entity::account;
use crate::notification_reads::account_language_from;
use crate::rate_limit::reserve_address_email;
use crate::repository::account::AccountRepository;
use crate::repository::account_link::AccountLinkRepository;
use crate::sign_up_policy::address::address_key;
use crate::{AccountEmail, AccountEmailKind, AuthState, deleting_accounts_in};

pub(crate) async fn issue(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account: &account::Model,
    receipt: Option<String>,
    reservations: &mut Vec<RateLimitReservation>,
) -> anyhow::Result<Option<AccountEmail>> {
    let now = DateTime::<Utc>::from(state.clock.now());
    let address = account
        .email
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("account has no address"))?;
    let key = address_key(&state.identity.hash_key, address);
    account_link::issue_in(
        tx,
        IssueLink::builder()
            .account(account)
            .address_key(key.as_str())
            .purpose(SIGN_UP)
            .sign_up_hash(receipt)
            .hash_key(&state.identity.hash_key)
            .expires_at(now + state.settings.links.confirm)
            .now(now)
            .limiter(state.identity.rate_limits.as_ref())
            .window(&state.settings.email_address_window)
            .build(),
        reservations,
    )
    .await
}

pub(crate) async fn complete<T, E: From<anyhow::Error>>(
    state: &AuthState,
    tx: DatabaseTransaction,
    result: Result<PreparedWrite<T>, E>,
    reservations: Vec<RateLimitReservation>,
) -> Result<T, E> {
    let outcome = finish_write(&state.library, tx, result, "sign-up email").await;
    if outcome.is_err() {
        for reservation in reservations {
            if state
                .identity
                .rate_limits
                .release_reservation(reservation)
                .await
                .is_err()
            {
                tracing::warn!("could not release account link attempt");
            }
        }
    }
    outcome
}

pub(crate) fn send(state: &AuthState, email: Option<AccountEmail>) {
    if let Some(email) = email
        && let Some(mail) = state
            .identity
            .database_accounts
            .as_ref()
            .and_then(|store| store.account_mail())
    {
        tokio::spawn(async move {
            mail.send(email).await;
        });
    }
}

pub(crate) struct OpenSignUp<'a> {
    pub details: &'a SignUpDetails,
    pub password: &'a PreparedPassword,
    pub receipt: &'a str,
    pub replaces: Option<&'a lorebay_types::Secret<String>>,
    pub language: Option<lorebay_messages::Locale>,
}

pub(crate) async fn open(
    state: &AuthState,
    input: OpenSignUp<'_>,
    deadline: Instant,
) -> Result<(), SignUpError> {
    if Instant::now() >= deadline {
        return Err(SignUpError::Internal(DatabaseTimeout.into()));
    }
    sign_up_discard::discard(
        state,
        Some(&input.details.email_key),
        input.replaces,
        Some(deadline),
    )
    .await?;
    let mut retry = true;
    let email = loop {
        if Instant::now() >= deadline {
            return Err(SignUpError::Internal(DatabaseTimeout.into()));
        }
        let tx = timeout_at(deadline, state.database.begin_write())
            .await
            .map_err(|_| SignUpError::Internal(DatabaseTimeout.into()))??;
        let mut reservations = Vec::new();
        let result =
            match timeout_at(deadline, open_in(state, &tx, &input, &mut reservations)).await {
                Ok(result) if Instant::now() < deadline => result,
                _ => Err(SignUpError::Internal(DatabaseTimeout.into())),
            };
        let outcome = complete(state, tx, result, reservations).await;
        match outcome {
            Err(SignUpError::Account(error))
                if super::sign_up::address_conflict(&error) && retry =>
            {
                retry = false;
                sign_up_discard::discard(
                    state,
                    Some(&input.details.email_key),
                    input.replaces,
                    Some(deadline),
                )
                .await?;
            }
            Err(SignUpError::Account(error)) if super::sign_up::address_conflict(&error) => {
                return Err(SignUpError::Internal(DatabaseTimeout.into()));
            }
            result => break result?,
        }
    };
    send(state, email);
    Ok(())
}

async fn open_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    input: &OpenSignUp<'_>,
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<PreparedWrite<Option<AccountEmail>>, SignUpError> {
    let details = input.details;
    super::sign_up::policy(state, tx, &details.email, None).await?;
    let accounts = AccountRepository { connection: tx };
    if let Some(account) = accounts
        .by_email_key(&details.email_key)
        .await?
        .filter(|account| !unconfirmed(account))
    {
        let email = existing(state, tx, &account, reservations).await?;
        return Ok(PreparedWrite::empty(email));
    }
    let now = DateTime::<Utc>::from(state.clock.now()).fixed_offset();
    let row = NewAccountRow::builder()
        .name(details.name.clone())
        .email(Some(details.email.clone()))
        .email_key(Some(details.email_key.clone()))
        .username_confirmed(true)
        .time_zone(details.time_zone.clone())
        .language_detected(input.language)
        .created_at(now)
        .build();
    let created = create_database_account(
        &state.library,
        tx,
        &details.username,
        row,
        Some(input.password),
    )
    .await
    .map_err(SignUpError::Account)?;
    let account = accounts
        .by_id(created.value)
        .await?
        .ok_or_else(|| anyhow::anyhow!("new account disappeared"))?;
    let hash = state
        .identity
        .hash_key
        .keyed_hash(sign_up_discard::RECEIPT_LABEL, input.receipt);
    let email = issue(state, tx, &account, Some(hash.clone()), reservations).await?;
    if email.is_none() {
        account_link::save_receipt_in(
            tx,
            account.id,
            hash,
            now.to_utc() + state.settings.links.confirm,
            now.to_utc(),
        )
        .await?;
    }
    Ok(created.with_value(email))
}

async fn existing(
    state: &AuthState,
    tx: &DatabaseTransaction,
    account: &account::Model,
    reservations: &mut Vec<RateLimitReservation>,
) -> anyhow::Result<Option<AccountEmail>> {
    let Some(locked) = (AccountRepository { connection: tx })
        .lock_for_no_key_update(account.id)
        .await?
    else {
        return Ok(None);
    };
    if locked.email_key != account.email_key
        || unconfirmed(&locked)
        || locked.stopped_at.is_some()
        || !account_is_live_in(tx, locked.id).await?
    {
        return Ok(None);
    }
    let account = &locked;
    let Some(address) = account.email.as_ref() else {
        return Ok(None);
    };
    let key = address_key(&state.identity.hash_key, address);
    if !reserve_address_email(
        tx,
        &state.identity.hash_key,
        state.identity.rate_limits.as_ref(),
        &state.settings.email_address_window,
        (&key, reservations),
    )
    .await?
    {
        return Ok(None);
    }
    Ok(Some(
        AccountEmail::builder()
            .kind(AccountEmailKind::ExistingAccount)
            .address(address.clone())
            .code(lorebay_types::Secret::from(String::new()))
            .expires_at(DateTime::<Utc>::from(state.clock.now()))
            .language(account_language_from(
                account.language.as_deref(),
                account.language_detected.as_deref(),
            ))
            .time_zone(account.time_zone.clone())
            .build(),
    ))
}

pub(crate) async fn resend(
    state: &AuthState,
    email: &str,
    deadline: Instant,
) -> anyhow::Result<()> {
    if Instant::now() >= deadline {
        return Err(DatabaseTimeout.into());
    }
    let tx = timeout_at(deadline, state.database.begin_write())
        .await
        .map_err(|_| DatabaseTimeout)??;
    let mut reservations = Vec::new();
    let result = match timeout_at(deadline, resend_in(state, &tx, email, &mut reservations)).await {
        Ok(result) if Instant::now() < deadline => result.map(PreparedWrite::empty),
        _ => Err(DatabaseTimeout.into()),
    };
    let emails = complete::<_, anyhow::Error>(state, tx, result, reservations).await?;
    for email in emails {
        send(state, email);
    }
    Ok(())
}

async fn resend_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    email: &str,
    reservations: &mut Vec<RateLimitReservation>,
) -> anyhow::Result<Vec<Option<AccountEmail>>> {
    let accounts = AccountRepository { connection: tx };
    let mut ids: Vec<_> = accounts
        .unverified_by_email(email)
        .await?
        .into_iter()
        .map(|account| account.id)
        .collect();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let locked: Vec<_> = accounts
        .lock_for_no_key_update_by_ids(&ids)
        .await?
        .into_iter()
        .filter(|account| {
            account.email.as_deref() == Some(email)
                && account.email_verified_at.is_none()
                && account.stopped_at.is_none()
        })
        .collect();
    let live_ids: Vec<_> = locked.iter().map(|account| account.id).collect();
    if live_ids.is_empty() {
        return Ok(Vec::new());
    }
    let deleting = deleting_accounts_in(tx, &live_ids).await?;
    let live: Vec<_> = locked
        .into_iter()
        .filter(|account| !deleting.contains(&account.id))
        .collect();
    let existing_ids: Vec<_> = live.iter().map(|account| account.id).collect();
    if existing_ids.is_empty() {
        return Ok(Vec::new());
    }
    let receipts: HashMap<_, _> = (AccountLinkRepository { connection: tx })
        .by_accounts(&existing_ids, SIGN_UP)
        .await?
        .into_iter()
        .filter_map(|link| link.sign_up_hash.map(|hash| (link.account_id, hash)))
        .collect();
    let mut mails = Vec::new();
    // Several setup accounts can wait on one address; each email reserves its own daily slot and link.
    for account in &live {
        let receipt = receipts.get(&account.id).cloned();
        mails.push(issue(state, tx, account, receipt, reservations).await?);
    }
    Ok(mails)
}
