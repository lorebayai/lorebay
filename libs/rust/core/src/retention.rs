use std::time::Duration;

use lorebay_database::RetentionRule;

use crate::Config;

pub fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("export")
            .age_column("retain_until")
            .window(Duration::ZERO)
            .build(),
    ]
}
