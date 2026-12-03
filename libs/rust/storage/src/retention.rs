use lorebay_database::RetentionRule;

use crate::Config;

/// Returns the storage crate's retention rules, currently an empty list.
pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#343): register retention for completed `purge_rows`.
    Vec::new()
}
