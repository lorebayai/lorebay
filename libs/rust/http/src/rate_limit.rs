use std::collections::HashMap;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Result, anyhow};
use futures_util::future::BoxFuture;
use lorebay_types::{Clock, SystemClock};
use typed_builder::TypedBuilder;

use crate::{Decision, RateLimitCapabilities, RateLimitStore, RateWindow};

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
    /// Clones share counters; the clock controls fixed-window expiration.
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

    fn count(&self, key: &str, window: &RateWindow) -> Result<Decision> {
        let now = self.clock.now();
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow!("rate limiter is unavailable"))?;
        if elapsed(now, state.swept_at) >= window.length {
            state
                .entries
                .retain(|_, entry| elapsed(now, entry.started_at) < entry.length);
            state.swept_at = now;
        }
        let entry = state.entries.entry(key.to_owned()).or_insert_with(|| {
            Window::builder()
                .started_at(now)
                .attempts(0_u32)
                .length(window.length)
                .build()
        });
        if elapsed(now, entry.started_at) >= window.length {
            entry.started_at = now;
            entry.attempts = 0;
            entry.length = window.length;
        }
        if entry.attempts >= window.limit {
            return Ok(Decision::Limited {
                retry_after: window.length.saturating_sub(elapsed(now, entry.started_at)),
            });
        }
        entry.attempts += 1;
        Ok(Decision::Allowed)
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

    fn hit<'a>(&'a self, key: &'a str, window: &'a RateWindow) -> BoxFuture<'a, Result<Decision>> {
        Box::pin(async move { self.count(key, window) })
    }
}

/// Preserves IPv4 (including mapped IPv6) and groups native IPv6 addresses by /64.
pub fn address_key(address: IpAddr) -> String {
    match address {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => address.to_ipv4_mapped().map_or_else(
            || Ipv6Addr::from(u128::from(address) & IPV6_PREFIX_MASK).to_string(),
            |address| address.to_string(),
        ),
    }
}

const IPV6_PREFIX_MASK: u128 = u128::MAX << 64;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LimiterState {
    entries: HashMap<String, Window>,
    swept_at: SystemTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Window {
    started_at: SystemTime,
    attempts: u32,
    length: Duration,
}

fn elapsed(now: SystemTime, started_at: SystemTime) -> Duration {
    now.duration_since(started_at).unwrap_or_default()
}
