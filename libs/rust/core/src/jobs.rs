use std::sync::Arc;

use lorebay_jobs::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#347): return Core's time-driven and background jobs.
    Vec::new()
}
