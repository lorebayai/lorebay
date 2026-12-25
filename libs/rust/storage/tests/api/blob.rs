use std::env::current_exe;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use anyhow::ensure;
use bytes::Bytes;
use futures_util::{StreamExt, stream};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, Config, PART_LEN, Part, StorageError, Upload, default_blob_store, write,
};
use tempfile::tempdir;
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::helpers::{
    StallingAborts, Stores, TIMEOUT, bytes_of, chunks, fake_store, local_store, poll_until,
    read_all,
};

const CHUNK_LEN: usize = 1024 * 1024;
const PRIVATE_DIRECTORY_MODE: u32 = 0o700;
const PRIVATE_FILE_MODE: u32 = 0o600;
const OPERATOR_MODE: u32 = 0o750;

#[tokio::test]
async fn second_create_returns_already_exists() {
    let stores = Stores::new("lorebay").await;
    for (kind, store) in stores.both() {
        let first = "objects/first";
        assert!(store.capabilities().conditional_writes);

        store
            .create(first, Bytes::from_static(b"first"))
            .await
            .unwrap();
        let second = store.create(first, Bytes::from_static(b"second")).await;
        assert!(
            matches!(second, Err(StorageError::AlreadyExists(_))),
            "{second:?}"
        );
        let multipart = write(
            Arc::clone(store),
            first,
            chunks(bytes_of(PART_LEN + 1), CHUNK_LEN),
        )
        .await;
        assert!(
            matches!(multipart, Err(StorageError::AlreadyExists(_))),
            "{multipart:?}"
        );
        if kind == "local" {
            assert_local_contract(&stores).await.unwrap();
        }
        assert_uploads_removed(&stores, kind, first).await.unwrap();
        let absent = store.list("absent/", None).await.unwrap();
        assert!(absent.objects.is_empty());
        assert!(absent.cursor.is_none());
        let below_file = store.list("objects/first/", None).await.unwrap();
        assert!(below_file.objects.is_empty() && below_file.cursor.is_none());
    }
}

