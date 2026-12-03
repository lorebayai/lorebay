use std::sync::Arc;

use lorebay_database::RetentionRule;

use crate::Job;

pub fn jobs(_retention_rules: Vec<RetentionRule>) -> Vec<Arc<dyn Job>> {
    // TODO(#342): return the retention job, which applies `_retention_rules`.
    Vec::new()
}
