use thiserror::Error;

pub const TENANT_NAME_MAX_BYTES: usize = 256;
pub const TENANT_SLUG_MAX_BYTES: usize = 63;
pub const TENANT_SLUG_MIN_BYTES: usize = 3;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TenantInputError {
    #[error("Must not be empty.")]
    EmptyName,
    #[error(
        "Use {TENANT_SLUG_MIN_BYTES} to {TENANT_SLUG_MAX_BYTES} lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit."
    )]
    InvalidSlug,
    #[error("Must be at most {TENANT_NAME_MAX_BYTES} UTF-8 bytes.")]
    NameTooLong,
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
        if name.trim().is_empty() {
            return Err(TenantInputError::EmptyName);
        }
        if name.len() > TENANT_NAME_MAX_BYTES {
            return Err(TenantInputError::NameTooLong);
        }
        Ok(Self { name, slug })
    }
}

#[derive(Clone, Debug)]
pub struct TenantSlug(pub(super) String);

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
        if value.len() < TENANT_SLUG_MIN_BYTES || RESERVED_TENANT_SLUGS.contains(&value.as_str()) {
            return Err(TenantInputError::ReservedSlug);
        }
        Ok(Self(value))
    }
}

const RESERVED_TENANT_SLUGS: &[&str] = &[
    "home",
    "inbox",
    "feed",
    "agents",
    "settings",
    "login",
    "api",
    "pricing",
    "account",
    "account-deleted",
    "invitations",
    "notifications",
    "sign-in",
    "sign-up",
    "forgot-password",
    "auth",
    "privacy",
    "terms",
    "healthz",
    "readyz",
];