#[tokio::test]
async fn read_over_the_cap_is_refused() {
    let stores = Stores::new("lorebay").await;
    for (kind, store) in stores.both() {
        let location = "objects/large";
        let bytes = bytes_of(PART_LEN + 1);
        let len = bytes.len() as u64;

        write(Arc::clone(store), location, chunks(bytes, CHUNK_LEN))
            .await
            .unwrap();
        if kind == "s3" {
            assert!(stores.service.uploads(location).await.unwrap().is_empty());
        }

        let whole = store.read(location, None, len - 1).await.err();
        let Some(StorageError::TooLarge { limit }) = whole else {
            panic!("expected a whole-object read cap failure");
        };
        assert_eq!(limit, len - 1);
        let range = store.read(location, Some(10..len), len - 11).await.err();
        assert!(matches!(range, Some(StorageError::TooLarge { .. })));
        let missing = store.read("objects/missing", None, len).await.err();
        assert!(
            matches!(missing, Some(StorageError::NotFound)),
            "{missing:?}"
        );

        assert!(
            read_all(store.read("objects/missing", Some(0..0), 0).await.unwrap())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(matches!(
            store.read("objects", None, len).await,
            Err(StorageError::NotFound)
        ));
        assert!(matches!(
            store.read("objects/large/child", None, len).await,
            Err(StorageError::NotFound)
        ));
    }

    assert_local_read_refusals(&stores).await.unwrap();
    assert_misreported_read_is_capped().await.unwrap();
}

#[tokio::test]
async fn dotted_bucket_uses_path_style() {
    let fake = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/media.example.com/objects/dotted"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&fake)
        .await;
    let store = fake_store(fake.uri(), "media.example.com").await;

    store
        .create("objects/dotted", Bytes::from_static(b"dotted"))
        .await
        .unwrap();

    let requests = fake.received_requests().await.unwrap();
    let host = requests[0].headers["host"].to_str().unwrap().to_owned();
    assert_eq!(host, fake.address().to_string());
    fake.verify().await;
}

#[tokio::test]
async fn delete_aborts_a_multipart_write_left_there() {
    let stores = Stores::new("lorebay").await;
    for (kind, store) in stores.both() {
        let left = "objects/left";
        let upload = store.create_multipart(left).await.unwrap();
        store
            .put_part(&upload, 1, Bytes::from_static(b"part"))
            .await
            .unwrap();
        if kind == "local" {
            assert_invalid_upload_inputs(store.as_ref(), &upload).await;
            let marker = format!("lorebay/.writes/{}/upload", upload.upload_id);
            store.delete(&format!("{marker}/missing")).await.unwrap();
            assert!(store.read(&marker, None, 1).await.is_ok());
            store
                .delete(&format!("{marker}/missing/deeper"))
                .await
                .unwrap();
            assert!(store.read(&marker, None, 1).await.is_ok());
            assert_local_multipart_contract(store.as_ref())
                .await
                .unwrap();
        } else {
            assert_eq!(
                stores.service.uploads(left).await.unwrap(),
                [upload.upload_id]
            );
        }
        store.delete(left).await.unwrap();
        assert_uploads_removed(&stores, kind, left).await.unwrap();
        let child = "objects/ancestor/child";
        store
            .create("objects/ancestor", Bytes::from_static(b"leaf"))
            .await
            .unwrap();
        store.create_multipart(child).await.unwrap();
        store.delete(child).await.unwrap();
        assert_uploads_removed(&stores, kind, child).await.unwrap();
        let gone = store.read(left, None, 1024).await.err();
        assert!(matches!(gone, Some(StorageError::NotFound)), "{gone:?}");
        store.delete(left).await.unwrap();
    }
    let store = stores.s3.clone();
    let service = &stores.service;

    let dropped = "objects/dropped";
    let stalled = chunks(bytes_of(PART_LEN + 1), CHUNK_LEN).chain(stream::pending());
    let writing = tokio::spawn(write(Arc::clone(&store), dropped, stalled.boxed()));
    // The abort must not race an in-flight part, which could land after it.
    let landed = poll_until(
        async || service.parts(dropped).await.unwrap(),
        |parts| !parts.is_empty(),
    )
    .await;
    assert_eq!(landed, [1]);
    assert_eq!(service.uploads(dropped).await.unwrap().len(), 1);
    writing.abort();
    let open = poll_until(
        async || service.uploads(dropped).await.unwrap(),
        Vec::is_empty,
    )
    .await;
    assert_eq!(open, Vec::<String>::new());
}

#[tokio::test]
async fn write_aborts_upload_when_dropped_while_aborting() {
    let (store, mut aborts) = StallingAborts::new();
    let bytes = chunks(bytes_of(PART_LEN + 1), CHUNK_LEN);

    let writing = tokio::spawn(write(store, "objects/stalled", bytes));
    let first = timeout(TIMEOUT, aborts.recv()).await.unwrap();
    assert_eq!(first, Some(1));
    writing.abort();

    let second = timeout(TIMEOUT, aborts.recv()).await.unwrap();
    assert_eq!(second, Some(2));
}

#[tokio::test]
async fn local_store_keeps_private_modes_under_restrictive_umask() -> anyhow::Result<()> {
    let child = spawn_blocking(|| {
        Command::new("/bin/sh")
            .args(["-c", "umask 0777; exec \"$0\" \"$@\""])
            .arg(current_exe()?)
            .args([
                "--exact",
                "blob::local_store_keeps_private_modes",
                "--nocapture",
            ])
            .output()
    })
    .await??;
    assert!(
        child.status.success()
            && String::from_utf8_lossy(&child.stdout).contains("test result: ok. 1 passed;"),
        "local permission child failed:\n{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    Ok(())
}

async fn assert_local_contract(stores: &Stores) -> anyhow::Result<()> {
    assert_search_only_ancestor().await?;
    assert_failed_open_is_retried().await?;
    assert_linked_storage_root().await?;
    let store = &stores.local;
    assert!(store.capabilities().erasure_journal.is_none());
    assert!(matches!(
        store.create("objects/../escaped", Bytes::new()).await,
        Err(StorageError::InvalidLocation(_))
    ));
    assert!(matches!(
        store.append_journal("entry", Bytes::new()).await,
        Err(StorageError::Unsupported("erasure journal"))
    ));
    assert!(matches!(
        store.list_journal("", None).await,
        Err(StorageError::Unsupported("erasure journal"))
    ));
    Ok(())
}

async fn assert_local_read_refusals(stores: &Stores) -> anyhow::Result<()> {
    let outside = tempdir()?;
    fs::write(outside.path().join("sentinel"), b"outside")?;
    let base = stores.directory.path().join("objects");
    symlink(outside.path().join("sentinel"), base.join("linked-file"))?;
    symlink(outside.path(), base.join("linked-directory"))?;
    ensure!(
        Command::new("mkfifo")
            .arg(base.join("fifo"))
            .status()?
            .success()
    );
    let _socket = UnixListener::bind(base.join("socket"))?;
    for location in [
        "objects/linked-file",
        "objects/linked-directory/sentinel",
        "objects/fifo",
        "objects/socket",
    ] {
        for range in [None, Some(0..1)] {
            let result = timeout(TIMEOUT, stores.local.read(location, range, 16)).await?;
            assert!(matches!(result, Err(StorageError::NotFound)));
        }
    }
    assert_eq!(fs::read(outside.path().join("sentinel"))?, b"outside");
    Ok(())
}

async fn assert_linked_storage_root() -> anyhow::Result<()> {
    let directory = tempdir()?;
    let physical = directory.path().join("physical");
    fs::create_dir(&physical)?;
    let linked = directory.path().join("linked");
    symlink(&physical, &linked)?;
    let store = default_blob_store(
        &Config::builder().path(linked).build(),
        StorageSettings::default().storage_timeout,
    )
    .await?;
    let location = "objects/kept";
    store.create(location, Bytes::from_static(b"kept")).await?;
    assert_eq!(
        read_all(store.read(location, None, 4).await?).await?,
        b"kept"
    );
    let page = store.list("objects/", None).await?;
    assert_eq!(page.objects.len(), 1);
    assert_eq!(page.objects[0].location, location);
    store.delete(location).await?;
    assert!(matches!(
        store.read(location, None, 4).await,
        Err(StorageError::NotFound)
    ));
    Ok(())
}

async fn assert_local_delete_links() -> anyhow::Result<()> {
    let (directory, store) = local_store("lorebay").await;
    let outside = tempdir()?;
    fs::write(outside.path().join("sentinel"), b"outside")?;
    store
        .create("objects/kept", Bytes::from_static(b"kept"))
        .await?;
    let base = directory.path();
    symlink(outside.path().join("sentinel"), base.join("objects/leaf"))?;
    symlink(outside.path(), base.join("objects/linked"))?;
    let upload = store.create_multipart("objects/linked/sentinel").await?;
    store.delete("objects/leaf").await?;
    assert!(fs::symlink_metadata(base.join("objects/leaf")).is_err());
    store.delete("objects/linked/sentinel").await?;
    assert!(fs::symlink_metadata(base.join("objects/linked"))?.is_symlink());
    assert!(matches!(
        store
            .read(
                &format!("lorebay/.writes/{}/upload", upload.upload_id),
                None,
                1024
            )
            .await,
        Err(StorageError::NotFound)
    ));
    assert_staging_delete_links(store.as_ref(), base, outside.path()).await?;
    assert_linked_upload_directories(store.as_ref(), base, outside.path()).await?;
    assert_eq!(fs::read(outside.path().join("sentinel"))?, b"outside");
    assert_eq!(fs::read_dir(outside.path())?.count(), 1);
    Ok(())
}

async fn assert_staging_delete_links(
    store: &dyn BlobStore,
    base: &Path,
    outside: &Path,
) -> anyhow::Result<()> {
    let upload = store.create_multipart("objects/staged").await?;
    let staging = format!("lorebay/.writes/{}", upload.upload_id);
    symlink(outside, base.join(format!("{staging}/linked")))?;
    symlink(
        outside.join("sentinel"),
        base.join(format!("{staging}/leaf")),
    )?;
    store.delete(&format!("{staging}/linked/sentinel")).await?;
    store.delete(&format!("{staging}/leaf")).await?;
    assert!(fs::symlink_metadata(base.join(format!("{staging}/leaf"))).is_err());
    store.delete(&upload.location).await?;
    assert!(!base.join(&staging).exists());
    assert_eq!(fs::read(outside.join("sentinel"))?, b"outside");
    Ok(())
}

async fn assert_linked_upload_directories(
    store: &dyn BlobStore,
    base: &Path,
    outside: &Path,
) -> anyhow::Result<()> {
    let upload = store.create_multipart("objects/unfinished").await?;
    let staging = base.join(format!("lorebay/.writes/{}", upload.upload_id));
    fs::rename(&staging, base.join("saved-upload"))?;
    symlink(outside, &staging)?;
    store.delete(&upload.location).await?;
    assert!(fs::symlink_metadata(&staging).is_err());
    let writes = base.join("lorebay/.writes");
    fs::rename(&writes, base.join("saved-writes"))?;
    symlink(outside, &writes)?;
    store.delete("lorebay/.writes/sentinel").await?;
    store.delete("objects/kept").await?;
    assert!(fs::symlink_metadata(&writes)?.is_symlink());
    assert_eq!(fs::read(outside.join("sentinel"))?, b"outside");
    Ok(())
}

#[tokio::test]
async fn local_store_keeps_private_modes() -> anyhow::Result<()> {
    let directory = tempdir()?;
    fs::set_permissions(directory.path(), Permissions::from_mode(OPERATOR_MODE))?;
    let base = directory.path().join("intermediate/base");
    let config = Config::builder()
        .path(base.clone())
        .root("tenant/root")
        .build();
    let store = default_blob_store(&config, StorageSettings::default().storage_timeout).await?;
    let single = "tenant/root/objects/deeper/single";
    let multi = "tenant/root/objects/assembled";
    store.create(single, Bytes::from_static(b"one")).await?;
    let upload = store.create_multipart(multi).await?;
    let stage = base.join("tenant/root/.writes").join(&upload.upload_id);
    let part = store
        .put_part(&upload, 1, Bytes::from_static(b"two"))
        .await?;
    for path in [
        directory.path().join("intermediate"),
        base.clone(),
        base.join("tenant"),
        base.join("tenant/root"),
        base.join("tenant/root/.writes"),
        base.join("tenant/root/objects"),
        base.join("tenant/root/objects/deeper"),
        stage.clone(),
    ] {
        assert_mode(&path, PRIVATE_DIRECTORY_MODE)?;
    }
    for path in [
        base.join(single),
        stage.join("upload"),
        stage.join(&part.tag),
    ] {
        assert_mode(&path, PRIVATE_FILE_MODE)?;
    }
    store.complete(&upload, vec![part]).await?;
    assert_mode(&base.join(multi), PRIVATE_FILE_MODE)?;
    for (location, bytes) in [(single, "one"), (multi, "two")] {
        assert_eq!(
            read_all(store.read(location, None, 3).await?).await?,
            bytes.as_bytes()
        );
    }
    assert_mode(directory.path(), OPERATOR_MODE)?;
    Ok(())
}

fn assert_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
    assert_eq!(
        fs::metadata(path)?.permissions().mode() & 0o7777,
        mode,
        "{}",
        path.display()
    );
    Ok(())
}

async fn assert_misreported_read_is_capped() -> anyhow::Result<()> {
    let fake = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/media/objects/misreported"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("transfer-encoding", "chunked")
                .set_body_bytes(bytes_of(4096)),
        )
        .mount(&fake)
        .await;
    let misreporting = fake_store(fake.uri(), "media").await;
    let cut = read_all(misreporting.read("objects/misreported", None, 1024).await?).await;
    assert!(
        matches!(cut, Err(StorageError::TooLarge { limit: 1024 })),
        "{cut:?}"
    );
    Ok(())
}

