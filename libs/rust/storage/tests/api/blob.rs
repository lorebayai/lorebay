use std::sync::Arc;

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use lorebay_storage::{BlobStore, PART_LEN, StorageError, write};
use lorebay_testkit::object_store::object_store;
use tokio::join;
use tokio::time::timeout;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::helpers::{
    StallingAborts, TIMEOUT, bytes_of, chunks, fake_store, poll_until, read_all, store,
};

const CHUNK_LEN: usize = 1024 * 1024;

#[tokio::test]
async fn second_create_returns_already_exists() {
    let service = object_store().await.unwrap();
    let store = store(&service).await;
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
        Arc::clone(&store),
        first,
        chunks(bytes_of(PART_LEN + 1), CHUNK_LEN),
    )
    .await;
    assert!(
        matches!(multipart, Err(StorageError::AlreadyExists(_))),
        "{multipart:?}"
    );
    assert_eq!(service.uploads(first).await.unwrap(), Vec::<String>::new());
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
    let mut listed: Vec<_> = page
        .objects
        .iter()
        .map(|object| object.location.as_str())
        .collect();
    listed.sort_unstable();
    assert_eq!(listed, [first, raced]);
    assert!(page.cursor.is_none());
}

#[tokio::test]
async fn read_over_the_cap_is_refused() {
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let location = "objects/large";
    let bytes = bytes_of(PART_LEN + 1);
    let len = bytes.len() as u64;

    let written = write(
        Arc::clone(&store),
        location,
        chunks(bytes.clone(), CHUNK_LEN),
    )
    .await
    .unwrap();
    assert_eq!(written, len);
    assert_eq!(
        service.uploads(location).await.unwrap(),
        Vec::<String>::new()
    );

    let whole = store.read(location, None, len - 1).await.err();
    let Some(StorageError::TooLarge { limit }) = whole else {
        panic!("expected a whole-object read cap failure");
    };
    assert_eq!(limit, len - 1);
    let range = store.read(location, Some(10..len), len - 11).await.err();
    assert!(matches!(range, Some(StorageError::TooLarge { .. })));
    let stored = read_all(store.read(location, None, len).await.unwrap())
        .await
        .unwrap();
    assert_eq!(stored, bytes);
    let tail = read_all(store.read(location, Some(len - 3..len), 3).await.unwrap())
        .await
        .unwrap();
    assert_eq!(tail, bytes[bytes.len() - 3..]);
    let missing = store.read("objects/missing", None, len).await.err();
    assert!(
        matches!(missing, Some(StorageError::NotFound)),
        "{missing:?}"
    );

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
    let cut = read_all(
        misreporting
            .read("objects/misreported", None, 1024)
            .await
            .unwrap(),
    )
    .await;
    assert!(
        matches!(cut, Err(StorageError::TooLarge { limit: 1024 })),
        "{cut:?}"
    );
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
    let service = object_store().await.unwrap();
    let store = store(&service).await;
    let left = "objects/left";

    let upload = store.create_multipart(left).await.unwrap();
    store
        .put_part(&upload, 1, Bytes::from_static(b"part"))
        .await
        .unwrap();
    assert_eq!(service.uploads(left).await.unwrap(), [upload.upload_id]);
    store.delete(left).await.unwrap();
    assert_eq!(service.uploads(left).await.unwrap(), Vec::<String>::new());
    let gone = store.read(left, None, 1024).await.err();
    assert!(matches!(gone, Some(StorageError::NotFound)), "{gone:?}");
    store.delete(left).await.unwrap();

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
