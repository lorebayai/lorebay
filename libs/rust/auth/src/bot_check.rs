use std::net::IpAddr;
use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use typed_builder::TypedBuilder;

use crate::Config;

/// Proves a sign-up, a password sign-in or a recovery comes from a person.
pub trait BotCheck: Send + Sync {
    fn capabilities(&self) -> BotCheckCapabilities;

    /// The key the page's challenge widget uses, when the check has one.
    fn site_key(&self) -> Option<&str>;

    /// Checks the challenge's token, given the requester's address when known.
    fn verify<'a>(&'a self, token: &'a str, remote: Option<IpAddr>) -> BoxFuture<'a, Result<bool>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BotCheckCapabilities {
    pub provider: Option<String>,
    pub site_key: Option<String>,
}

/// Runs no check: every request passes.
pub struct NoBotCheck;

impl BotCheck for NoBotCheck {
    fn capabilities(&self) -> BotCheckCapabilities {
        BotCheckCapabilities {
            provider: None,
            site_key: None,
        }
    }

    fn site_key(&self) -> Option<&str> {
        None
    }

    fn verify<'a>(
        &'a self,
        _token: &'a str,
        _remote: Option<IpAddr>,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(true)).boxed()
    }
}

pub fn default_bot_check(_config: &Config) -> Arc<dyn BotCheck> {
    Arc::new(NoBotCheck)
}