async fn assert_invalid_upload_inputs(store: &dyn BlobStore, upload: &Upload) {
    let bad_part = Part {
        number: 1,
        tag: "../x".to_owned(),
    };
    assert!(matches!(
        store.complete(upload, vec![bad_part]).await,
        Err(StorageError::InvalidLocation(_))
    ));
    let nested = Upload {
        upload_id: format!("{}/child", upload.upload_id),
        ..upload.clone()
    };
    assert!(matches!(
        store.complete(&nested, vec![]).await,
        Err(StorageError::InvalidLocation(_))
    ));
    let other = Upload {
        location: "objects/other".to_owned(),
        ..upload.clone()
    };
    assert!(matches!(
        store.complete(&other, vec![]).await,
        Err(StorageError::InvalidLocation(_))
    ));
    assert!(matches!(
        store.read(&upload.location, None, 1024).await,
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        store.read(&other.location, None, 1024).await,
        Err(StorageError::NotFound)
    ));
}

async fn assert_uploads_removed(stores: &Stores, kind: &str, location: &str) -> anyhow::Result<()> {
    if kind == "local" {
        assert_eq!(
            fs::read_dir(stores.directory.path().join("lorebay/.writes"))?.count(),
            0
        );
    } else {
        assert!(stores.service.uploads(location).await?.is_empty());
    }
    Ok(())
}

