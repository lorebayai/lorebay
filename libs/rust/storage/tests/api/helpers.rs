use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use lorebay_storage::{BlobStore, ByteStream, S3BlobStore, S3Config, StorageError};
use lorebay_testkit::object_store::TestObjectStore;
use tokio::time::{Instant, sleep};

pub const ACCESS_KEY_ID: &str = "fake-access-key";
pub const REGION: &str = "us-east-1";
pub const SECRET_ACCESS_KEY: &str = "fake-secret-key";
const POLL: Duration = Duration::from_millis(100);
const TIMEOUT: Duration = Duration::from_secs(20);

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

/// Polls the multipart writes open at `location` until `done` accepts them.
pub async fn wait_for_uploads(
    service: &TestObjectStore,
    location: &str,
    done: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let uploads = service.uploads(location).await.unwrap();
        if done(&uploads) || Instant::now() > deadline {
            return uploads;
        }
        sleep(POLL).await;
    }
}
