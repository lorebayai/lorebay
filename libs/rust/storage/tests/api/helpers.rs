use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::{BoxFuture, pending, ready};
use futures_util::{FutureExt, StreamExt, TryStreamExt, stream};
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, Part, S3BlobStore, S3Config,
    StorageError, Upload,
};
use lorebay_testkit::object_store::TestObjectStore;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep};

/// A blob store whose parts fail and whose first abort never ends; it reports each abort's
/// number as the abort starts.
pub struct StallingAborts {
    aborts: AtomicUsize,
    started: UnboundedSender<usize>,
}

impl StallingAborts {
    pub fn new() -> (Arc<Self>, UnboundedReceiver<usize>) {
        let (started, receiver) = unbounded_channel();
        let store = Self {
            aborts: AtomicUsize::new(0),
            started,
        };
        (Arc::new(store), receiver)
    }
}

impl BlobStore for StallingAborts {
    fn capabilities(&self) -> BlobStoreCapabilities {
        BlobStoreCapabilities {
            conditional_writes: true,
            erasure_journal: false,
        }
    }

    fn abort<'a>(&'a self, _upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        let number = self.aborts.fetch_add(1, Ordering::SeqCst) + 1;
        self.started.send(number).unwrap();
        if number == 1 {
            pending().boxed()
        } else {
            ready(Ok(())).boxed()
        }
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
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        let upload = Upload {
            location: location.to_owned(),
            upload_id: "stalling".to_owned(),
        };
        ready(Ok(upload)).boxed()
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
}

pub const TIMEOUT: Duration = Duration::from_secs(20);

/// The S3 blob store on the test service's fresh bucket.
pub async fn store(service: &TestObjectStore) -> Arc<dyn BlobStore> {
    let config = S3Config::builder()
        .bucket(service.bucket().to_owned())
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build();
    Arc::new(S3BlobStore::connect(&config).await.unwrap())
}

/// The S3 blob store on `bucket` at a fake endpoint.
pub async fn fake_store(endpoint: String, bucket: &str) -> S3BlobStore {
    let config = S3Config::builder()
        .bucket(bucket.to_owned())
        .endpoint(endpoint)
        .region(REGION.to_owned())
        .access_key_id(ACCESS_KEY_ID.to_owned())
        .secret_access_key(SECRET_ACCESS_KEY.to_owned())
        .build();
    S3BlobStore::connect(&config).await.unwrap()
}

pub fn bytes_of(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

pub async fn read_all(stream: ByteStream<'static>) -> Result<Vec<u8>, StorageError> {
    let chunks: Vec<Bytes> = stream.try_collect().await?;
    Ok(chunks.concat())
}

/// Streams `bytes` in chunks of `chunk_len`.
pub fn chunks(bytes: Vec<u8>, chunk_len: usize) -> ByteStream<'static> {
    let chunks: Vec<Result<Bytes, StorageError>> = bytes
        .chunks(chunk_len)
        .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
        .collect();
    stream::iter(chunks).boxed()
}

/// Polls `read` until `done` accepts its value, or the timeout passes, and returns the last value.
pub async fn poll_until<T>(read: impl AsyncFn() -> T, done: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let value = read().await;
        if done(&value) || Instant::now() > deadline {
            return value;
        }
        sleep(POLL).await;
    }
}

const ACCESS_KEY_ID: &str = "fake-access-key";
const POLL: Duration = Duration::from_millis(100);
const REGION: &str = "us-east-1";
const SECRET_ACCESS_KEY: &str = "fake-secret-key";

fn refuse<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, StorageError>> {
    ready(Err(StorageError::Unsupported("stalling store"))).boxed()
}
