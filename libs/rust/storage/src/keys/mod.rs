use std::fmt::{self, Debug, Formatter};
use std::path::PathBuf;
use std::sync::Arc;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::rand;
use futures_util::future::BoxFuture;
use typed_builder::TypedBuilder;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{BoxError, Config};

pub use cache::*;
pub use local_file::*;

mod cache;
mod local_file;

pub const TOKEN_SIGNING_CONTEXT: &str = "token_signing";

/// Wraps keys bound to their scope or purpose, without exporting master keys.
pub trait KeyProvider: Send + Sync {
    fn capabilities(&self) -> KeyProviderCapabilities;

    /// Generates a random 256-bit key, wrapped under the current master and `context`.
    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>>;

    /// A different context, master or corrupt ciphertext refuses the key.
    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>>;

    /// Accepts keys of any length, including token-signing PKCS#8 keys.
    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>>;
}

/// Only throttling and unavailability permit a retry.
#[derive(Debug, thiserror::Error)]
pub enum KeyProviderError {
    #[error("the key or its context is invalid")]
    InvalidKey,
    #[error("key file {}: {reason}", path.display())]
    KeyFile { path: PathBuf, reason: String },
    #[error(transparent)]
    Other(#[from] BoxError),
    #[error("the key provider throttled the call")]
    Throttled(#[source] BoxError),
    #[error("the key provider is unavailable")]
    Unavailable(#[source] BoxError),
    #[error("unknown master key {0}")]
    UnknownMaster(Uuid),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyPurpose {
    DataKeys,
    TokenSigning,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GeneratedKey {
    pub key: KeyMaterial,
    pub wrapped: WrappedKey,
}

/// Key bytes are zeroed on drop; debug output never exposes them.
#[derive(Clone)]
pub struct KeyMaterial(Zeroizing<Vec<u8>>);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KeyProviderCapabilities {
    pub hsm: bool,
    pub purposes: Vec<KeyPurpose>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WrappedKey {
    pub master_key_id: Uuid,
    /// A random 12-byte nonce, ciphertext and 16-byte authentication tag.
    pub bytes: Vec<u8>,
}

impl KeyMaterial {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl Debug for KeyMaterial {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("[redacted]")
    }
}

impl From<Vec<u8>> for KeyMaterial {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

pub fn default_key_provider(config: &Config) -> Arc<dyn KeyProvider> {
    Arc::new(LocalKeyFile::new(config.key_file.clone()))
}

pub(crate) const KEY_LEN: usize = 32;
pub(crate) const NONCE_LEN: usize = 12;
pub(crate) const TAG_LEN: usize = 16;

pub(crate) fn random_key() -> Result<KeyMaterial, KeyProviderError> {
    let mut bytes = Zeroizing::new(vec![0; KEY_LEN]);
    rand::fill(&mut bytes).map_err(|error| KeyProviderError::Other(Box::new(error)))?;
    Ok(KeyMaterial(bytes))
}

pub(crate) fn framed(value: &[u8]) -> Result<Vec<u8>, KeyProviderError> {
    let len = u32::try_from(value.len()).map_err(|_| KeyProviderError::InvalidKey)?;
    let mut bytes = len.to_be_bytes().to_vec();
    bytes.extend_from_slice(value);
    Ok(bytes)
}

pub(crate) fn cipher(key: &[u8]) -> Result<LessSafeKey, KeyProviderError> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| KeyProviderError::InvalidKey)
}

pub(crate) fn wrap_bytes(
    master: &KeyMaterial,
    key: &KeyMaterial,
    aad: &[u8],
) -> Result<Vec<u8>, KeyProviderError> {
    let mut nonce = [0; NONCE_LEN];
    rand::fill(&mut nonce).map_err(|error| KeyProviderError::Other(Box::new(error)))?;
    let mut bytes = Zeroizing::new(Vec::with_capacity(key.expose().len() + TAG_LEN));
    bytes.extend_from_slice(key.expose());
    cipher(master.expose())?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad),
            &mut *bytes,
        )
        .map_err(|_| KeyProviderError::InvalidKey)?;
    let mut wrapped = nonce.to_vec();
    wrapped.extend_from_slice(&bytes);
    Ok(wrapped)
}

pub(crate) fn unwrap_bytes(
    master: &KeyMaterial,
    wrapped: &[u8],
    aad: &[u8],
) -> Result<KeyMaterial, KeyProviderError> {
    if wrapped.len() < NONCE_LEN + TAG_LEN {
        return Err(KeyProviderError::InvalidKey);
    }
    let nonce = Nonce::try_assume_unique_for_key(&wrapped[..NONCE_LEN])
        .map_err(|_| KeyProviderError::InvalidKey)?;
    let mut bytes = Zeroizing::new(wrapped[NONCE_LEN..].to_vec());
    let len = cipher(master.expose())?
        .open_in_place(nonce, Aad::from(aad), &mut bytes)
        .map_err(|_| KeyProviderError::InvalidKey)?
        .len();
    bytes.truncate(len);
    Ok(KeyMaterial(bytes))
}
