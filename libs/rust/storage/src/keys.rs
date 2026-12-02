use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::{Secret, Unsupported};
use typed_builder::TypedBuilder;

use crate::Config;

/// Wraps data keys and holds the token-signing key.
pub trait KeyProvider: Send + Sync {
    fn capabilities(&self) -> KeyProviderCapabilities;

    fn signing_key(&self) -> BoxFuture<'_, Result<SigningKey>>;

    /// Opens a key wrapped under the same `context`; another context fails.
    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<Secret<Vec<u8>>>>;

    /// Wraps `key` under the current master key, bound to `context`.
    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a Secret<Vec<u8>>,
    ) -> BoxFuture<'a, Result<WrappedKey>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyPurpose {
    DataKeys,
    TokenSigning,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KeyProviderCapabilities {
    /// Whether the keys stay in a hardware security module.
    pub hsm: bool,
    pub purposes: Vec<KeyPurpose>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SigningKey {
    pub key_id: String,
    pub private_key: Secret<Vec<u8>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WrappedKey {
    pub master_key_id: String,
    pub bytes: Vec<u8>,
}

// TODO(#343): replace with the local key file.
pub struct RefusingKeys;

impl KeyProvider for RefusingKeys {
    fn capabilities(&self) -> KeyProviderCapabilities {
        KeyProviderCapabilities {
            hsm: false,
            purposes: Vec::new(),
        }
    }

    fn signing_key(&self) -> BoxFuture<'_, Result<SigningKey>> {
        refuse()
    }

    fn unwrap<'a>(
        &'a self,
        _context: &'a str,
        _wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<Secret<Vec<u8>>>> {
        refuse()
    }

    fn wrap<'a>(
        &'a self,
        _context: &'a str,
        _key: &'a Secret<Vec<u8>>,
    ) -> BoxFuture<'a, Result<WrappedKey>> {
        refuse()
    }
}

pub fn default_key_provider(_config: &Config) -> Arc<dyn KeyProvider> {
    Arc::new(RefusingKeys)
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("key provider").into())).boxed()
}