async fn assert_local_multipart_contract(store: &dyn BlobStore) -> anyhow::Result<()> {
    assert_local_delete_links().await?;
    let abandoned = store.create_multipart("objects/aborted").await?;
    store.abort(&abandoned).await?;
    let malformed = Part {
        number: 1,
        tag: "../part".to_owned(),
    };
    assert!(matches!(
        store.complete(&abandoned, vec![malformed]).await,
        Err(StorageError::InvalidLocation(_))
    ));
    assert!(store.complete(&abandoned, vec![]).await.is_err());
    assert!(matches!(
        store.read(&abandoned.location, None, 1024).await,
        Err(StorageError::NotFound)
    ));
    let upload = store.create_multipart("objects/resumed").await?;
    assert!(matches!(
        store.complete(&upload, vec![]).await,
        Err(StorageError::InvalidLocation(_))
    ));
    assert!(matches!(
        store.read(&upload.location, None, 1024).await,
        Err(StorageError::NotFound)
    ));
    store
        .put_part(&upload, 1, Bytes::from_static(b"original"))
        .await?;
    let replacement = store
        .put_part(&upload, 1, Bytes::from_static(b"replacement"))
        .await?;
    let missing = Part {
        number: 2,
        tag: "part-00002".to_owned(),
    };
    assert!(matches!(
        store
            .complete(&upload, vec![replacement.clone(), missing])
            .await,
        Err(StorageError::NotFound)
    ));
    assert!(matches!(
        store.read(&upload.location, None, 1024).await,
        Err(StorageError::NotFound)
    ));
    let tail = store
        .put_part(&upload, 2, Bytes::from_static(b"tail"))
        .await?;
    store.complete(&upload, vec![replacement, tail]).await?;
    assert_eq!(
        read_all(store.read(&upload.location, None, 1024).await?).await?,
        b"replacementtail"
    );
    Ok(())
}

