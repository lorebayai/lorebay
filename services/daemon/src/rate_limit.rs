use std::net::IpAddr;
use std::time::Duration;

use lorebay_http::{Decision, RateLimitStore, RateWindow, address_key};
use thiserror::Error;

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

pub(crate) async fn check_rate_limit(
    store: &dyn RateLimitStore,
    prefix: &str,
    address: IpAddr,
    window: &RateWindow,
) -> Result<(), RateLimitError> {
    let key = format!("{prefix}:{}", address_key(address));
    match store
        .hit(&key, window)
        .await
        .map_err(|_| RateLimitError::Unavailable)?
    {
        Decision::Allowed => Ok(()),
        Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
    }
}
