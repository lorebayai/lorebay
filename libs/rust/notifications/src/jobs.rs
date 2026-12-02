use std::sync::Arc;

use lorebay_jobs::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#345): return the delivery worker and the digest job.
    Vec::new()
}
