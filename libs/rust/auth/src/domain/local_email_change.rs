use std::slice;

use chrono::{DateTime, Utc};
use lorebay_core::{FreshAction, FreshAsk, FreshNeed, WriteOperation};
use lorebay_http::{Claim, RateLimitReservation, RecordedOutcome, claim_write};
use lorebay_types::LimiterKey;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::account::account_scoped_record;
use super::account_link::{self, EMAIL_CHANGE, IssueLink};
use super::email_change::{EmailChangeError, EmailChangeInput, store_pending_change};
use super::profile::lock_profile_account;
use super::session::retry_at;
use super::sign_up_email::{complete, send};
use super::write::PreparedWrite;
use crate::AccountChangeError::EmailUnavailable;
use crate::entity::account;
use crate::fresh_sign_in::{FreshCaller, FreshSignIn, Freshness, freshness};
use crate::rate_limit::{EMAIL_CHANGE_PREFIX, RateLimitError, check_rate_limit};
use crate::repository::account::AccountRepository;
use crate::sign_up_policy::address::address_key;
use crate::{AccountEmail, AuthState};

pub(crate) async fn request(
    state: &AuthState,
    input: &EmailChangeInput,
) -> Result<Option<Uuid>, EmailChangeError> {
    let tx = state.database.begin_write().await?;
    let mut reservations = Vec::new();
    let result = request_in(state, &tx, input, &mut reservations).await;
    match complete(state, tx, result, reservations).await {
        Ok((pending, mail)) => {
            send(state, mail);
            Ok(pending)
        }
        Err(EmailChangeError::Store(EmailUnavailable)) => {
            let limiter_key = account_limiter_key(state, input.account_id);
            match check_rate_limit(
                state.identity.rate_limits.as_ref(),
                &limiter_key,
                &state.settings.sign_up_window,
            )
            .await
            {
                Ok(()) | Err(RateLimitError::Exceeded { .. }) => {
                    Err(EmailChangeError::Store(EmailUnavailable))
                }
                Err(RateLimitError::Unavailable(error)) => {
                    Err(EmailChangeError::Unavailable(error))
                }
            }
        }
        Err(error) => Err(error),
    }
}

async fn request_in(
    state: &AuthState,
    tx: &DatabaseTransaction,
    input: &EmailChangeInput,
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<PreparedWrite<(Option<Uuid>, Option<AccountEmail>)>, EmailChangeError> {
    let keyed = input
        .keyed
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("email change needs a key"))?;
    let claim = claim_write(tx, keyed).await?;
    state.library.allow_account_call(tx, &input.call).await??;
    let account = lock_profile_account(state, tx, input.account_id, None).await?;
    let run = match claim {
        Claim::Recorded(outcome) => {
            return Ok(PreparedWrite::empty((
                outcome.result_ids.first().copied(),
                None,
            )));
        }
        Claim::Fresh(run) => run,
    };
    state
        .library
        .allow_account_write(tx, input.account_id, WriteOperation::ChangeProfile)
        .await??;
    let key = address_key(&state.identity.hash_key, &input.address);
    let result =
        if account.email_key.as_deref() == Some(&key) && account.email_verified_at.is_some() {
            (None, None)
        } else {
            check_freshness(state, tx, input).await?;
            issue_change(state, tx, (&account, input, &key), reservations).await?
        };
    run.record(
        tx,
        &RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(result.0.into_iter().collect::<Vec<_>>())
            .build(),
    )
    .await?;
    let records = result
        .0
        .map(|_| {
            account_scoped_record(
                WriteOperation::ChangeProfile,
                input.account_id,
                "account",
                input.account_id,
            )
        })
        .into_iter()
        .collect();
    Ok(PreparedWrite::records(result, records))
}

async fn issue_change(
    state: &AuthState,
    tx: &DatabaseTransaction,
    (account, input, key): (&account::Model, &EmailChangeInput, &str),
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<(Option<Uuid>, Option<AccountEmail>), EmailChangeError> {
    let limiter_key = account_limiter_key(state, input.account_id);
    state
        .settings
        .sign_up_window
        .reserve(
            state.identity.rate_limits.as_ref(),
            tx,
            &limiter_key,
            reservations,
        )
        .await
        .map_err(|error| match error {
            RateLimitError::Exceeded { retry_after } => retry_at(state.clock.as_ref(), retry_after)
                .map(|retry_at| EmailChangeError::Locked {
                    retry_after,
                    retry_at,
                })
                .unwrap_or_else(EmailChangeError::Unavailable),
            RateLimitError::Unavailable(error) => EmailChangeError::Unavailable(error),
        })?;
    if (AccountRepository { connection: tx })
        .by_verified_email_key(key)
        .await?
        .is_some()
    {
        return Err(EmailChangeError::Store(EmailUnavailable));
    }
    let now = DateTime::<Utc>::from(state.clock.now());
    let mail = account_link::issue_in(
        tx,
        IssueLink::builder()
            .account(account)
            .purpose(EMAIL_CHANGE)
            .new_address(Some(input.address.as_str()))
            .address_key(key)
            .hash_key(&state.identity.hash_key)
            .expires_at(now + state.settings.links.email_change)
            .now(now)
            .limiter(state.identity.rate_limits.as_ref())
            .window(&state.settings.email_address_window)
            .build(),
        reservations,
    )
    .await?;
    let Some(mail) = mail else {
        return Ok((None, None));
    };
    let id = store_pending_change(
        tx,
        input,
        (now.fixed_offset(), state.settings.links.email_change),
        slice::from_ref(&input.address),
    )
    .await?;
    Ok((Some(id), Some(mail)))
}

fn account_limiter_key(state: &AuthState, account_id: Uuid) -> LimiterKey {
    state
        .identity
        .hash_key
        .limiter_key(EMAIL_CHANGE_PREFIX, &account_id.to_string())
}

async fn check_freshness(
    state: &AuthState,
    tx: &DatabaseTransaction,
    input: &EmailChangeInput,
) -> Result<(), EmailChangeError> {
    let session_id = input
        .session_id
        .ok_or_else(|| anyhow::anyhow!("email change needs a browser"))?;
    let keyed = input
        .keyed
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("email change needs a key"))?;
    let caller = FreshCaller {
        account_id: input.account_id,
        sign_in: FreshSignIn::Browser(session_id),
    };
    let ask = FreshAsk {
        need: FreshNeed::Write(keyed),
        action: FreshAction {
            operation: "change_email",
            step: "step.change_email",
            target: "",
        },
    };
    match freshness(state.fresh_parts(), tx, &caller, ask, true).await? {
        Freshness::Fresh => Ok(()),
        Freshness::Stale(error) => Err(error.into()),
    }
}
