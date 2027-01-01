use std::mem;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::{Bytes, BytesMut};
use futures_util::TryStreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use tokio::runtime::Handle;
use typed_builder::TypedBuilder;

use crate::local::LocalBlobStore;
use crate::metered::MeteredBlobStore;
use crate::{BlobStoreKind, Config, Root, S3BlobStore, StorageError};

pub(crate) const LIST_PAGE_LIMIT: i32 = 1_000;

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
    /// How long the store's erasure journal keeps an entry locked; `None` offers no journal.
    pub erasure_journal: Option<Duration>,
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

/// Selects local disk or S3 from `storage.blob_store`; an unopenable store refuses startup.
/// S3 uses the storage settings for journal calls and retries.
pub async fn default_blob_store(
    config: &Config,
    settings: &crate::Settings,
) -> Result<Arc<dyn BlobStore>, StorageError> {
    let (store, backend): (Arc<dyn BlobStore>, &'static str) = match config.blob_store {
        BlobStoreKind::Local => (
            Arc::new(
                LocalBlobStore::open(
                    config
                        .path
                        .clone()
                        .ok_or(StorageError::NotConfigured("storage.path"))?,
                    Root::new(&config.root)?,
                )
                .await?,
            ),
            "local",
        ),
        BlobStoreKind::S3 => (
            Arc::new(S3BlobStore::connect(&config.s3, settings).await?),
            "s3",
        ),
    };
    Ok(Arc::new(MeteredBlobStore::new(store, backend)))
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
