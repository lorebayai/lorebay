use std::mem;
use std::ops::Range;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::{Bytes, BytesMut};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, TryStreamExt};
use tokio::runtime::Handle;
use typed_builder::TypedBuilder;

use crate::{Config, StorageError};

/// The most bytes `write` holds in memory: one part of a multipart write.
pub const PART_LEN: usize = 8 * 1024 * 1024;

/// The largest journal entry `append_journal` writes and `list_journal` reads.
pub const JOURNAL_ENTRY_MAX_BYTES: u64 = 1024 * 1024;

pub type ByteStream<'a> = BoxStream<'a, Result<Bytes, StorageError>>;

/// Stores sealed bytes under their locations; a location is written once.
pub trait BlobStore: Send + Sync {
    fn capabilities(&self) -> BlobStoreCapabilities;

    /// Abandons a multipart write; aborting one that is gone succeeds.
    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>>;

    /// Writes once per name; an existing name succeeds. `Ok` confirms a stored entry.
    /// `TooLarge` past `JOURNAL_ENTRY_MAX_BYTES`; `Unsupported` without `erasure_journal`.
    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>>;

    /// Finishes a multipart write from its parts, in order; `AlreadyExists` or `Conflict` when
    /// the location holds an object.
    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>>;

    /// Writes a whole object; `AlreadyExists` or `Conflict` when the location holds one.
    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>>;

    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>>;

    /// Deletes the object and aborts any multipart write left at `location`; deleting what is
    /// gone succeeds.
    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>>;

    /// Lists bounded pages under `prefix` from `cursor`, with a cursor for every page that has more.
    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>>;

    /// Entries strictly after `after`, in name order, including ones hidden by delete markers.
    /// `TooLarge` past `JOURNAL_ENTRY_MAX_BYTES`; `Unsupported` without `erasure_journal`.
    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>>;

    /// Uploads one part of at least 5 MiB, except the last; parts are numbered from 1.
    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>>;

    /// Streams the object, or the bytes in `range`; `NotFound` when absent. An empty range yields
    /// an empty stream without asking the store, so it never answers `NotFound`. Past
    /// `max_bytes` it fails with `TooLarge`, checked on the reported length and then on each
    /// chunk.
    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BlobObject {
    pub location: String,
    pub modified_at: SystemTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BlobPage {
    pub objects: Vec<BlobObject>,
    /// Continues the listing; `None` on the last page.
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BlobStoreCapabilities {
    pub conditional_writes: bool,
    pub erasure_journal: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JournalEntry {
    pub name: String,
    pub bytes: Bytes,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct JournalPage {
    pub entries: Vec<JournalEntry>,
    /// Continues even after a page with no entries; `None` on the last page.
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Part {
    pub number: u32,
    /// The store's tag for the part, which `complete` sends back.
    pub tag: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Upload {
    pub location: String,
    pub upload_id: String,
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

    fn abort<'a>(&'a self, _upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        refuse()
    }

    fn append_journal<'a>(
        &'a self,
        _name: &'a str,
        _entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        refuse()
    }

    fn complete<'a>(
        &'a self,
        _upload: &'a Upload,
        _parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        refuse()
    }

    fn create<'a>(
        &'a self,
        _location: &'a str,
        _bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        refuse()
    }

    fn create_multipart<'a>(
        &'a self,
        _location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        refuse()
    }

    fn delete<'a>(&'a self, _location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        refuse()
    }

    fn list<'a>(
        &'a self,
        _prefix: &'a str,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        refuse()
    }

    fn put_part<'a>(
        &'a self,
        _upload: &'a Upload,
        _number: u32,
        _bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        refuse()
    }

    fn read<'a>(
        &'a self,
        _location: &'a str,
        _range: Option<Range<u64>>,
        _max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        refuse()
    }

    fn list_journal<'a>(
        &'a self,
        _after: &'a str,
        _cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        refuse()
    }
}

// TODO(#350): select `S3BlobStore` or local disk from `storage.blob_store`.
pub fn default_blob_store(_config: &Config) -> Arc<dyn BlobStore> {
    Arc::new(RefusingBlobs)
}

