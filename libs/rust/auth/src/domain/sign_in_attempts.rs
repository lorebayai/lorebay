use std::net::IpAddr;

use lorebay_types::unix_millis;
use uuid::Uuid;

use super::person_sign_in::{password_address_limit, password_limit_keys, password_username_limit};
use super::session::{SessionError, rate_limit_error, rate_limit_unavailable};
use super::stored::{HOUR_MILLIS, stored_time};
use crate::AuthState;
use crate::rate_limit::{check_two_rate_limits, hit_two_rate_limits, record_hit};
use crate::repository::sign_in_attempt_receipt::SignInAttemptReceiptRepository;

/// Fails with `Locked` while either password limit makes the address or the login wait.
pub(crate) async fn check_sign_in_attempt(
    state: &AuthState,
    address: IpAddr,
    login: &str,
) -> Result<(), SessionError> {
    let (address_key, login_key) = password_limit_keys(state, address, login);
    check_two_rate_limits(
        state.identity.rate_limits.as_ref(),
        &address_key,
        &login_key,
    )
    .await
    .map_err(|error| rate_limit_error(state, error))
}

/// Counts one refused password against both limits, once for each report key within an hour.
pub(crate) async fn report_failed_sign_in(
    state: &AuthState,
    address: IpAddr,
    login: &str,
    report: Uuid,
) -> Result<(), SessionError> {
    let (address_key, login_key) = password_limit_keys(state, address, login);
    let tries = &state.settings.password.tries;
    let address_limit = password_address_limit(tries);
    let login_limit = password_username_limit(tries);
    let store = state.identity.rate_limits.as_ref();
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let (received_at, cutoff) = (stored_time(now)?, stored_time(now - HOUR_MILLIS)?);
    let count_after_commit = state
        .database
        .write(async |transaction| {
            let receipts = SignInAttemptReceiptRepository::builder()
                .connection(transaction)
                .build();
            if !receipts.claim(report, received_at, cutoff).await? {
                return Ok::<_, SessionError>(false);
            }
            for (key, limit) in [(&address_key, &address_limit), (&login_key, &login_limit)] {
                let hit =
                    store.hit_in_transaction(transaction, key.as_str(), limit.window, &limit.limit);
                // A limiter outside the database must count only once the receipt has committed.
                let Some(hit) = hit else { return Ok(true) };
                let answer = hit.await;
                record_hit(key, answer.as_ref().map(|hit| &hit.decision));
                answer?;
            }
            Ok(false)
        })
        .await
        .map_err(|error| SessionError::Internal(error.into()))?;
    if count_after_commit {
        hit_two_rate_limits(
            store,
            (&address_key, &address_limit),
            (&login_key, &login_limit),
        )
        .await
        .map_err(rate_limit_unavailable)?;
    }
    Ok(())
}
