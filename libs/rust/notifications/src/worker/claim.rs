use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use getrandom::fill;
use lorebay_database::{Database, WriteError};
use sea_orm::{ActiveEnum, DbErr, Set};

use crate::delivery::ACCOUNT_RECIPIENT;
use crate::entity::notification_delivery::{ActiveModel, Model};
use crate::erasure::{RowScopes, deleted_scopes, is_deleted};
use crate::repository::notification_delivery::DeliveryRows;
use crate::{CLAIM_EXPIRY, Delivery, DeliveryState, FIRST_BACKOFF, MAX_BACKOFF};

pub(super) struct Claim {
    pub(super) deleted: u64,
    pub(super) deliveries: Vec<Model>,
    pub(super) expired: u64,
}

pub(crate) enum Resolution {
    Discarded,
    Failed(Reason, Option<u16>),
    Retry(Reason, Option<Duration>, Option<u16>),
    Sent(Option<String>),
    Skipped(Reason),
}

#[derive(Clone, Copy)]
pub(crate) enum Reason {
    Accepted,
    AccountStopped,
    CategoryOff,
    ClaimExpired,
    CoreUnavailable,
    Ended,
    Expired,
    NoAccess,
    NoAccount,
    NoVerifiedEmail,
    ProviderRejected,
    ProviderRetry,
    QuietDay,
    Resolved,
    Unrenderable,
}

impl Reason {
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::AccountStopped => "account_stopped",
            Self::CategoryOff => "category_off",
            Self::ClaimExpired => "claim_expired",
            Self::CoreUnavailable => "core_unavailable",
            Self::Ended => "ended",
            Self::Expired => "expired",
            Self::NoAccess => "no_access",
            Self::NoAccount => "no_account",
            Self::NoVerifiedEmail => "no_verified_email",
            Self::ProviderRejected => "provider_rejected",
            Self::ProviderRetry => "provider_retry",
            Self::QuietDay => "quiet_day",
            Self::Resolved => "resolved",
            Self::Unrenderable => "unrenderable",
        }
    }
}

impl Resolution {
    pub(super) fn at_record(self, row: &Model, now: DateTime<Utc>) -> Self {
        if matches!(self, Self::Retry(..)) && now >= row.expires_at {
            Self::failed(Reason::Expired)
        } else {
            self
        }
    }

    pub(crate) const fn outcome(&self) -> (&'static str, Reason) {
        match self {
            Self::Discarded => ("discarded", Reason::ClaimExpired),
            Self::Failed(reason, _) => ("failed", *reason),
            Self::Retry(reason, ..) => ("retried", *reason),
            Self::Sent(_) => ("sent", Reason::Accepted),
            Self::Skipped(reason) => ("skipped", *reason),
        }
    }

    pub(super) const fn unavailable() -> Self {
        Self::Retry(Reason::CoreUnavailable, None, None)
    }

    pub(super) const fn failed(reason: Reason) -> Self {
        Self::Failed(reason, None)
    }

    fn changes(&self, row: &Model, now: DateTime<Utc>) -> ActiveModel {
        let mut changes = ActiveModel {
            updated_at: Set(now.fixed_offset()),
            ..Default::default()
        };
        match self {
            Self::Discarded => {}
            Self::Failed(reason, status) => {
                changes.state = Set(DeliveryState::Failed.to_value());
                changes.reason = Set(Some(reason.key().into()));
                changes.provider_status = Set(status.and_then(|code| i16::try_from(code).ok()));
                changes.address = Set(None);
            }
            Self::Retry(reason, wait, status) => {
                let next = retry_at(now, row.expires_at.to_utc(), row.attempts, *wait);
                changes.next_attempt_at = Set(next.fixed_offset());
                changes.reason = Set(Some(reason.key().into()));
                changes.provider_status = Set(status.and_then(|code| i16::try_from(code).ok()));
            }
            Self::Sent(message) => {
                changes.state = Set(DeliveryState::Sent.to_value());
                changes.provider_message = Set(message.as_ref().filter(|id| storable(id)).cloned());
                changes.reason = Set(None);
                changes.provider_status = Set(None);
                changes.address = Set(None);
            }
            Self::Skipped(reason) => {
                changes.state = Set(DeliveryState::Skipped.to_value());
                changes.reason = Set(Some(reason.key().into()));
                changes.provider_status = Set(None);
                changes.address = Set(None);
            }
        }
        changes
    }
}

impl From<Delivery> for Resolution {
    fn from(delivery: Delivery) -> Self {
        match delivery {
            Delivery::Failed { reason, status } => {
                let reason = if reason == Reason::Unrenderable.key() {
                    Reason::Unrenderable
                } else {
                    Reason::ProviderRejected
                };
                Self::Failed(reason, status)
            }
            Delivery::Retry { wait, status } => Self::Retry(Reason::ProviderRetry, wait, status),
            Delivery::Sent { message } => Self::Sent(message),
        }
    }
}