/// Writes `bytes` to `location` with one `create` up to `PART_LEN`, else as a multipart write,
/// and returns the bytes written. Any failure aborts the multipart write, and so does dropping
/// the future, which spawns the abort on the current runtime.
pub async fn write(
    store: Arc<dyn BlobStore>,
    location: &str,
    bytes: ByteStream<'_>,
) -> Result<u64, StorageError> {
    let mut writer = Writer {
        pending: PendingUpload {
            store: Arc::clone(&store),
            upload: None,
        },
        parts: Vec::new(),
        buffer: BytesMut::new(),
        written: 0,
    };
    match writer.write(location, bytes).await {
        Ok(written) => Ok(written),
        Err(error) => {
            // The upload stays in the guard until the abort ends, so a drop meanwhile aborts again.
            if let Some(upload) = writer.pending.upload.clone() {
                abort_quietly(&*store, &upload).await;
                writer.pending.upload = None;
            }
            Err(error)
        }
    }
}

/// Holds an unfinished multipart write and aborts it when dropped.
struct PendingUpload {
    store: Arc<dyn BlobStore>,
    upload: Option<Upload>,
}

struct Writer {
    pending: PendingUpload,
    parts: Vec<Part>,
    buffer: BytesMut,
    written: u64,
}

impl Drop for PendingUpload {
    fn drop(&mut self) {
        let Some(upload) = self.upload.take() else {
            return;
        };
        let Ok(runtime) = Handle::try_current() else {
            tracing::warn!(location = %upload.location, "multipart write left without a runtime to abort it");
            return;
        };
        let store = Arc::clone(&self.store);
        runtime.spawn(async move { abort_quietly(&*store, &upload).await });
    }
}

impl Writer {
    async fn finish(&mut self, location: &str) -> Result<(), StorageError> {
        let last = self.buffer.split().freeze();
        let Some(upload) = self.pending.upload.clone() else {
            return self.pending.store.create(location, last).await;
        };
        self.put_part(&upload, last).await?;
        let parts = mem::take(&mut self.parts);
        self.pending.store.complete(&upload, parts).await?;
        self.pending.upload = None;
        Ok(())
    }

    async fn flush(&mut self, location: &str) -> Result<(), StorageError> {
        let upload = match &self.pending.upload {
            Some(upload) => upload.clone(),
            None => {
                let upload = self.pending.store.create_multipart(location).await?;
                self.pending.upload = Some(upload.clone());
                upload
            }
        };
        let part = self.buffer.split().freeze();
        self.put_part(&upload, part).await
    }

    async fn put_part(&mut self, upload: &Upload, bytes: Bytes) -> Result<(), StorageError> {
        let number = u32::try_from(self.parts.len() + 1)
            .map_err(|_| anyhow::anyhow!("too many parts for one multipart write"))?;
        let part = self.pending.store.put_part(upload, number, bytes).await?;
        self.parts.push(part);
        Ok(())
    }

    async fn write(
        &mut self,
        location: &str,
        mut bytes: ByteStream<'_>,
    ) -> Result<u64, StorageError> {
        while let Some(mut chunk) = bytes.try_next().await? {
            self.written += chunk.len() as u64;
            while !chunk.is_empty() {
                // A full part is sent only once more bytes arrive, so a write of exactly
                // `PART_LEN` stays one `create`.
                if self.buffer.len() == PART_LEN {
                    self.flush(location).await?;
                }
                let take = chunk.len().min(PART_LEN - self.buffer.len());
                self.buffer.extend_from_slice(&chunk.split_to(take));
            }
        }
        self.finish(location).await?;
        Ok(self.written)
    }
}

async fn abort_quietly(store: &dyn BlobStore, upload: &Upload) {
    if let Err(error) = store.abort(upload).await {
        tracing::warn!(location = %upload.location, error = %error, "could not abort a multipart write");
    }
}

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, StorageError>> {
    ready(Err(StorageError::Unsupported("blob store"))).boxed()
}
