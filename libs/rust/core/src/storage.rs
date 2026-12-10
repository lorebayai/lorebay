use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_storage::{BlobStore, Root, ScopeKeys};
use lorebay_types::Secret;
use serde::Serialize;
use typed_builder::TypedBuilder;

pub const INLINE_STORE_LIMIT: u64 = 1024 * 1024;
pub const PART_MIN_SIZE: u64 = 5 * 1024 * 1024;
pub const PART_SIZE_LIMIT: u64 = 8 * 1024 * 1024;
pub const STORE_SIZE_LIMIT: u64 = 100_000_000;

// TODO(#350): replace URL-based storage with BlobStore.
pub trait FileStorage: Send + Sync {
    fn upload_url<'a>(&'a self, upload: UploadSpec<'a>) -> BoxFuture<'a, Result<UploadRequest>>;

    fn download_url<'a>(
        &'a self,
        download: DownloadSpec<'a>,
    ) -> BoxFuture<'a, Result<DownloadRequest>>;

    fn size<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<Option<u64>>>;

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<()>>;

    /// Returns at most `limit` files and a durable continuation token, or none at the end.
    fn list<'a>(&'a self, page: FilePage<'a>) -> BoxFuture<'a, Result<StoredFilePage>>;
}

/// The blob store, scope keys and root used by Core's file streams.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileStreams {
    pub blobs: Arc<dyn BlobStore>,
    pub keys: ScopeKeys,
    pub root: Root,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FilePage<'a> {
    pub cursor: Option<&'a str>,
    pub limit: usize,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StoredFilePage {
    pub files: Vec<StoredFile>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct UploadSpec<'a> {
    pub location: &'a str,
    pub lifetime: Duration,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DownloadSpec<'a> {
    pub location: &'a str,
    pub lifetime: Duration,
    pub presentation: DownloadPresentation,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DownloadPresentation {
    pub file_name: String,
    pub content_type: &'static str,
    pub disposition: &'static str,
}

impl DownloadPresentation {
    pub(crate) fn from_name(file_name: String, inline_content_types: &[String]) -> Self {
        let extension = file_name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let content_type = match extension.as_deref() {
            Some("gif") => "image/gif",
            Some("jpeg" | "jpg") => "image/jpeg",
            Some("pdf") => "application/pdf",
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            _ => "application/octet-stream",
        };
        let disposition = if inline_content_types.iter().any(|item| item == content_type) {
            "inline"
        } else {
            "attachment"
        };
        Self {
            file_name,
            content_type,
            disposition,
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DownloadRequest {
    pub url: Secret<String>,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct UploadRequest {
    pub method: String,
    #[serde(rename = "upload_url")]
    pub url: Secret<String>,
    pub headers: BTreeMap<String, String>,
    pub expires_at: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StoredFile {
    pub location: String,
    pub modified: SystemTime,
}

impl Debug for FileStreams {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FileStreams")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl FileStreams {
    pub fn new(blobs: Arc<dyn BlobStore>, keys: ScopeKeys, root: Root) -> Self {
        Self { blobs, keys, root }
    }
}