pub(super) async fn claim(
    database: &Database,
    now: DateTime<Utc>,
    limit: u64,
) -> Result<Claim, WriteError<DbErr>> {
    let claim_until = now
        .checked_add_signed(CLAIM_TIME)
        .unwrap_or(DateTime::<Utc>::MAX_UTC);
    database
        .write(async |tx| {
            let rows = DeliveryRows::new(tx);
            let expired = rows.expire_due(now.fixed_offset(), EXPIRE_LIMIT).await?;
            let claimed = rows
                .claim_due(now.fixed_offset(), claim_until.fixed_offset(), limit)
                .await?;
            let scopes: Vec<_> = claimed.iter().map(row_scopes).collect();
            let deleted = deleted_scopes(tx, &scopes).await?;
            let (covered, deliveries): (Vec<_>, Vec<_>) = claimed
                .into_iter()
                .partition(|row| is_deleted(row_scopes(row), &deleted));
            let ids: Vec<_> = covered.iter().map(|row| row.id).collect();
            let deleted = if ids.is_empty() {
                0
            } else {
                rows.skip_deleted(&ids, now.fixed_offset()).await?
            };
            Ok(Claim {
                deleted,
                expired,
                deliveries,
            })
        })
        .await
}

pub(super) async fn record(
    database: &Database,
    row: &Model,
    resolution: &Resolution,
    now: DateTime<Utc>,
) -> Result<bool, WriteError<DbErr>> {
    if matches!(resolution, Resolution::Discarded) {
        return Ok(false);
    }
    let changes = resolution.changes(row, now);
    database
        .write(async |tx| {
            DeliveryRows::new(tx)
                .update_claim(row.id, row.attempts, changes)
                .await
        })
        .await
}

fn row_scopes(row: &Model) -> RowScopes {
    RowScopes::builder()
        .tenant_id(row.tenant_id)
        .account_id((row.recipient_kind == ACCOUNT_RECIPIENT).then_some(row.recipient_id))
        .space_id(row.space_id)
        .record_id(row.record_id)
        .outermost_id(row.outermost_id)
        .build()
}

const CLAIM_TIME: TimeDelta = TimeDelta::seconds(CLAIM_EXPIRY.as_secs() as i64);
const EXPIRE_LIMIT: u64 = 100;
const JITTER_FRACTION: f64 = 0.2;
const MAX_RETRY_EXPONENT: i32 = 7;

/// Returns the next attempt time for a delivery retry, clamped to `expires`.
///
/// Doubles [`FIRST_BACKOFF`] by `2^(attempts.saturating_sub(1).clamp(0, 7))`, caps the base
/// backoff at [`MAX_BACKOFF`], multiplies it by `1.0 + retry_jitter()` (plus or minus 20%),
/// and uses the maximum of that delay and `after`. Returns `expires` if `expires` is not
/// after `now` or if the computed delay reaches or passes `expires`.
pub fn retry_at(
    now: DateTime<Utc>,
    expires: DateTime<Utc>,
    attempts: i32,
    after: Option<Duration>,
) -> DateTime<Utc> {
    let exponent =
        u32::try_from(attempts.saturating_sub(1).clamp(0, MAX_RETRY_EXPONENT)).unwrap_or_default();
    let backoff = (FIRST_BACKOFF * 2u32.pow(exponent)).min(MAX_BACKOFF);
    let delay = after
        .unwrap_or_default()
        .max(backoff.mul_f64(1.0 + retry_jitter()));
    let Ok(remaining) = expires.signed_duration_since(now).to_std() else {
        return expires;
    };
    if delay >= remaining {
        return expires;
    }
    TimeDelta::from_std(delay)
        .ok()
        .and_then(|delay| now.checked_add_signed(delay))
        .unwrap_or(expires)
}

/// Returns uniform retry jitter in `[-0.2, 0.2]`.
///
/// Logs an error and returns `0.0` when the system random source fails.
pub fn retry_jitter() -> f64 {
    let mut bytes = [0; 4];
    if fill(&mut bytes).is_err() {
        tracing::error!("notification retry jitter is unavailable");
        return 0.0;
    }
    let fraction = f64::from(u32::from_ne_bytes(bytes)) / f64::from(u32::MAX);
    fraction * (2.0 * JITTER_FRACTION) - JITTER_FRACTION
}

fn storable(message: &str) -> bool {
    !message.contains('\0') && message.chars().take(257).count() <= 256
}
