use std::time::Duration;

use anyhow::{Error, Result};
use lorebay_database::Backend;
use lorebay_jobs::LeaseKey;
#[cfg(not(feature = "postgres"))]
use lorebay_jobs::{JobLeases, PostgresLeases};
#[cfg(not(feature = "postgres"))]
use lorebay_types::Secret;
use tokio::time::{sleep, timeout};

use crate::helpers::{backend, test_database};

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

    assert!(holder.try_take(key).await?, "the key starts free");
    assert!(holder.try_take(key).await?, "the holder still owns the key");
    assert!(
        !peer.free(key).await?,
        "another session cannot release the lease"
    );
    assert!(!peer.try_take(key).await?, "only one session holds the key");
    assert!(holder.free(key).await?, "a holder can release its key");
    assert!(
        peer.try_take(key).await?,
        "one release makes the key available"
    );
    peer.close().await?;
    assert!(
        holder.try_take(key).await?,
        "closing releases every held key"
    );
    holder.close().await?;
    Ok(())
}

#[tokio::test]
async fn dropping_lease_session_releases_its_keys() -> Result<()> {
    let database = test_database().await?;
    let (left, right) = database.leases_for_two_processes();
    let mut holder = left.open().await?;
    let mut peer = right.open().await?;
    let key = LeaseKey::new(903);
    assert!(holder.try_take(key).await?, "the key starts free");

    drop(holder);

    timeout(Duration::from_secs(2), async {
        while !peer.try_take(key).await? {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<(), Error>(())
    })
    .await??;
    peer.close().await?;
    Ok(())
}

#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn postgres_leases_report_missing_feature() {
    let leases = PostgresLeases::new(Secret::from(
        "postgres://lorebay.example.com/example".to_owned(),
    ));

    let result = leases.open().await;

    assert!(
        matches!(result, Err(error) if error.to_string().contains("lorebay-database/postgres")),
        "the error names the feature needed to open a Postgres lease session"
    );
}
