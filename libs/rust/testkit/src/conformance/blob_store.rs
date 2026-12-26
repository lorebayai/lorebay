/// Expands to `mod blob_store_conformance`, the scenarios every blob store passes.
/// `$make` is an `async fn() -> anyhow::Result<(Arc<dyn BlobStore>, _)>` giving an empty store;
/// the second value keeps its backend for the scenario.
#[macro_export]
macro_rules! conformance_blob_store {
    ($make:ident) => {
        mod blob_store_conformance {
            use ::std::ops::Range;
            use ::std::sync::Arc;

            use ::anyhow::Result;
            use ::bytes::Bytes;
            use ::futures_util::{StreamExt as _, TryStreamExt as _, stream};
            use ::lorebay_storage::{
                BlobStore, ByteStream, JOURNAL_ENTRY_MAX_BYTES, PART_LEN, StorageError, write,
            };

            use super::$make;

            const CHUNK_LEN: usize = 1024 * 1024;

            #[::tokio::test]
            async fn create_refuses_taken_location() -> Result<()> {
                let (store, _backend) = $make().await?;
                let taken = "objects/taken";
                store.create(taken, Bytes::from_static(b"first")).await?;
                store
                    .create("elsewhere/object", Bytes::from_static(b"other"))
                    .await?;

                let again = store.create(taken, Bytes::from_static(b"second")).await;
                let parts = write(Arc::clone(&store), taken, chunks(bytes_of(PART_LEN + 1))).await;

                assert!(
                    again.as_ref().is_err_and(is_taken),
                    "a location is written once: {again:?}"
                );
                assert!(
                    parts.as_ref().is_err_and(is_taken),
                    "a multipart write never replaces an object: {parts:?}"
                );
                assert_eq!(read_all(&*store, taken, None, 1024).await?, b"first");
                let page = store.list("objects/", None).await?;
                let listed: Vec<&str> = page
                    .objects
                    .iter()
                    .map(|object| object.location.as_str())
                    .collect();
                assert_eq!(listed, [taken], "a listing holds only its prefix's objects");
                assert!(page.cursor.is_none(), "a short listing fits one page");
                if store.capabilities().conditional_writes {
                    assert_one_racing_create_wins(&*store).await?;
                }
                Ok(())
            }

            #[::tokio::test]
            async fn read_past_byte_limit_is_refused() -> Result<()> {
                let (store, _backend) = $make().await?;
                let location = "objects/large";
                let bytes = bytes_of(PART_LEN + 1);
                let len = u64::try_from(bytes.len())?;

                let written = write(Arc::clone(&store), location, chunks(bytes.clone())).await?;

                assert_eq!(written, len);
                assert_eq!(read_all(&*store, location, None, len).await?, bytes);
                assert_eq!(
                    read_all(&*store, location, Some(len - 3..len), 3).await?,
                    bytes[bytes.len() - 3..],
                    "a range reads only its bytes"
                );
                let whole = read_all(&*store, location, None, len - 1).await;
                assert!(
                    matches!(whole, Err(StorageError::TooLarge { .. })),
                    "a read never passes its byte limit: {whole:?}"
                );
                let range = read_all(&*store, location, Some(10..len), len - 11).await;
                assert!(
                    matches!(range, Err(StorageError::TooLarge { .. })),
                    "a range read never passes its byte limit: {range:?}"
                );
                let missing = read_all(&*store, "objects/missing", None, len).await;
                assert!(
                    matches!(missing, Err(StorageError::NotFound)),
                    "a missing location answers NotFound: {missing:?}"
                );
                assert!(
                    read_all(&*store, "objects/missing", Some(0..0), 0)
                        .await?
                        .is_empty(),
                    "an empty range reads nothing without asking the store"
                );
                Ok(())
            }

            #[::tokio::test]
            async fn delete_removes_object_and_aborts_its_multipart_write() -> Result<()> {
                let (store, _backend) = $make().await?;
                let deleted = "objects/deleted";
                let left = "objects/left";
                store
                    .create(deleted, Bytes::from_static(b"deleted"))
                    .await?;
                let upload = store.create_multipart(left).await?;
                let part = store
                    .put_part(&upload, 1, Bytes::from_static(b"part"))
                    .await?;

                store.delete(deleted).await?;
                store.delete(deleted).await?;
                store.delete(left).await?;

                let gone = read_all(&*store, deleted, None, 1024).await;
                assert!(
                    matches!(gone, Err(StorageError::NotFound)),
                    "a deleted object answers NotFound: {gone:?}"
                );
                let completed = store.complete(&upload, vec![part]).await;
                assert!(
                    completed.is_err(),
                    "a delete aborts the location's multipart write"
                );
                let never = read_all(&*store, left, None, 1024).await;
                assert!(
                    matches!(never, Err(StorageError::NotFound)),
                    "an aborted multipart write leaves no object: {never:?}"
                );
                let aborted = store.abort(&upload).await;
                assert!(
                    aborted.is_ok(),
                    "aborting a write that is gone succeeds: {aborted:?}"
                );

                let abandoned = store.create_multipart("objects/abandoned").await?;
                let abandoned_part = store
                    .put_part(&abandoned, 1, Bytes::from_static(b"part"))
                    .await?;
                store.abort(&abandoned).await?;
                let finished = store.complete(&abandoned, vec![abandoned_part]).await;
                assert!(finished.is_err(), "an abort abandons the multipart write");
                Ok(())
            }

            #[::tokio::test]
            async fn append_journal_writes_each_name_once() -> Result<()> {
                let (store, _backend) = $make().await?;
                if store.capabilities().erasure_journal.is_none() {
                    return assert_journal_unsupported(&*store).await;
                }
                let names = ["entry-1", "entry-2", "entry-3"];
                for name in names {
                    store.append_journal(name, Bytes::from(name)).await?;
                }

                let again = store
                    .append_journal(names[1], Bytes::from_static(b"again"))
                    .await;
                let oversized = vec![0; usize::try_from(JOURNAL_ENTRY_MAX_BYTES)? + 1];
                let large = store
                    .append_journal("entry-4", Bytes::from(oversized))
                    .await;

                assert!(
                    again.is_ok(),
                    "appending a written name succeeds: {again:?}"
                );
                assert!(
                    matches!(large, Err(StorageError::TooLarge { .. })),
                    "a journal entry never passes its byte limit: {large:?}"
                );
                let page = store.list_journal(names[0], None).await?;
                let listed: Vec<(&str, &[u8])> = page
                    .entries
                    .iter()
                    .map(|entry| (entry.name.as_str(), &entry.bytes[..]))
                    .collect();
                let expected: Vec<(&str, &[u8])> = names[1..]
                    .iter()
                    .map(|name| (*name, name.as_bytes()))
                    .collect();
                assert_eq!(
                    listed, expected,
                    "a listing holds the entries after its mark, in name order, as first written"
                );
                assert!(page.cursor.is_none(), "a short listing fits one page");
                Ok(())
            }

            async fn assert_one_racing_create_wins(store: &dyn BlobStore) -> Result<()> {
                let raced = "objects/raced";
                let (left, right) = ::tokio::join!(
                    store.create(raced, Bytes::from_static(b"left")),
                    store.create(raced, Bytes::from_static(b"right")),
                );
                assert!(
                    left.is_ok() != right.is_ok(),
                    "one racing create wins: {left:?}, {right:?}"
                );
                let loser = left.as_ref().err().or(right.as_ref().err());
                assert!(
                    loser.is_some_and(is_taken),
                    "the other racing create finds the location taken: {loser:?}"
                );
                let winner: &[u8] = if left.is_ok() { b"left" } else { b"right" };
                assert_eq!(read_all(store, raced, None, 1024).await?, winner);
                Ok(())
            }

            async fn assert_journal_unsupported(store: &dyn BlobStore) -> Result<()> {
                let appended = store.append_journal("entry", Bytes::new()).await;
                assert!(
                    matches!(appended, Err(StorageError::Unsupported(_))),
                    "a store without the journal capability refuses entries: {appended:?}"
                );
                let listed = store.list_journal("", None).await;
                assert!(
                    matches!(listed, Err(StorageError::Unsupported(_))),
                    "a store without the journal capability lists nothing: {listed:?}"
                );
                Ok(())
            }

            fn bytes_of(len: usize) -> Vec<u8> {
                (0..=250).cycle().take(len).collect()
            }

            fn chunks(bytes: Vec<u8>) -> ByteStream<'static> {
                let chunks: Vec<Result<Bytes, StorageError>> = bytes
                    .chunks(CHUNK_LEN)
                    .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
                    .collect();
                stream::iter(chunks).boxed()
            }

            async fn read_all(
                store: &dyn BlobStore,
                location: &str,
                range: Option<Range<u64>>,
                max_bytes: u64,
            ) -> Result<Vec<u8>, StorageError> {
                let stream = store.read(location, range, max_bytes).await?;
                let chunks: Vec<Bytes> = stream.try_collect().await?;
                Ok(chunks.concat())
            }

            fn is_taken(error: &StorageError) -> bool {
                matches!(
                    error,
                    StorageError::AlreadyExists(_) | StorageError::Conflict(_)
                )
            }
        }
    };
}
