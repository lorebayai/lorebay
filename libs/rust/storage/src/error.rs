use std::error::Error;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use lorebay_database::WriteError;

use crate::{ErasureCause, KeyProviderError, Scope, ScopeKind};

pub type BoxError = Box<dyn Error + Send + Sync>;

/// The errors of the storage ports; callers branch on the variant.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("an object already exists at the location")]
    AlreadyExists(#[source] BoxError),
    #[error("a concurrent write conflicts at the location")]
    Conflict(#[source] BoxError),
    #[error("the sealed bytes or scope key are corrupt")]
    Corrupt,
    #[error("purge function {name} is already registered for {scope_kind:?} {cause:?}")]
    DuplicatePurgeFunction {
        scope_kind: ScopeKind,
        cause: ErasureCause,
        name: String,
    },
    #[error("the key release guard refused the read")]
    GuardRefused,
    #[error("invalid storage location: {0}")]
    InvalidLocation(String),
    #[error("invalid plaintext byte range {range:?} for {plain_len} bytes")]
    InvalidRange { range: Range<u64>, plain_len: u64 },
    #[error("invalid scope chain: {0}")]
    InvalidScope(String),
    #[error("the erasure journal mark is more than {} days old", limit.as_secs() / 86_400)]
    JournalMarkExpired { mark: SystemTime, limit: Duration },
    #[error("key file {}: {reason}", path.display())]
    KeyFile { path: PathBuf, reason: String },
    #[error("the key provider refused the key")]
    KeyRefused(#[source] KeyProviderError),
    /// `storage.keys_unavailable`; `retry_after` is the busy delay when throttled, else the outage one.
    #[error("storage.keys_unavailable")]
    KeysUnavailable {
        retry_after: Duration,
        #[source]
        source: BoxError,
    },
    /// Names the config key that is missing, such as `storage.s3.bucket`.
    #[error("`{0}` is not configured")]
    NotConfigured(&'static str),
    #[error("no object at the location")]
    NotFound,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
    #[error("the scope is erased: {0:?}")]
    ScopeErased(Scope),
    #[error("the object is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("the {0} is not supported")]
    Unsupported(&'static str),
}

impl From<WriteError<StorageError>> for StorageError {
    fn from(error: WriteError<Self>) -> Self {
        match error {
            WriteError::Operation(error) => error,
            error => Self::Other(error.into()),
        }
    }
}
