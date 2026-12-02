use std::sync::Arc;

use crate::Job;

pub fn jobs() -> Vec<Arc<dyn Job>> {
    // TODO(#342): return the retention job.
    Vec::new()
}
