use lorebay_database::RetentionRule;

use crate::Config;

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#342): retain idempotency records until `expires_at` and rate-limit windows until they end.
    Vec::new()
}
