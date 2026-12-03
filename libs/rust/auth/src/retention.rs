use lorebay_database::RetentionRule;

use crate::Config;

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#348): retain the previous addresses of email changes.
    Vec::new()
}
