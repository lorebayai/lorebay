use std::sync::Arc;

use lorebay_database::RetentionRule;

use crate::{Job, RetentionJob};

/// Registers the library's retention job with the supplied rules.
pub fn jobs(retention_rules: Vec<RetentionRule>) -> Vec<Arc<dyn Job>> {
    vec![Arc::new(RetentionJob::new(retention_rules))]
}
