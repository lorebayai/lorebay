use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use typed_builder::TypedBuilder;

use crate::Config;

/// Decides who may create an account.
pub trait SignUpPolicy: Send + Sync {
    fn capabilities(&self) -> SignUpCapabilities;

    fn may_sign_up<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<bool>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignUpMode {
    Allowlist,
    Closed,
    InviteOnly,
    Open,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SignUpCapabilities {
    pub mode: SignUpMode,
}

pub struct Closed;

impl SignUpPolicy for Closed {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities {
            mode: SignUpMode::Closed,
        }
    }

    fn may_sign_up<'a>(&'a self, _address: &'a str) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(false)).boxed()
    }
}

pub fn default_sign_up_policy(_config: &Config) -> Arc<dyn SignUpPolicy> {
    // TODO(#354): choose the policy from config.
    Arc::new(Closed)
}
