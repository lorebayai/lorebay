use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext};

pub(crate) fn oss_jobs() -> Vec<Arc<dyn Job>> {
    [
        lorebay_core::jobs(),
        lorebay_storage::jobs(),
        vec![Arc::new(PurgeExpiredIdempotency) as Arc<dyn Job>],
        lorebay_jobs::jobs(),
        lorebay_notifications::jobs(),
        lorebay_auth::jobs(),
    ]
    .concat()
}

const PURGE_EXPIRED_IDEMPOTENCY: &str = "purge_expired_idempotency";

struct PurgeExpiredIdempotency;

impl Job for PurgeExpiredIdempotency {
    fn key(&self) -> &str {
        PURGE_EXPIRED_IDEMPOTENCY
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        lorebay_http::purge_expired_idempotency(&context.database).boxed()
    }
}
