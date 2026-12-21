use std::time::Duration;

use lorebay_database::{RetentionChild, RetentionRule};

use crate::Config;

const EXPORT_CHILDREN: &[RetentionChild] = &[RetentionChild {
    table: "export_contents",
    foreign_key: "export_id",
    parent_key: "id",
}];

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("export")
            .age_column("retain_until")
            .window(Duration::ZERO)
            .children(EXPORT_CHILDREN)
            .build(),
    ]
}
