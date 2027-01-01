use std::num::NonZeroU32;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use lorebay_config::Checks;
use lorebay_http::{
    AttemptLimit, Decision, DoublingWait, RateLimitReservation, RateLimitStore, TransactionHit,
};
use lorebay_types::{HashKey, LimiterKey};
use opentelemetry::metrics::Counter;
use opentelemetry::{KeyValue, global};
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::Config;

pub(crate) const AGENT_SIGN_IN_START_PREFIX: &str = "agent-sign-in-start";
pub(crate) const CONFIRM_LINK_ACCOUNT_PREFIX: &str = "confirm-link-account";
pub(crate) const CONFIRM_LINK_TARGET_PREFIX: &str = "confirm-link-target";
pub(crate) const DEVICE_SIGN_IN_PREFIX: &str = "device-sign-in";
pub(crate) const DEVICE_VERIFICATION_PREFIX: &str = "device-verification";
pub(crate) const DOCUMENT_ACCOUNT_PREFIX: &str = "client-document-account";
pub(crate) const DOCUMENT_HOST_PREFIX: &str = "client-document-host";
pub(crate) const EMAIL_ADDRESS_PREFIX: &str = "email-address";
pub(crate) const EMAIL_CHANGE_PREFIX: &str = "email-change";
pub(crate) const RECOVERY_PREFIX: &str = "recovery";
pub(crate) const REGISTRATION_PREFIX: &str = "registration";
pub(crate) const REGISTRATION_REFUSED_PREFIX: &str = "registration-refused";
pub(crate) const SIGN_IN_PREFIX: &str = "sign-in";
pub(crate) const SIGN_IN_USERNAME_PREFIX: &str = "sign-in-username";
pub(crate) const SIGN_UP_PREFIX: &str = "sign-up";

#[derive(Debug, Error)]
pub(crate) enum RateLimitError {
    #[error("rate limit exceeded")]
    Exceeded { retry_after: Duration },
    #[error("rate limiter is unavailable")]
    Unavailable(#[source] anyhow::Error),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FixedRateLimit {
    pub(crate) window: Duration,
    pub(crate) limit: AttemptLimit,
}

impl FixedRateLimit {
    pub(crate) fn new(window: Duration, attempts: NonZeroU32) -> Self {
        Self::builder()
            .window(window)
            .limit(AttemptLimit::builder().attempts(attempts).build())
            .build()
    }

    pub(crate) fn doubling(
        window: Duration,
        attempts: NonZeroU32,
        first: Duration,
        cap: Duration,
    ) -> Self {
        Self::builder()
            .window(window)
            .limit(
                AttemptLimit::builder()
                    .attempts(attempts)
                    .wait(Some(DoublingWait::builder().first(first).cap(cap).build()))
                    .build(),
            )
            .build()
    }

    pub(crate) async fn reserve(
        &self,
        store: &dyn RateLimitStore,
        tx: &DatabaseTransaction,
        key: &LimiterKey,
        reservations: &mut Vec<RateLimitReservation>,
    ) -> Result<(), RateLimitError> {
        let Some(hit) = store.hit_in_transaction(tx, key.as_str(), self.window, &self.limit) else {
            return check_rate_limit(store, key, self).await;
        };
        let answer = hit.await;
        record_hit(key, answer.as_ref().map(|hit| &hit.decision));
        let TransactionHit {
            decision,
            reservation,
        } = answer.map_err(RateLimitError::Unavailable)?;
        reservations.extend(reservation);
        match decision {
            Decision::Allowed => Ok(()),
            Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
        }
    }
}

pub(crate) fn hash_key(config: &Config) -> anyhow::Result<HashKey> {
    let mut checks = Checks::new(Vec::new());
    config.check(&mut checks.root().group("identity"));
    checks.finish()?;
    let key = config
        .hash_key
        .as_ref()
        .context("missing identity.hash_key")?;
    Ok(HashKey::from_hex(key.expose())?)
}

pub(crate) fn record_hit<E>(key: &LimiterKey, answer: Result<&Decision, &E>) {
    record_decision(key, answer);
}

pub(crate) fn record_check<E>(key: &LimiterKey, answer: Result<&Decision, &E>) {
    if matches!(answer, Ok(Decision::Allowed)) {
        return;
    }
    record_decision(key, answer);
}

fn record_decision<E>(key: &LimiterKey, answer: Result<&Decision, &E>) {
    let decision = match answer {
        Ok(Decision::Allowed) => "allowed",
        Ok(Decision::Limited { .. }) => "limited",
        Err(_) => "unavailable",
    };
    rate_limit_decisions().add(
        1,
        &[
            KeyValue::new("bucket", key.bucket()),
            KeyValue::new("decision", decision),
        ],
    );
}

fn rate_limit_decisions() -> &'static Counter<u64> {
    static DECISIONS: OnceLock<Counter<u64>> = OnceLock::new();
    DECISIONS.get_or_init(|| {
        global::meter("lorebay-auth")
            .u64_counter("lorebay.rate_limit.decisions")
            .with_unit("{decision}")
            .build()
    })
}