async fn assert_search_only_ancestor() -> anyhow::Result<()> {
    let directory = tempdir()?;
    let ancestor = directory.path().join("search-only");
    let path = ancestor.join("owned");
    fs::create_dir(&ancestor)?;
    fs::create_dir(&path)?;
    fs::set_permissions(&path, Permissions::from_mode(0o700))?;
    fs::set_permissions(&ancestor, Permissions::from_mode(0o111))?;
    let result: anyhow::Result<_> = async {
        let config = Config::builder().path(path).build();
        let store = default_blob_store(&config, StorageSettings::default().storage_timeout).await?;
        store
            .create("objects/nested/kept", Bytes::from_static(b"kept"))
            .await?;
        Ok(read_all(store.read("objects/nested/kept", None, 4).await?).await?)
    }
    .await;
    fs::set_permissions(&ancestor, Permissions::from_mode(0o700))?;
    assert_eq!(result?, b"kept");
    Ok(())
}

async fn assert_failed_open_is_retried() -> anyhow::Result<()> {
    for relative in ["owned", "intermediate/owned"] {
        let directory = tempdir()?;
        let parent = directory.path().join("write-search-only");
        fs::create_dir(&parent)?;
        fs::set_permissions(&parent, Permissions::from_mode(0o300))?;
        let readable = fs::File::open(&parent).is_ok();
        let path = parent.join(relative);
        let config = Config::builder().path(path.clone()).build();
        let first = default_blob_store(&config, StorageSettings::default().storage_timeout)
            .await
            .err();
        let first_exists = parent
            .join(relative.split('/').next().unwrap_or(relative))
            .is_dir();
        let retry = default_blob_store(&config, StorageSettings::default().storage_timeout)
            .await
            .err();
        let retry_exists = parent
            .join(relative.split('/').next().unwrap_or(relative))
            .is_dir();
        fs::set_permissions(&parent, Permissions::from_mode(0o700))?;
        assert_eq!(first.is_some(), !readable, "first open: {first:?}");
        assert_eq!(retry.is_some(), !readable, "unchanged retry: {retry:?}");
        assert_eq!(first_exists, readable);
        assert_eq!(retry_exists, readable);
    }
    Ok(())
}
