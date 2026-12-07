use std::sync::Arc;

use anyhow::Result;
use lorebay_storage::{BlobStore, KeyProvider, LocalKeyFile, S3BlobStore, S3Config};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
use tempfile::{TempDir, tempdir};

lorebay_testkit::conformance_blob_store!(s3_blob_store);
lorebay_testkit::conformance_key_provider!(local_key_file);

async fn local_key_file() -> Result<(Arc<dyn KeyProvider>, TempDir)> {
    let directory = tempdir()?;
    let provider = LocalKeyFile::new(Some(directory.path().join("keys")));
    Ok((Arc::new(provider), directory))
}

async fn s3_blob_store() -> Result<(Arc<dyn BlobStore>, TestObjectStore)> {
    let service = object_store().await?;
    let journal = service.locked_bucket(LockMode::Compliance, 42).await?;
    let config = S3Config::builder()
        .bucket(service.bucket().to_owned())
        .journal_bucket(journal)
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build();
    let store = S3BlobStore::connect(&config).await?;
    Ok((Arc::new(store), service))
}