pub(crate) async fn precheck_rate_limit(
    store: &dyn RateLimitStore,
    key: &LimiterKey,
) -> Result<(), RateLimitError> {
    let answer = store.check(key.as_str()).await;
    record_check(key, answer.as_ref());
    match answer.map_err(RateLimitError::Unavailable)? {
        Decision::Allowed => Ok(()),
        Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
    }
}

pub(crate) async fn check_rate_limit(
    store: &dyn RateLimitStore,
    key: &LimiterKey,
    window: &FixedRateLimit,
) -> Result<(), RateLimitError> {
    let answer = store.hit(key.as_str(), window.window, &window.limit).await;
    record_hit(key, answer.as_ref());
    match answer.map_err(RateLimitError::Unavailable)? {
        Decision::Allowed => Ok(()),
        Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
    }
}

pub(crate) async fn check_two_rate_limits(
    store: &dyn RateLimitStore,
    first: &LimiterKey,
    second: &LimiterKey,
) -> Result<(), RateLimitError> {
    let first_answer = store.check(first.as_str()).await;
    record_check(first, first_answer.as_ref());
    let first_decision = first_answer.map_err(RateLimitError::Unavailable)?;
    let second_answer = store.check(second.as_str()).await;
    record_check(second, second_answer.as_ref());
    let second_decision = second_answer.map_err(RateLimitError::Unavailable)?;
    let later = [first_decision, second_decision]
        .into_iter()
        .filter_map(|decision| match decision {
            Decision::Allowed => None,
            Decision::Limited { retry_after } => Some(retry_after),
        })
        .max();
    match later {
        Some(retry_after) => Err(RateLimitError::Exceeded { retry_after }),
        None => Ok(()),
    }
}

pub(crate) async fn hit_two_rate_limits(
    store: &dyn RateLimitStore,
    first: (&LimiterKey, &FixedRateLimit),
    second: (&LimiterKey, &FixedRateLimit),
) -> Result<(), RateLimitError> {
    let first_answer = store
        .hit(first.0.as_str(), first.1.window, &first.1.limit)
        .await;
    record_hit(first.0, first_answer.as_ref());
    first_answer.map_err(RateLimitError::Unavailable)?;
    let second_answer = store
        .hit(second.0.as_str(), second.1.window, &second.1.limit)
        .await;
    record_hit(second.0, second_answer.as_ref());
    second_answer.map_err(RateLimitError::Unavailable)?;
    Ok(())
}

pub(crate) async fn reset_rate_limit(
    store: &dyn RateLimitStore,
    key: &LimiterKey,
) -> Result<(), RateLimitError> {
    store
        .reset(key.as_str())
        .await
        .map_err(RateLimitError::Unavailable)
}

pub(crate) async fn reserve_address_email(
    tx: &DatabaseTransaction,
    hash_key: &HashKey,
    store: &dyn RateLimitStore,
    window: &FixedRateLimit,
    (address_key, reservations): (&str, &mut Vec<RateLimitReservation>),
) -> Result<bool, RateLimitError> {
    let key = hash_key.limiter_key(EMAIL_ADDRESS_PREFIX, address_key);
    match window.reserve(store, tx, &key, reservations).await {
        Ok(()) => Ok(true),
        Err(RateLimitError::Exceeded { .. }) => Ok(false),
        Err(error) => Err(error),
    }
}
