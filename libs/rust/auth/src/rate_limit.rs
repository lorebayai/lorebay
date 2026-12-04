use std::net::IpAddr;
use std::num::NonZeroU32;
use std::time::Duration;

use lorebay_http::{AttemptLimit, Decision, RateLimitStore, address_key};
use thiserror::Error;
use typed_builder::TypedBuilder;

pub(crate) const DEVICE_SIGN_IN_PREFIX: &str = "device-sign-in";
pub(crate) const DEVICE_VERIFICATION_PREFIX: &str = "device-verification";
pub(crate) const REGISTRATION_PREFIX: &str = "registration";
pub(crate) const SIGN_IN_PREFIX: &str = "sign-in";

#[derive(Debug, Error)]
pub(crate) enum RateLimitError {
    #[error("rate limit exceeded")]
    Exceeded { retry_after: Duration },
    #[error("rate limiter is unavailable")]
    Unavailable,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FixedRateLimit {
    window: Duration,
    limit: AttemptLimit,
}

impl FixedRateLimit {
    pub(crate) fn new(window: Duration, attempts: NonZeroU32) -> Self {
        Self::builder()
            .window(window)
            .limit(AttemptLimit::builder().attempts(attempts).build())
            .build()
    }
}

pub(crate) async fn check_rate_limit(
    store: &dyn RateLimitStore,
    prefix: &str,
    address: IpAddr,
    window: &FixedRateLimit,
) -> Result<(), RateLimitError> {
    let key = format!("{prefix}:{}", address_key(address));
    match store
        .hit(&key, window.window, &window.limit)
        .await
        .map_err(|_| RateLimitError::Unavailable)?
    {
        Decision::Allowed => Ok(()),
        Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
    }
}
