use lorebay_database::RetentionRule;

use crate::Config;

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#345): retain notification rows past their windows.
    Vec::new()
}
