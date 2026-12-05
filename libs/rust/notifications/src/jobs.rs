use std::sync::Arc;

use lorebay_jobs::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#355): register notification retention with the configured delivery, relay and digest jobs.
    Vec::new()
}
