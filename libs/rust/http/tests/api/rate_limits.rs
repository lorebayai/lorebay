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
    use std::sync::Arc;

    use anyhow::Result;
    use lorebay_http::{MemoryRateLimitStore, RateLimitStore};
    use lorebay_types::Clock;

    lorebay_testkit::conformance_rate_limiter!(one_process);

    async fn one_process(clock: Arc<dyn Clock>) -> Result<([Arc<dyn RateLimitStore>; 2], ())> {
        let store: Arc<dyn RateLimitStore> = Arc::new(MemoryRateLimitStore::new(clock));
        Ok(([Arc::clone(&store), store], ()))
    }
}
