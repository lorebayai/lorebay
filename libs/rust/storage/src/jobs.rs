use std::sync::Arc;

use lorebay_jobs::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#350): return the purge and erasure jobs.
    Vec::new()
}
