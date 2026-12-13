use std::time::Duration;

use lorebay_database::{RetentionChild, RetentionRule};

use crate::Config;

const DAY: Duration = Duration::from_secs(86_400);
const SESSION_HISTORY: &[RetentionChild] = &[RetentionChild {
    table: "refresh_token_history",
    foreign_key: "session_id",
    parent_key: "id",
}];

pub fn retention_rules(_config: &Config, _sign_in_retention: Duration) -> Vec<RetentionRule> {
    // TODO(#434): retain the previous addresses of email changes.
    vec![
        RetentionRule::builder()
            .table("session")
            .age_column("last_used_at")
            .window(430 * DAY)
            .children(SESSION_HISTORY)
            .build(),
        RetentionRule::builder()
            .table("session")
            .age_column("ended_at")
            .window(30 * DAY)
            .children(SESSION_HISTORY)
            .build(),
        RetentionRule::builder()
            .table("device")
            .age_column("last_signed_in_at")
            .window(400 * DAY)
            .build(),
        RetentionRule::builder()
            .table("setup_link")
            .age_column("expires_at")
            .window(30 * DAY)
            .build(),
    ]
}
