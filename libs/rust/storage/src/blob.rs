use std::ops::Range;
use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

use crate::Config;

pub type ByteStream<'a> = BoxStream<'a, Result<Vec<u8>>>;

/// Stores sealed file bytes under their locations.
pub trait BlobStore: Send + Sync {
    fn capabilities(&self) -> BlobStoreCapabilities;

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<()>>;

    /// Streams the object's bytes, or only the bytes in `range`.
    fn get<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
    ) -> BoxFuture<'a, Result<ByteStream<'static>>>;

    /// Lists the locations under `root` one page at a time, from `cursor`.
    fn list<'a>(
        &'a self,
        root: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage>>;

    fn put<'a>(&'a self, location: &'a str, bytes: ByteStream<'a>) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BlobPage {
    pub locations: Vec<String>,
    /// Continues the listing; `None` on the last page.
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BlobStoreCapabilities {
    pub conditional_writes: bool,
    pub erasure_journal: bool,
}

// TODO(#350): replace with the local disk store.
pub struct RefusingBlobs;

impl BlobStore for RefusingBlobs {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: false,
            erasure_journal: false,
        }
    }

    fn delete<'a>(&'a self, _location: &'a str) -> BoxFuture<'a, Result<()>> {
        refuse()
    }

    fn get<'a>(
        &'a self,
        _location: &'a str,
        _range: Option<Range<u64>>,
    ) -> BoxFuture<'a, Result<ByteStream<'static>>> {
        refuse()
    }

    fn list<'a>(
        &'a self,
        _root: &'a str,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage>> {
        refuse()
    }

    fn put<'a>(&'a self, _location: &'a str, _bytes: ByteStream<'a>) -> BoxFuture<'a, Result<()>> {
        refuse()
    }
}

pub fn default_blob_store(_config: &Config) -> Arc<dyn BlobStore> {
    Arc::new(RefusingBlobs)
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T>> {
    ready(Err(Unsupported("blob store").into())).boxed()
}
