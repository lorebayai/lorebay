use std::fmt;

use aws_lc_rs::digest::{SHA256, digest};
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
pub struct LimiterKey(String);

impl HashKey {
    pub fn from_bytes(bytes: &[u8]) -> Self {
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

    pub fn limiter_key(&self, label: &str, value: &str) -> LimiterKey {
        LimiterKey(self.keyed_hash(label, value))
    }

    /// HMAC-SHA-256 of the length-prefixed label and value, as lowercase hex.
    pub fn keyed_hash(&self, label: &str, value: &str) -> String {
        let mut mac = hmac::Context::with_key(&self.0);
        for part in [label, value] {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part.as_bytes());
        }
        mac.sign()
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

impl fmt::Debug for HashKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("HashKey([redacted])")
    }
}

impl LimiterKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Returns the lowercase hexadecimal SHA-256 of the string's UTF-8 bytes.
pub fn sha256_hex(value: &str) -> String {
    digest(&SHA256, value.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
