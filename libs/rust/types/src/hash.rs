use std::fmt;

use aws_lc_rs::digest::{Context, SHA256};
use aws_lc_rs::error::Unspecified;
use aws_lc_rs::{hmac, rand};
use thiserror::Error;

/// Key material used to derive opaque, purpose-separated server-state keys.
#[derive(Clone)]
pub struct HashKey(hmac::Key);

#[derive(Debug, Error)]
pub enum HashKeyError {
    #[error("hash key must contain 64 lowercase hexadecimal characters")]
    InvalidHex,
    #[error("could not generate hash key")]
    Random(#[source] Unspecified),
}

/// A keyed hash suitable for a rate-limit store key.
#[derive(Clone, Debug)]
pub struct LimiterKey {
    hash: String,
    bucket: &'static str,
}

impl HashKey {
    fn from_bytes(bytes: &[u8]) -> Self {
        Self(hmac::Key::new(hmac::HMAC_SHA256, bytes))
    }

    pub fn from_hex(value: &str) -> Result<Self, HashKeyError> {
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(HashKeyError::InvalidHex);
        }
        let bytes = (0..value.len())
            .step_by(2)
            .map(|index| {
                u8::from_str_radix(&value[index..index + 2], 16)
                    .map_err(|_| HashKeyError::InvalidHex)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::from_bytes(&bytes))
    }

    pub fn random() -> Result<Self, HashKeyError> {
        let mut bytes = [0; 32];
        rand::fill(&mut bytes).map_err(HashKeyError::Random)?;
        Ok(Self::from_bytes(&bytes))
    }

    pub fn limiter_key(&self, label: &'static str, value: &str) -> LimiterKey {
        LimiterKey {
            hash: self.keyed_hash(label, value),
            bucket: label,
        }
    }

    /// HMAC-SHA-256 of the length-prefixed label and value, as lowercase hex.
    pub fn keyed_hash(&self, label: &str, value: &str) -> String {
        self.keyed_digest(label, value)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// HMAC-SHA-256 of the length-prefixed label and value, as raw bytes.
    pub fn keyed_digest(&self, label: &str, value: &str) -> [u8; 32] {
        let mut mac = hmac::Context::with_key(&self.0);
        for part in [label, value] {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        let mut digest = [0; 32];
        digest.copy_from_slice(mac.sign().as_ref());
        digest
    }
}

impl fmt::Debug for HashKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HashKey([redacted])")
    }
}

impl LimiterKey {
    pub fn as_str(&self) -> &str {
        &self.hash
    }

    pub fn bucket(&self) -> &'static str {
        self.bucket
    }
}

/// A streaming SHA-256 digest of content bytes.
pub struct Sha256(Context);

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Self(Context::new(&SHA256))
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn finish_bytes(self) -> [u8; 32] {
        let mut digest = [0; 32];
        digest.copy_from_slice(self.0.finish().as_ref());
        digest
    }

    pub fn finish_hex(self) -> String {
        self.finish_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Returns the lowercase hexadecimal SHA-256 of the string's UTF-8 bytes.
pub fn sha256_hex(value: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(value.as_bytes());
    hash.finish_hex()
}
