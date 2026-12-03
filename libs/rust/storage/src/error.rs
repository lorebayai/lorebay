use std::error::Error;

pub type BoxError = Box<dyn Error + Send + Sync>;

/// The errors of the storage ports; callers branch on the variant.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("an object already exists at the location")]
    AlreadyExists(#[source] BoxError),
    #[error("a concurrent write conflicts at the location")]
    Conflict(#[source] BoxError),
    /// Names the config key that is missing, such as `storage.s3.bucket`.
    #[error("`{0}` is not configured")]
    NotConfigured(&'static str),
    #[error("no object at the location")]
    NotFound,
    #[error(transparent)]
    Other(#[from] anyhow::Error),
    #[error("the object is larger than {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("the {0} is not supported")]
    Unsupported(&'static str),
}
