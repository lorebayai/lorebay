use std::time::Duration;

use lorebay_database::RetentionRule;

/// Done purge rows leave at retention's next run; tombstones remain permanently.
pub fn retention_rules() -> Vec<RetentionRule> {
    vec![RetentionRule {
        table: "purge_rows",
        age_column: "done_at",
        window: Duration::ZERO,
        children: &[],
    }]
}
