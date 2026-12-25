use std::fs::{self, Permissions};
#[cfg(target_os = "linux")]
use std::mem::MaybeUninit;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::Result;
#[cfg(target_os = "linux")]
use anyhow::ensure;
use bytes::Bytes;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobPage, BlobStore, KeyProvider, LocalKeyFile, S3BlobStore, S3Config, StorageError,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
#[cfg(target_os = "linux")]
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, Reader, WatchFlags};
#[cfg(target_os = "linux")]
use rustix::io::Errno;
use tempfile::{TempDir, tempdir};
use tokio::join;

use crate::helpers::{Stores, local_store, read_all};

const LOCAL_PAGE_LENGTH: usize = 1_000;
const EMPTY_DIRECTORY_COUNT: usize = LOCAL_PAGE_LENGTH + 250;
#[cfg(target_os = "linux")]
const OBSERVATION_BUFFER_BYTES: usize = 4_096;
const NESTED_PAGE_OBJECTS: usize = LOCAL_PAGE_LENGTH - 3;
const READABLE_DIRECTORY_MODE: u32 = 0o700;
const UNREADABLE_DIRECTORY_MODE: u32 = 0o000;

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
    let store = S3BlobStore::connect(&config, StorageSettings::default().storage_timeout).await?;
    Ok((Arc::new(store), service))
}

#[tokio::test]
async fn list_keeps_order_after_racing_creates() {
    let stores = Stores::new("lorebay").await;
    for (kind, store) in stores.both() {
        let first = "objects/first";
        store
            .create(first, Bytes::from_static(b"first"))
            .await
            .unwrap();
        let stored = read_all(store.read(first, None, 1024).await.unwrap())
            .await
            .unwrap();
        assert_eq!(stored, b"first");

        let raced = "objects/raced";
        let (left, right) = join!(
            store.create(raced, Bytes::from_static(b"left")),
            store.create(raced, Bytes::from_static(b"right")),
        );
        let winner = match (&left, &right) {
            (Ok(()), Err(StorageError::AlreadyExists(_) | StorageError::Conflict(_))) => "left",
            (Err(StorageError::AlreadyExists(_) | StorageError::Conflict(_)), Ok(())) => "right",
            _ => panic!("one racing create must win: {left:?}, {right:?}"),
        };
        let stored = read_all(store.read(raced, None, 1024).await.unwrap())
            .await
            .unwrap();
        assert_eq!(stored, winner.as_bytes());

        let page = store.list("objects/", None).await.unwrap();
        let listed: Vec<_> = page
            .objects
            .iter()
            .map(|object| object.location.as_str())
            .collect();
        assert_eq!(listed, [first, raced]);
        assert!(page.cursor.is_none());
        if kind == "local" {
            assert_local_pages(store.as_ref(), stores.directory.path())
                .await
                .unwrap();
        }
    }
    assert_local_link_listing().await.unwrap();
}

async fn assert_local_link_listing() -> Result<()> {
    let (directory, store) = local_store("lorebay").await;
    let outside = tempdir()?;
    fs::write(outside.path().join("sentinel"), b"outside")?;
    store
        .create("objects/kept", Bytes::from_static(b"kept"))
        .await?;
    let modified = UNIX_EPOCH - Duration::from_secs(2) + Duration::from_millis(125);
    fs::File::open(directory.path().join("objects/kept"))?.set_modified(modified)?;
    symlink(
        outside.path().join("sentinel"),
        directory.path().join("objects/leaf"),
    )?;
    symlink(outside.path(), directory.path().join("objects/linked"))?;
    let page = store.list("", None).await?;
    assert!(page.cursor.is_none());
    assert_eq!(page.objects.len(), 1);
    assert_eq!(page.objects[0].location, "objects/kept");
    assert_eq!(page.objects[0].modified_at, modified);
    for prefix in ["objects/linked/", "objects/linked/sentinel"] {
        let page = store.list(prefix, None).await?;
        assert!(page.objects.is_empty() && page.cursor.is_none());
    }
    assert_eq!(fs::read(outside.path().join("sentinel"))?, b"outside");
    Ok(())
}

