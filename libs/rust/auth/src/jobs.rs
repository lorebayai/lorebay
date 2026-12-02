use std::sync::Arc;

use lorebay_jobs::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#348): return the per-org job and the OAuth cleanup jobs.
    Vec::new()
}
