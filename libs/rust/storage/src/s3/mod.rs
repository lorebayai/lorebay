use std::ops::Range;

use aws_sdk_s3::Client;
use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_types::Secret;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use journal::JournalBucket;

use crate::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, JournalPage, Part, Settings,
    StorageError, Upload,
};

mod client;
mod journal;
mod multipart;
mod reader;

/// The `storage.s3.*` keys; `Default` leaves every key unset. With no static key the client
/// uses the environment's credential chain, and with no region the environment's.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into, strip_option)))]
pub struct S3Config {
    pub bucket: Option<String>,
    pub journal_bucket: Option<String>,
    /// An S3-compatible service's URL; any endpoint forces path-style addressing.
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub access_key_id: Option<Secret<String>>,
    pub secret_access_key: Option<Secret<String>>,
}

/// A blob store in an S3-compatible bucket; every create is conditional, so a location is
/// written once.
pub struct S3BlobStore {
    client: Client,
    bucket: Result<String, &'static str>,
    journal: Option<JournalBucket>,
    settings: Settings,
}

impl S3BlobStore {
    /// Builds the client; a bucket name with a dot, or any endpoint, forces path-style
    /// addressing. Checks the journal bucket's compliance retention (at least 42 days).
    /// `ObjectLockConfigurationNotFoundError` disables the journal; other failed lock checks error.
    /// With no bucket or half a static key it logs an error for each unset key, and every call
    /// answers `NotConfigured`. The lock check and journal calls use `settings`.
    pub async fn connect(config: &S3Config, settings: &Settings) -> Result<Self, StorageError> {
        let client = client::connect(config).await;
        let no_bucket = config.bucket.is_none().then_some(BUCKET_KEY);
        let no_key_half = client::unset_key_half(config);
        for key in [no_bucket, no_key_half].into_iter().flatten() {
            tracing::error!("`{key}` is not set; every blob store call will fail");
        }
        // Half a key would leave the client on the environment's credentials, so calls are refused.
        let bucket = match (&config.bucket, no_key_half) {
            (None, _) => Err(BUCKET_KEY),
            (Some(_), Some(key)) => Err(key),
            (Some(bucket), None) => Ok(bucket.clone()),
        };
        let journal = if bucket.is_ok() {
            journal::check_lock(
                &client,
                config.journal_bucket.as_deref(),
                settings.storage_timeout,
            )
            .await?
        } else {
            None
        };
        Ok(Self {
            client,
            bucket,
            journal,
            settings: *settings,
        })
    }

    fn bucket(&self) -> Result<&str, StorageError> {
        self.bucket
            .as_deref()
            .map_err(|&key| StorageError::NotConfigured(key))
    }

    fn journal(&self) -> Result<journal::Journal<'_>, StorageError> {
        Ok(journal::Journal {
            client: &self.client,
            bucket: self.journal_bucket()?,
            timeout: self.settings.storage_timeout,
            page_limit: self.settings.deletion_journal_page,
        })
    }

    fn journal_bucket(&self) -> Result<&str, StorageError> {
        self.bucket()?;
        self.journal
            .as_ref()
            .map(|journal| journal.name.as_str())
            .ok_or(StorageError::Unsupported("erasure journal"))
    }
}

impl BlobStore for S3BlobStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: true,
            erasure_journal: self.journal.as_ref().map(|journal| journal.lock),
        }
    }

    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        async move { multipart::abort(&self.client, self.bucket()?, upload).await }.boxed()
    }

    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            journal::append(
                &self.client,
                self.journal_bucket()?,
                name,
                entry,
                &self.settings,
            )
            .await
        }
        .boxed()
    }

    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        async move { journal::list(&self.journal()?, after, cursor).await }.boxed()
    }

    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move { multipart::complete(&self.client, self.bucket()?, upload, parts).await }
            .boxed()
    }

    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move { client::create(&self.client, self.bucket()?, location, bytes).await }.boxed()
    }

    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        async move { multipart::create(&self.client, self.bucket()?, location).await }.boxed()
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            let bucket = self.bucket()?;
            multipart::abort_all(&self.client, bucket, location).await?;
            client::delete(&self.client, bucket, location).await
        }
        .boxed()
    }

    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        async move { client::list(&self.client, self.bucket()?, prefix, cursor).await }.boxed()
    }

    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        async move { multipart::put_part(&self.client, self.bucket()?, upload, number, bytes).await }
            .boxed()
    }

    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        async move {
            let request = reader::ReadRequest {
                location,
                range,
                max_bytes,
                version_id: None,
            };
            reader::read(&self.client, self.bucket()?, request).await
        }
        .boxed()
    }
}

const BUCKET_KEY: &str = "storage.s3.bucket";
