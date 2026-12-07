use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use lorebay_database::{Backend, LEASE_CLASS, LeaseConnection};
use lorebay_jobs::JobLeases;
use tokio::time::sleep;

use crate::helpers::{TestDatabase, backend, test_database};

lorebay_testkit::conformance_job_leases!(two_processes);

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

async fn two_processes() -> Result<([Arc<dyn JobLeases>; 2], TestDatabase)> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    Ok(([first, second], database))
}
