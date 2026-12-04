use std::time::Duration;

use anyhow::{Error, Result};
use lorebay_database::{Backend, LEASE_CLASS, LeaseConnection};
use lorebay_jobs::LeaseKey;
use tokio::time::{sleep, timeout};

use crate::helpers::{HOST_CLASS, backend, test_database};

#[tokio::test]
async fn lease_session_releases_only_its_own_keys() -> Result<()> {
    let database = test_database().await?;
    let (left, right) = database.leases_for_two_processes();
    let multi_replica = backend() == Backend::Postgres;
    assert_eq!(
        left.capabilities().multi_replica,
        multi_replica,
        "the adapter reports whether its leases cross processes"
    );
    let mut holder = left.open().await?;
    let mut peer = right.open().await?;
    let key = LeaseKey::new(902);
    let next = LeaseKey::new(903);

    assert_eq!(holder.try_take(&[key]).await?, [key], "the key starts free");
    assert_eq!(
        holder.try_take(&[key, key]).await?,
        [key],
        "a repeated key has one lease in the session"
    );
    assert!(
        !peer.free(key).await?,
        "another session cannot release the lease"
    );
    assert_eq!(
        peer.try_take(&[key, next, next]).await?,
        [next],
        "a batch takes the available key while respecting another session's lease"
    );
    assert!(holder.free(key).await?, "a holder can release its key");
    assert_eq!(
        peer.try_take(&[key]).await?,
        [key],
        "one release makes the key available"
    );
    peer.close().await?;
    assert_eq!(
        holder.try_take(&[key, next]).await?,
        [key, next],
        "closing releases every held key"
    );
    holder.close().await?;
    Ok(())
}

#[tokio::test]
async fn lease_session_frees_each_class_independently() -> Result<()> {
    let database = test_database().await?;
    let (left, right) = database.leases_for_two_processes();
    let mut holder = left.open().await?;
    let mut other = right.open().await?;
    let key = LeaseKey::new(902);
    let host = LeaseKey::in_class(HOST_CLASS, key.key());

    assert_eq!(holder.try_take(&[key]).await?, [key], "the key starts free");
    assert_eq!(
        holder.try_take(&[host, host]).await?,
        [host],
        "the same key in another class is its own lease"
    );
    assert!(
        other.try_take(&[key, host]).await?.is_empty(),
        "the holder keeps the key in both classes"
    );
    assert!(
        holder.free(host).await?,
        "a holder frees its lease in one class"
    );
    assert_eq!(
        other.try_take(&[key, host]).await?,
        [host],
        "freeing one class releases only that class"
    );
    assert!(holder.free(key).await?, "a holder frees its library lease");
    assert_eq!(
        other.try_take(&[key]).await?,
        [key],
        "one free releases the remaining library lease"
    );
    holder.close().await?;
    other.close().await?;
    Ok(())
}

#[tokio::test]
async fn dropping_lease_session_releases_its_keys() -> Result<()> {
    let database = test_database().await?;
    let (left, right) = database.leases_for_two_processes();
    let mut holder = left.open().await?;
    let mut peer = right.open().await?;
    let key = LeaseKey::new(903);
    assert_eq!(holder.try_take(&[key]).await?, [key], "the key starts free");

    drop(holder);

    timeout(Duration::from_secs(2), async {
        while peer.try_take(&[key]).await?.is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), Error>(())
    })
    .await??;
    peer.close().await?;
    Ok(())
}

#[tokio::test]
async fn lease_connection_releases_repeated_key_once() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }

    let database = test_database().await?;
    let idle_timeout = Duration::from_secs(20);
    let mut holder = LeaseConnection::open(&database.url, idle_timeout).await?;
    let mut peer = LeaseConnection::open(&database.url, idle_timeout).await?;
    let key = (LEASE_CLASS, 904);

    let taken = holder.try_take(&[key, key]).await?;
    assert_eq!(
        holder.try_take(&[key, key]).await?,
        [key],
        "later requests return the distinct keys this session continues to hold"
    );
    assert!(
        peer.try_take(&[key]).await?.is_empty(),
        "the acquired lock excludes another session"
    );

    assert!(
        holder.free(LEASE_CLASS, 904).await?,
        "the holder owns the requested lock"
    );

    assert_eq!(
        peer.try_take(&[key]).await?,
        [key],
        "one release frees a key requested in multiple batches"
    );
    assert_eq!(taken, [key], "an acquired key appears once in the result");
    holder.close().await?;
    peer.close().await?;
    Ok(())
}

#[tokio::test]
async fn lease_connection_expires_when_positive_idle_timeout_is_below_millisecond() -> Result<()> {
    if backend() != Backend::Postgres {
        return Ok(());
    }

    let database = test_database().await?;
    let mut unbounded = LeaseConnection::open(&database.url, Duration::ZERO).await?;
    let mut expiring = LeaseConnection::open(&database.url, Duration::from_nanos(1)).await?;

    sleep(Duration::from_millis(100)).await;

    assert!(
        expiring.try_take(&[]).await.is_err(),
        "a positive idle timeout lets Postgres reclaim an idle session"
    );
    unbounded.heartbeat().await?;
    unbounded.close().await?;
    Ok(())
}
