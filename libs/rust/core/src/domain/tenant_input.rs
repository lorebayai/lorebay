use lorebay_types::{is_id_shaped, is_reserved};
use thiserror::Error;

pub const TENANT_NAME_MAX_CHARS: usize = 100;
pub const TENANT_SLUG_MAX_BYTES: usize = 63;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TenantInputError {
    #[error("Must not be empty.")]
    EmptyName,
    #[error("Must not have the shape of an ID.")]
    IdShapedSlug,
    #[error(
        "Use 1 to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit."
    )]
    InvalidSlug,
    #[error("Must be at most {TENANT_NAME_MAX_CHARS} characters.")]
    NameTooLong,
    #[error("Must not contain NUL bytes.")]
    NulByte,
    #[error("This tenant slug is reserved.")]
    ReservedSlug,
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
            return Err(TenantInputError::NameTooLong);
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
