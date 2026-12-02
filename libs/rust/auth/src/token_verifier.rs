use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::{Secret, Unsupported};
use typed_builder::TypedBuilder;

use crate::Config;

/// Checks a bearer token and names its account and session.
pub trait TokenVerifier: Send + Sync {
    fn capabilities(&self) -> TokenVerifierCapabilities;

    /// Returns `None` for a token this verifier doesn't accept.
    fn verify<'a>(&'a self, bearer: &'a Secret<String>) -> BoxFuture<'a, Result<Option<Verified>>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TokenVerifierCapabilities {
    pub issuers: Vec<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Verified {
    pub account: String,
    pub session: String,
    /// How the session was signed in.
    pub method: String,
    pub audience: String,
}

// TODO(#348): replace with the local token verifier.
pub struct RefusingVerifier;

impl TokenVerifier for RefusingVerifier {
    fn capabilities(&self) -> TokenVerifierCapabilities {
        TokenVerifierCapabilities {
            issuers: Vec::new(),
        }
    }

    fn verify<'a>(
        &'a self,
        _bearer: &'a Secret<String>,
    ) -> BoxFuture<'a, Result<Option<Verified>>> {
        ready(Err(Unsupported("token verifier").into())).boxed()
    }
}

pub fn default_token_verifier(_config: &Config) -> Arc<dyn TokenVerifier> {
    Arc::new(RefusingVerifier)
}
