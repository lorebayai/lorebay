use std::time::Duration;

use lorebay_database::RetentionRule;

pub const AUDIT_RETENTION: Duration = Duration::from_secs(400 * 24 * 3_600);

pub fn retention_rules() -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("audit_event")
            .age_column("occurred_at")
            .window(AUDIT_RETENTION)
            .build(),
    ]
}
