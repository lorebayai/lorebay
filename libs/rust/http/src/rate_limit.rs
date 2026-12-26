use std::collections::HashMap;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_types::{Clock, SystemClock};
use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;

use crate::{
    AttemptLimit, Decision, DoublingWait, RateLimitCapabilities, RateLimitReservation,
    RateLimitStore, TransactionHit,
};

mod database;
pub use database::*;

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MemoryRateLimitStore {
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<LimiterState>>,
}

impl Debug for MemoryRateLimitStore {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("MemoryRateLimitStore")
    }
}

impl MemoryRateLimitStore {
    /// Clones share counters and use the clock for their waits and expiration.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        let swept_at = clock.now();
        Self::builder()
            .clock(clock)
            .state(Arc::new(Mutex::new(
                LimiterState::builder()
                    .entries(HashMap::new())
                    .swept_at(swept_at)
                    .build(),
            )))
            .build()
    }

    fn state(&self) -> Result<MutexGuard<'_, LimiterState>> {
        self.state
            .lock()
            .map_err(|_| anyhow!("rate limiter is unavailable"))
    }

    fn record_hit(
        &self,
        key: &str,
        window: Duration,
        limit: &AttemptLimit,
    ) -> Result<(Decision, DateTime<Utc>)> {
        let mut state = self.state()?;
        let sampled_at = self.clock.now();
        let now = utc_time(sampled_at)?;
        let counter = state
            .entries
            .get(key)
            .cloned()
            .unwrap_or_else(|| Counter::fresh(now));
        let (counter, decision) = counter.hit(now, window, limit)?;
        let window_started_at = counter.window_started_at;
        if sampled_at
            .duration_since(state.swept_at)
            .unwrap_or_default()
            >= window
        {
            state.entries.retain(|_, entry| entry.expires_at > now);
            state.swept_at = sampled_at;
        }
        state.entries.insert(key.to_owned(), counter);
        Ok((decision, window_started_at))
    }
}

impl Default for MemoryRateLimitStore {
    fn default() -> Self {
        Self::new(Arc::new(SystemClock))
    }
}

impl RateLimitStore for MemoryRateLimitStore {
    fn capabilities(&self) -> RateLimitCapabilities {
        RateLimitCapabilities { shared: false }
    }

    fn check<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Decision>> {
        Box::pin(async move {
            let state = self.state()?;
            let now = utc_time(self.clock.now())?;
            Ok(check_wait(
                state.entries.get(key).and_then(|entry| entry.wait_until),
                now,
            )?)
        })
    }

    fn hit<'a>(
        &'a self,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> BoxFuture<'a, Result<Decision>> {
        Box::pin(async move {
            let (decision, _) = self.record_hit(key, window, limit)?;
            Ok(decision)
        })
    }

    fn hit_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        key: &'a str,
        window: Duration,
        limit: &'a AttemptLimit,
    ) -> Option<BoxFuture<'a, Result<TransactionHit>>> {
        if limit.wait.is_some() {
            return None;
        }
        Some(Box::pin(async move {
            let (decision, window_started_at) = self.record_hit(key, window, limit)?;
            let reservation = RateLimitReservation::builder()
                .key(key.to_owned())
                .window_started_at(SystemTime::from(window_started_at))
                .attempts_limit(limit.attempts)
                .build();
            Ok(TransactionHit::builder()
                .decision(decision)
                .reservation(Some(reservation))
                .build())
        }))
    }

    fn release_reservation<'a>(
        &'a self,
        reservation: RateLimitReservation,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut state = self.state()?;
            let reserved_window = utc_time(reservation.window_started_at)?;
            let remove = if let Some(entry) = state.entries.get_mut(&reservation.key)
                && entry.window_started_at == reserved_window
            {
                entry.attempts = entry.attempts.saturating_sub(1);
                if entry.attempts <= u64::from(reservation.attempts_limit.get()) {
                    entry.wait_until = None;
                }
                entry.attempts == 0
            } else {
                false
            };
            if remove {
                state.entries.remove(&reservation.key);
            }
            Ok(())
        })
    }

    fn reset<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.state()?.entries.remove(key);
            Ok(())
        })
    }
}

