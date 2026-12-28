use lorebay_messages::{Message, Value, message};
use lorebay_types::{is_id_shaped, is_reserved};
use thiserror::Error;

use crate::messages;

pub const TENANT_NAME_MAX_CHARS: usize = 100;
pub const TENANT_SLUG_MAX_BYTES: usize = 63;

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum TenantInputError {
    EmptyName,
    IdShapedSlug,
    InvalidSlug,
    NameTooLong(crate::OverLimit),
    NulByte,
    ReservedSlug,
}

impl TenantInputError {
    /// The field refusal's words.
    pub fn message(&self) -> Message {
        let count = |value: usize| Value::Count(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::EmptyName => message!(messages, "core-validation-failed-empty"),
            Self::IdShapedSlug => message!(messages, "core-validation-failed-id-shaped-slug"),
            Self::InvalidSlug => message!(
                messages,
                "core-validation-failed-tenant-slug",
                max = count(TENANT_SLUG_MAX_BYTES)
            ),
            Self::NameTooLong(length) => message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = count(length.limit),
                actual = count(length.actual)
            ),
            Self::NulByte => message!(messages, "core-validation-failed-nul-byte"),
            Self::ReservedSlug => message!(messages, "core-validation-failed-tenant-slug-reserved"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TenantDetails {
    pub(super) name: String,
    pub(super) slug: TenantSlug,
}

impl TenantDetails {
    pub fn new(name: String, slug: TenantSlug) -> Result<Self, TenantInputError> {
        super::reject_nul(&name, || TenantInputError::NulByte)?;
        if name.trim().is_empty() {
            return Err(TenantInputError::EmptyName);
        }
        if name.chars().count() > TENANT_NAME_MAX_CHARS {
            return Err(TenantInputError::NameTooLong(crate::OverLimit {
                actual: name.chars().count(),
                limit: TENANT_NAME_MAX_CHARS,
            }));
        }
        Ok(Self { name, slug })
    }
}

#[derive(Clone, Debug)]
pub struct TenantSlug(pub(super) String);

impl TenantSlug {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// A slug being read, not set: one stored before IDs were refused may have an ID's shape.
    pub fn stored(value: String) -> Result<Self, TenantInputError> {
        match Self::try_from(value.clone()) {
            Err(TenantInputError::IdShapedSlug) => Ok(Self(value)),
            parsed => parsed,
        }
    }
}

impl TryFrom<String> for TenantSlug {
    type Error = TenantInputError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        if value.len() > TENANT_SLUG_MAX_BYTES
            || !value.bytes().next().is_some_and(edge)
            || !value.bytes().next_back().is_some_and(edge)
            || !value.bytes().all(|byte| edge(byte) || byte == b'-')
        {
            return Err(TenantInputError::InvalidSlug);
        }
        if is_reserved(&value) {
            return Err(TenantInputError::ReservedSlug);
        }
        if is_id_shaped(&value) {
            return Err(TenantInputError::IdShapedSlug);
        }
        Ok(Self(value))
    }
}
