use std::num::NonZeroU32;
use std::time::Duration;

use anyhow::Context;
use aws_lc_rs::hmac;
use lorebay_http::{AttemptLimit, Decision, RateLimitStore};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::Config;

pub(crate) const DEVICE_SIGN_IN_PREFIX: &str = "device-sign-in";
pub(crate) const DEVICE_VERIFICATION_PREFIX: &str = "device-verification";
pub(crate) const REGISTRATION_PREFIX: &str = "registration";
pub(crate) const SIGN_IN_PREFIX: &str = "sign-in";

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

#[derive(Clone, Debug)]
pub(crate) struct HashKey(hmac::Key);

#[derive(Clone, Debug)]
pub(crate) struct LimiterKey(String);

impl HashKey {
    pub(crate) fn new(config: &Config) -> anyhow::Result<Self> {
        config.validate()?;
        let key = config
            .hash_key
            .as_ref()
            .context("missing identity.hash_key")?;
        let bytes = (0..key.expose().len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&key.expose()[index..index + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self(hmac::Key::new(hmac::HMAC_SHA256, &bytes)))
    }

    pub(crate) fn limiter_key(&self, label: &str, value: &str) -> LimiterKey {
        let mut mac = hmac::Context::with_key(&self.0);
        for part in [label, value] {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        LimiterKey(
            mac.sign()
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }
}

pub(crate) async fn check_rate_limit(
    store: &dyn RateLimitStore,
    key: &LimiterKey,
    window: &FixedRateLimit,
) -> Result<(), RateLimitError> {
    match store
        .hit(&key.0, window.window, &window.limit)
        .await
        .map_err(RateLimitError::Unavailable)?
    {
        Decision::Allowed => Ok(()),
        Decision::Limited { retry_after } => Err(RateLimitError::Exceeded { retry_after }),
    }
}
