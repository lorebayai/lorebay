use std::sync::Arc;

use lorebay_database::RetentionRule;
use lorebay_types::Clock;

use crate::{Job, RetentionJob};

/// Registers the library's retention job with the supplied rules and clock.
pub fn jobs(retention_rules: Vec<RetentionRule>, clock: Arc<dyn Clock>) -> Vec<Arc<dyn Job>> {
    vec![Arc::new(RetentionJob::new(retention_rules, clock))]
}