async fn assert_local_pages(store: &dyn BlobStore, base: &Path) -> Result<()> {
    let prefix = "objects/pages/";
    for number in 0..NESTED_PAGE_OBJECTS {
        store
            .create(&format!("{prefix}a/{number:04}"), Bytes::new())
            .await?;
    }
    for name in ["a-", "a.", "a0", "b/item", "z/item"] {
        store
            .create(&format!("{prefix}{name}"), Bytes::new())
            .await?;
    }
    for number in 0..EMPTY_DIRECTORY_COUNT {
        fs::create_dir(base.join(format!("{prefix}b-empty-{number:04}")))?;
    }
    let late = base.join(format!("{prefix}z"));
    let dac_override = restrict_directory(&late)?;
    let first = list_with_directory_observation(store, base, prefix).await;
    let narrow = store.list(&format!("{prefix}a"), None).await;
    fs::set_permissions(&late, Permissions::from_mode(READABLE_DIRECTORY_MODE))?;
    let first = first?;
    let expected: Vec<_> = ["a-".to_owned(), "a.".to_owned()]
        .into_iter()
        .chain((0..NESTED_PAGE_OBJECTS).map(|number| format!("a/{number:04}")))
        .chain(["a0".to_owned()])
        .map(|name| format!("{prefix}{name}"))
        .collect();
    let actual: Vec<_> = first
        .objects
        .into_iter()
        .map(|object| object.location)
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(first.cursor.as_deref(), Some("objects/pages/a0"));
    let narrow = narrow?;
    assert_eq!(narrow.objects.len(), expected.len());
    assert!(narrow.cursor.is_none());
    let early = base.join(format!("{prefix}a"));
    assert_eq!(restrict_directory(&early)?, dac_override);
    let next = store.list(prefix, first.cursor.as_deref()).await;
    let exhausted = store
        .list(&format!("{prefix}a/"), first.cursor.as_deref())
        .await;
    fs::set_permissions(&early, Permissions::from_mode(READABLE_DIRECTORY_MODE))?;
    let next = next?;
    assert_eq!(
        next.objects
            .iter()
            .map(|object| object.location.as_str())
            .collect::<Vec<_>>(),
        ["objects/pages/b/item", "objects/pages/z/item"]
    );
    assert!(next.cursor.is_none());
    let exhausted = exhausted?;
    assert!(exhausted.objects.is_empty() && exhausted.cursor.is_none());
    Ok(())
}

fn restrict_directory(path: &Path) -> Result<bool> {
    fs::set_permissions(path, Permissions::from_mode(UNREADABLE_DIRECTORY_MODE))?;
    // DAC overrides bypass mode bits; inotify still checks traversal for these runners.
    Ok(fs::read_dir(path).is_ok())
}

async fn list_with_directory_observation(
    store: &dyn BlobStore,
    base: &Path,
    prefix: &str,
) -> Result<BlobPage> {
    #[cfg(target_os = "linux")]
    let watch = {
        let watch = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)?;
        inotify::add_watch(
            &watch,
            base.join(prefix),
            WatchFlags::OPEN | WatchFlags::CLOSE_NOWRITE,
        )?;
        watch
    };
    let page = store.list(prefix, None).await?;
    #[cfg(target_os = "linux")]
    {
        let mut buffer = [MaybeUninit::uninit(); OBSERVATION_BUFFER_BYTES];
        let mut events = Reader::new(watch, &mut buffer);
        let mut reads = 0;
        loop {
            let event = match events.next() {
                Err(Errno::AGAIN) => break,
                result => result?,
            };
            ensure!(
                !event.events().contains(ReadFlags::QUEUE_OVERFLOW),
                "inotify queue overflow"
            );
            if event.file_name().is_none() && event.events().contains(ReadFlags::OPEN) {
                reads += 1;
            }
        }
        ensure!(
            reads == 1,
            "list opened its parent directory {reads} times, expected 1"
        );
    }
    #[cfg(not(target_os = "linux"))]
    let _ = base;
    Ok(page)
}

mod local {
    use super::{Arc, BlobStore, Result, TempDir};
    use crate::helpers::local_store;

    lorebay_testkit::conformance_blob_store!(local_blob_store);

    async fn local_blob_store() -> Result<(Arc<dyn BlobStore>, TempDir)> {
        let (directory, store) = local_store("lorebay").await;
        Ok((store, directory))
    }
}
