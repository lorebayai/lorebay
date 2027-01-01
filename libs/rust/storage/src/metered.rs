use std::future::Future;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::stream::StreamExt;
use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};

use crate::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, JournalPage, METER_SCOPE, Part,
    StorageError, Upload,
};

pub(crate) struct MeteredBlobStore {
    inner: Arc<dyn BlobStore>,
    backend: &'static str,
    metrics: BlobMetrics,
}

#[derive(Clone, Debug)]
struct BlobMetrics {
    duration: Histogram<f64>,
    errors: Counter<u64>,
}

impl MeteredBlobStore {
    pub(crate) fn new(inner: Arc<dyn BlobStore>, backend: &'static str) -> Self {
        Self {
            inner,
            backend,
            metrics: BlobMetrics::new(),
        }
    }

    fn measure<'a, T>(
        &'a self,
        operation: &'static str,
        future: impl Future<Output = Result<T, StorageError>> + Send + 'a,
    ) -> BoxFuture<'a, Result<T, StorageError>> {
        Box::pin(async move {
            let started = Instant::now();
            let result = future.await;
            self.metrics.record(
                self.backend,
                operation,
                started.elapsed(),
                result.as_ref().err(),
            );
            result
        })
    }

    fn wrap_read_stream(&self, stream: ByteStream<'static>) -> ByteStream<'static> {
        let metrics = self.metrics.clone();
        let backend = self.backend;
        let mut counted = false;
        stream
            .inspect(move |item| {
                if !counted && let Err(error) = item {
                    counted = true;
                    metrics.record_error(backend, "read", error);
                }
            })
            .boxed()
    }
}

impl BlobStore for MeteredBlobStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        self.inner.capabilities()
    }

    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        self.measure("abort", self.inner.abort(upload))
    }

    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.measure("append_journal", self.inner.append_journal(name, entry))
    }

    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.measure("complete", self.inner.complete(upload, parts))
    }

    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.measure("create", self.inner.create(location, bytes))
    }

    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        self.measure("create_multipart", self.inner.create_multipart(location))
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        self.measure("delete", self.inner.delete(location))
    }

    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        self.measure("list", self.inner.list(prefix, cursor))
    }

    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        self.measure("list_journal", self.inner.list_journal(after, cursor))
    }

    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        self.measure("put_part", self.inner.put_part(upload, number, bytes))
    }

    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        Box::pin(async move {
            let stream = self
                .measure("read", self.inner.read(location, range, max_bytes))
                .await?;
            Ok(self.wrap_read_stream(stream))
        })
    }
}

impl BlobMetrics {
    fn new() -> Self {
        let meter = global::meter(METER_SCOPE);
        Self {
            duration: meter
                .f64_histogram("lorebay.storage.operation.duration")
                .with_unit("s")
                .build(),
            errors: meter
                .u64_counter("lorebay.storage.operation.errors")
                .build(),
        }
    }

    fn record(
        &self,
        backend: &'static str,
        operation: &'static str,
        elapsed: Duration,
        error: Option<&StorageError>,
    ) {
        self.duration.record(
            elapsed.as_secs_f64(),
            &[
                KeyValue::new("backend", backend),
                KeyValue::new("operation", operation),
            ],
        );
        if let Some(error) = error {
            self.record_error(backend, operation, error);
        }
    }

    fn record_error(&self, backend: &'static str, operation: &'static str, error: &StorageError) {
        if let Some(kind) = error_kind(error) {
            self.errors.add(
                1,
                &[
                    KeyValue::new("backend", backend),
                    KeyValue::new("operation", operation),
                    KeyValue::new("error_kind", kind),
                ],
            );
        }
    }
}

fn error_kind(error: &StorageError) -> Option<&'static str> {
    match error {
        StorageError::AlreadyExists(_) | StorageError::Conflict(_) | StorageError::NotFound => None,
        StorageError::Corrupt => Some("corrupt"),
        StorageError::DuplicatePurgeFunction { .. } => Some("duplicate_purge_function"),
        StorageError::GuardRefused => Some("guard_refused"),
        StorageError::InvalidLocation(_) => Some("invalid_location"),
        StorageError::InvalidRange { .. } => Some("invalid_range"),
        StorageError::InvalidScope(_) => Some("invalid_scope"),
        StorageError::JournalMarkExpired { .. } => Some("journal_mark_expired"),
        StorageError::KeyFile { .. } => Some("key_file"),
        StorageError::KeyRefused(_) => Some("key_refused"),
        StorageError::KeysUnavailable { .. } => Some("keys_unavailable"),
        StorageError::NotConfigured(_) => Some("not_configured"),
        StorageError::Other(_) => Some("other"),
        StorageError::ScopeErased(_) => Some("scope_erased"),
        StorageError::TooLarge { .. } => Some("too_large"),
        StorageError::Unsupported(_) => Some("unsupported"),
    }
}
