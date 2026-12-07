/// Expands to `mod job_lease_conformance`, the scenarios every job leases adapter passes.
/// `$make` is an `async fn() -> anyhow::Result<([Arc<dyn JobLeases>; 2], _)>`: two processes'
/// adapters, one shared value unless it offers `multi_replica`, and a value that keeps their
/// backend for the scenario.
#[macro_export]
macro_rules! conformance_job_leases {
    ($make:ident) => {
        mod job_lease_conformance {
            use ::std::sync::Arc;
            use ::std::time::Duration;

            use ::anyhow::Result;
            use ::lorebay_jobs::LeaseKey;
            use ::tokio::time::{sleep, timeout};

            use super::$make;

            const OTHER_CLASS: i32 = 0x6f74_6872;
            const POLL: Duration = Duration::from_millis(20);
            const TAKEOVER: Duration = Duration::from_secs(30);

            #[::tokio::test]
            async fn lease_session_releases_only_its_own_keys() -> Result<()> {
                let ([first, second], _backend) = $make().await?;
                assert_eq!(
                    first.capabilities().multi_replica,
                    !Arc::ptr_eq(&first, &second),
                    "the set runs two processes exactly where the adapter offers multi_replica"
                );
                let mut holder = first.open().await?;
                let mut peer = second.open().await?;
                let key = LeaseKey::new(902);
                let next = LeaseKey::new(903);

                assert!(
                    holder.try_take(&[]).await?.is_empty(),
                    "an empty batch reaches the session and takes nothing"
                );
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

            #[::tokio::test]
            async fn lease_session_frees_each_class_independently() -> Result<()> {
                let ([first, second], _backend) = $make().await?;
                let mut holder = first.open().await?;
                let mut other = second.open().await?;
                let key = LeaseKey::new(902);
                let elsewhere = LeaseKey::in_class(OTHER_CLASS, key.key());

                assert_eq!(holder.try_take(&[key]).await?, [key], "the key starts free");
                assert_eq!(
                    holder.try_take(&[elsewhere, elsewhere]).await?,
                    [elsewhere],
                    "the same key in another class is its own lease"
                );
                assert!(
                    other.try_take(&[key, elsewhere]).await?.is_empty(),
                    "the holder keeps the key in both classes"
                );
                assert!(
                    holder.free(elsewhere).await?,
                    "a holder frees its lease in one class"
                );
                assert_eq!(
                    other.try_take(&[key, elsewhere]).await?,
                    [elsewhere],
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

            #[::tokio::test]
            async fn dropping_lease_session_releases_its_keys() -> Result<()> {
                let ([first, second], _backend) = $make().await?;
                let mut holder = first.open().await?;
                let mut peer = second.open().await?;
                let key = LeaseKey::new(903);
                assert_eq!(holder.try_take(&[key]).await?, [key], "the key starts free");

                drop(holder);

                timeout(TAKEOVER, async {
                    while peer.try_take(&[key]).await?.is_empty() {
                        sleep(POLL).await;
                    }
                    Ok::<(), ::anyhow::Error>(())
                })
                .await??;
                peer.close().await?;
                Ok(())
            }
        }
    };
}
