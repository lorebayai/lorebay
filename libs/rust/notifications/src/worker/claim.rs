use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use getrandom::fill;
use lorebay_database::{Database, WriteError};
use sea_orm::{ActiveEnum, DbErr, Set};

use crate::delivery::ACCOUNT_RECIPIENT;
use crate::entity::notification_delivery::{ActiveModel, Model};
use crate::erasure::{RowScopes, deleted_scopes, is_deleted};
use crate::repository::notification_delivery::DeliveryRows;
use crate::{Delivery, DeliveryState, EmailSettings};

/// Returns the next attempt time for a delivery retry, clamped to `expires`.
///
/// Doubles `emails.retry_first` by `2^(attempts.saturating_sub(1))` up to `emails.retry_longest`,
/// varies it by `emails.retry_jitter` percent (100 at most) without passing `retry_longest`, and uses
/// the maximum of that delay and `after`. Returns `expires` if `expires` is not after `now` or if the
/// computed delay reaches or passes `expires`.
pub fn retry_at(
    now: DateTime<Utc>,
    expires: DateTime<Utc>,
    attempts: i32,
    after: Option<Duration>,
    emails: &EmailSettings,
) -> DateTime<Utc> {
    let delay = after.unwrap_or_default().max(backoff(attempts, emails));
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

/// Returns uniform retry jitter in `[-jitter, jitter]`.
///
/// Logs an error and returns `0.0` when the system random source fails.
pub fn retry_jitter(jitter: f64) -> f64 {
    let mut bytes = [0; 4];
    if fill(&mut bytes).is_err() {
        tracing::error!("notification retry jitter is unavailable");
        return 0.0;
    }
    let fraction = f64::from(u32::from_ne_bytes(bytes)) / f64::from(u32::MAX);
    fraction * (2.0 * jitter) - jitter
}

#[derive(Default)]
pub(super) struct Claim {
    pub(super) deleted: u64,
    pub(super) deliveries: Vec<Model>,
    pub(super) expired: u64,
    /// As many rows were claimed as asked for, so more may be due.
    pub(super) full: bool,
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

    fn changes(&self, row: &Model, now: DateTime<Utc>, emails: &EmailSettings) -> ActiveModel {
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
                let next = retry_at(now, row.expires_at.to_utc(), row.attempts, *wait, emails);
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

/// Claims up to `limit` due emails; with `expire`, first fails the expired ones in the same write.
pub(super) async fn claim(
    database: &Database,
    now: DateTime<Utc>,
    limit: u64,
    expire: bool,
    emails: &EmailSettings,
) -> Result<Claim, WriteError<DbErr>> {
    let claim_time = TimeDelta::from_std(emails.provider_timeout.saturating_add(CLAIM_MARGIN))
        .unwrap_or(TimeDelta::MAX);
    let claim_until = now
        .checked_add_signed(claim_time)
        .unwrap_or(DateTime::<Utc>::MAX_UTC);
    database
        .write(async |tx| {
            let rows = DeliveryRows::new(tx);
            let expired = if expire {
                rows.expire_due(now.fixed_offset(), EXPIRE_LIMIT).await?
            } else {
                0
            };
            if limit == 0 {
                return Ok(Claim {
                    expired,
                    ..Claim::default()
                });
            }
            let claimed = rows
                .claim_due(now.fixed_offset(), claim_until.fixed_offset(), limit)
                .await?;
            // Counted before rows of deleted spaces go, so those never make a full queue look empty.
            let full = claimed.len() as u64 == limit;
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
                full,
            })
        })
        .await
}

pub(super) async fn record(
    database: &Database,
    row: &Model,
    resolution: &Resolution,
    (now, emails): (DateTime<Utc>, &EmailSettings),
) -> Result<bool, WriteError<DbErr>> {
    if matches!(resolution, Resolution::Discarded) {
        return Ok(false);
    }
    let changes = resolution.changes(row, now, emails);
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

// Above any attempt's reads and its outcome's write, so a claim never ends while its send can finish.
const CLAIM_MARGIN: Duration = Duration::from_secs(110);
const EXPIRE_LIMIT: u64 = 100;

/// Capped before the jitter, so waits at the cap still vary, and after it, so none passes the cap.
fn backoff(attempts: i32, emails: &EmailSettings) -> Duration {
    let exponent = u32::try_from(attempts.saturating_sub(1)).unwrap_or_default();
    let wait = 2_u32
        .checked_pow(exponent)
        .and_then(|factor| emails.retry_first.checked_mul(factor))
        .map_or(emails.retry_longest, |wait| wait.min(emails.retry_longest));
    // A Host builds `EmailSettings` unchecked, and a negative factor would panic.
    let jitter = f64::from(emails.retry_jitter.min(100)) / 100.0;
    wait.mul_f64(1.0 + retry_jitter(jitter))
        .min(emails.retry_longest)
}

fn storable(message: &str) -> bool {
    !message.contains('\0') && message.chars().take(257).count() <= 256
}
