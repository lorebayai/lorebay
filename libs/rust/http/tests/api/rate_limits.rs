mod database {
    use std::sync::Arc;

    use anyhow::Result;
    use lorebay_http::{DatabaseRateLimitStore, RateLimitStore};
    use lorebay_types::Clock;

    use crate::helpers::{RateLimitDatabase, rate_limit_database};

    lorebay_testkit::conformance_rate_limiter!(two_processes);

    async fn two_processes(
        clock: Arc<dyn Clock>,
    ) -> Result<([Arc<dyn RateLimitStore>; 2], RateLimitDatabase)> {
        let database = rate_limit_database().await;
        let first = DatabaseRateLimitStore::new(database.connect().await, Arc::clone(&clock));
        let second = DatabaseRateLimitStore::new(database.connect().await, clock);
        Ok(([Arc::new(first), Arc::new(second)], database))
    }
}

mod memory {
    use std::num::NonZeroU32;
    use std::sync::Arc;
    use std::time::{Duration, UNIX_EPOCH};

    use anyhow::{Context, Result};
    use lorebay_http::{AttemptLimit, Decision, MemoryRateLimitStore, RateLimitStore};
    use lorebay_types::Clock;

    use crate::helpers::{ManualClock, rate_limit_database};

    lorebay_testkit::conformance_rate_limiter!(one_process);

    async fn one_process(clock: Arc<dyn Clock>) -> Result<([Arc<dyn RateLimitStore>; 2], ())> {
        let store: Arc<dyn RateLimitStore> = Arc::new(MemoryRateLimitStore::new(clock));
        Ok(([Arc::clone(&store), store], ()))
    }

    #[tokio::test]
    async fn memory_reservation_rollback_preserves_prior_and_rolled_window() -> Result<()> {
        let clock = Arc::new(ManualClock::new(
            UNIX_EPOCH + Duration::from_secs(1_800_000_000),
        ));
        let store = MemoryRateLimitStore::new(clock.clone());
        let db = rate_limit_database().await.connect().await;
        let window = Duration::from_secs(60);
        let limit = AttemptLimit::builder()
            .attempts(NonZeroU32::new(2).context("positive limit")?)
            .build();

        assert_eq!(store.hit("alice", window, &limit).await?, Decision::Allowed);
        let tx = db.begin_write().await?;
        let reserved = store
            .hit_in_transaction(&tx, "alice", window, &limit)
            .context("MemoryRateLimitStore supports hit_in_transaction")?
            .await?;
        assert_eq!(reserved.decision, Decision::Allowed);
        let token = reserved.reservation.context("expected reservation")?;
        let _ = tx.rollback().await;

        store.release_reservation(token.clone()).await?;
        assert_eq!(store.hit("alice", window, &limit).await?, Decision::Allowed);
        assert_eq!(
            store.hit("alice", window, &limit).await?,
            Decision::Limited {
                retry_after: window
            }
        );

        clock.advance(window);
        let tx2 = db.begin_write().await?;
        let next_window = store
            .hit_in_transaction(&tx2, "alice", window, &limit)
            .context("hit_in_transaction")?
            .await?;
        assert_eq!(next_window.decision, Decision::Allowed);
        let _ = tx2.rollback().await;

        // Releasing a reservation from the older window must not decrement the new window.
        store.release_reservation(token).await?;
        assert_eq!(store.hit("alice", window, &limit).await?, Decision::Allowed);
        assert_eq!(
            store.hit("alice", window, &limit).await?,
            Decision::Limited {
                retry_after: window
            }
        );
        Ok(())
    }
}
