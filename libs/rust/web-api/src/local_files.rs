use std::io::Error;

use axum::Error as BodyError;
use axum::body::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use lorebay_storage::FileOperation;
use thiserror::Error;
use tokio::fs::File;
use tokio::sync::OwnedSemaphorePermit;

/// Carries signed-file failures; I/O failures render as server.internal without exposing their details.
#[derive(Debug, Error)]
pub enum LocalFilesError {
    #[error("A file already exists at this location")]
    AlreadyExists,
    #[error("The upload was interrupted")]
    Interrupted,
    #[error(transparent)]
    Io(#[from] Error),
    #[error("File not found")]
    NotFound,
    #[error("The upload exceeds the size limit")]
    TooLarge,
    #[error("Too many uploads are in progress")]
    TooMany,
    #[error("The file URL is expired")]
    UrlExpired,
    #[error("The file URL is invalid")]
    UrlInvalid,
}

// TODO(#350): replace signed local-file URLs with BlobStore operations.
/// Serves signed content URLs at /files/{location} with upload admission and size limits.
pub trait LocalFiles: Send + Sync {
    /// Rejects invalid locations, signatures and expired URLs before accessing content.
    fn authorize(
        &self,
        operation: FileOperation<'_>,
        location: &str,
        expiry: i64,
        signature: &str,
    ) -> Result<(), LocalFilesError>;

    /// Maximum accepted upload size, in bytes.
    fn size_limit(&self) -> u64;

    /// Holds an upload slot until the returned permit is dropped.
    fn admit(&self) -> Result<OwnedSemaphorePermit, LocalFilesError>;

    /// Returns a regular file and its byte length; missing or non-file locations return NotFound.
    fn open_download<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<(File, u64), LocalFilesError>>;

    /// Publishes a complete upload atomically; interruptions leave no destination file.
    fn receive<'a>(
        &'a self,
        location: &'a str,
        stream: BoxStream<'a, Result<Bytes, BodyError>>,
    ) -> BoxFuture<'a, Result<(), LocalFilesError>>;
}
