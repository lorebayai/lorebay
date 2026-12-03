use std::time::Duration;

use lorebay_database::RetentionRule;

use crate::Config;
use crate::idempotency::RUN_RETENTION;

/// Keeps idempotency records and rate-limit windows until their stored expiry.
pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    vec![
        RUN_RETENTION,
        RetentionRule {
            table: "rate_limit",
            age_column: "expires_at",
            window: Duration::ZERO,
            children: &[],
        },
    ]
}
