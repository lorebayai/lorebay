use lorebay_database::RetentionRule;

use crate::Config;

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#345): retain audit entries for 400 days.
    Vec::new()
}
