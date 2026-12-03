use std::time::Duration;

use lorebay_database::{RetentionChild, RetentionRule};

pub(crate) const RUN_RETENTION: RetentionRule = RetentionRule {
    table: "idempotency_run",
    age_column: "expires_at",
    window: Duration::ZERO,
    children: &[RetentionChild {
        table: "idempotency_item",
        foreign_key: "run_id",
        parent_key: "id",
    }],
};
