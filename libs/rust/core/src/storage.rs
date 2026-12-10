use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use lorebay_storage::{BlobStore, Root, ScopeKeys};
use typed_builder::TypedBuilder;

pub const INLINE_STORE_LIMIT: u64 = 1024 * 1024;
pub const PART_MIN_SIZE: u64 = 5 * 1024 * 1024;
pub const PART_SIZE_LIMIT: u64 = 8 * 1024 * 1024;
pub const STORE_SIZE_LIMIT: u64 = 100_000_000;

/// The blob store, scope keys and root used by Core's file streams.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileStreams {
    pub blobs: Arc<dyn BlobStore>,
    pub keys: ScopeKeys,
    pub root: Root,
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
