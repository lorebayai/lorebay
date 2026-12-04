use std::sync::Arc;

use lorebay_jobs::Job;
use lorebay_types::SystemClock;

use crate::EventRetentionJob;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#347): return Core's time-driven and background jobs.
    vec![Arc::new(EventRetentionJob::new(Arc::new(SystemClock)))]
}
