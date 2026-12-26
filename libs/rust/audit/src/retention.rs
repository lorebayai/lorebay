use std::time::Duration;

use lorebay_config::{DurationText, Group, LONGEST_KEPT};
use lorebay_database::RetentionRule;

/// `history.audit_log`: how long an audit entry is kept, among the parts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AuditRetention(pub Duration);

impl AuditRetention {
    /// Checks `history.audit_log`, `1d` or more and `400d` by default, through the `history` group.
    pub fn check(written: Option<&DurationText>, group: &mut Group<'_>) -> Self {
        let kept = group.duration(
            "audit_log",
            written,
            DEFAULT_AUDIT_LOG,
            SHORTEST_AUDIT_LOG..,
        );
        Self(kept.value.min(LONGEST_KEPT))
    }
}

impl Default for AuditRetention {
    fn default() -> Self {
        Self(DEFAULT_AUDIT_LOG)
    }
}

pub fn retention_rules(kept: AuditRetention) -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("audit_event")
            .age_column("occurred_at")
            .window(kept.0)
            .build(),
    ]
}

const DEFAULT_AUDIT_LOG: Duration = Duration::from_secs(400 * 86_400);
const SHORTEST_AUDIT_LOG: Duration = Duration::from_secs(86_400);