/// Preserves IPv4 (including mapped IPv6) and groups native IPv6 addresses by their first
/// `ipv6_group` bits.
pub fn address_key(address: IpAddr, ipv6_group: u8) -> String {
    let mask = u128::MAX
        .checked_shl(128_u32.saturating_sub(u32::from(ipv6_group)))
        .unwrap_or(0);
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => address.to_ipv4_mapped().map_or_else(
            || Ipv6Addr::from(u128::from(address) & mask).to_string(),
            |address| address.to_string(),
        ),
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LimiterState {
    entries: HashMap<String, Counter>,
    swept_at: SystemTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Counter {
    attempts: u64,
    window_started_at: DateTime<Utc>,
    wait_until: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
}

impl Counter {
    fn fresh(now: DateTime<Utc>) -> Self {
        Self::builder()
            .attempts(0_u64)
            .window_started_at(now)
            .wait_until(None)
            .expires_at(now)
            .build()
    }

    fn hit(
        mut self,
        now: DateTime<Utc>,
        window: Duration,
        limit: &AttemptLimit,
    ) -> Result<(Self, Decision), DbErr> {
        let fixed_window_elapsed = limit.wait.is_none()
            && now
                .signed_duration_since(self.window_started_at)
                .to_std()
                .is_ok_and(|elapsed| elapsed >= window);
        if self.attempts == 0 || self.expires_at <= now || fixed_window_elapsed {
            self = Self::fresh(now);
        }
        self.attempts = self
            .attempts
            .checked_add(1)
            .ok_or_else(|| DbErr::Type("rate limit attempt count is out of range".into()))?;
        let attempts = u64::from(limit.attempts.get());
        if let Some(wait) = limit.wait
            && self.attempts >= attempts
        {
            let retry_after = doubling_delay(wait, self.attempts - attempts);
            let wait_until = time_after(now, retry_after)?;
            self.wait_until = Some(wait_until);
            self.expires_at = time_after(wait_until, window)?;
            return Ok((self, Decision::Limited { retry_after }));
        }
        self.expires_at = time_after(self.window_started_at, window)?;
        let decision = if self.attempts > attempts {
            self.wait_until = Some(self.expires_at);
            Decision::Limited {
                retry_after: time_between(self.expires_at, now)?,
            }
        } else {
            self.wait_until = None;
            Decision::Allowed
        };
        Ok((self, decision))
    }
}

fn doubling_delay(wait: DoublingWait, doublings: u64) -> Duration {
    let mut delay = wait.first.min(wait.cap);
    if delay.is_zero() {
        return delay;
    }
    for _ in 0..doublings {
        if delay == wait.cap {
            break;
        }
        delay = delay.checked_mul(2).unwrap_or(wait.cap).min(wait.cap);
    }
    delay
}

fn check_wait(wait_until: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Result<Decision, DbErr> {
    match wait_until {
        Some(end) if end > now => Ok(Decision::Limited {
            retry_after: time_between(end, now)?,
        }),
        _ => Ok(Decision::Allowed),
    }
}

fn utc_time(time: SystemTime) -> Result<DateTime<Utc>, DbErr> {
    let offset = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => TimeDelta::from_std(duration),
        Err(error) => TimeDelta::from_std(error.duration()).map(|duration| -duration),
    }
    .map_err(|error| DbErr::Type(error.to_string()))?;
    DateTime::UNIX_EPOCH
        .checked_add_signed(offset)
        .ok_or_else(|| DbErr::Type("rate limit clock time is out of range".into()))
}

fn time_after(time: DateTime<Utc>, duration: Duration) -> Result<DateTime<Utc>, DbErr> {
    let duration = TimeDelta::from_std(duration).map_err(|error| DbErr::Type(error.to_string()))?;
    time.checked_add_signed(duration)
        .ok_or_else(|| DbErr::Type("rate limit deadline is out of range".into()))
}

fn time_between(end: DateTime<Utc>, start: DateTime<Utc>) -> Result<Duration, DbErr> {
    end.signed_duration_since(start)
        .to_std()
        .map_err(|error| DbErr::Type(error.to_string()))
}
