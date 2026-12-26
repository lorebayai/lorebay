use std::time::Duration;

use lorebay_database::{RetentionChild, RetentionRule};

use crate::Settings;

const HOUR: Duration = Duration::from_secs(3_600);
const AGENT_SIGN_IN_CHILDREN: &[RetentionChild] = &[
    RetentionChild {
        table: "consent_hand_off",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
    RetentionChild {
        table: "agent_session",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
    RetentionChild {
        table: "space_agent_delivery",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
    RetentionChild {
        table: "agent_sign_in_agent",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
    RetentionChild {
        table: "refresh_token_history",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
    RetentionChild {
        table: "oauth_code",
        foreign_key: "agent_sign_in_id",
        parent_key: "id",
    },
];
const SESSION_HISTORY: &[RetentionChild] = &[RetentionChild {
    table: "refresh_token_history",
    foreign_key: "session_id",
    parent_key: "id",
}];
const SETUP_LINK_CONFIRMS: &[RetentionChild] = &[RetentionChild {
    table: "setup_link_confirm",
    foreign_key: "setup_link_id",
    parent_key: "id",
}];

/// How long auth's records last, from its `Settings`.
pub fn retention_rules(settings: &Settings) -> Vec<RetentionRule> {
    let idle_sessions = settings.browser_idle + settings.ended_sessions;
    vec![
        RetentionRule::builder()
            .table("account_link")
            .age_column("expires_at")
            .window(Duration::ZERO)
            .build(),
        RetentionRule::builder()
            .table("agent_sign_in")
            .age_column("ended_at")
            .window(settings.ended_sign_ins)
            .children(AGENT_SIGN_IN_CHILDREN)
            .build(),
        RetentionRule::builder()
            .table("session")
            .age_column("last_used_at")
            .window(idle_sessions)
            .children(SESSION_HISTORY)
            .build(),
        RetentionRule::builder()
            .table("session")
            .age_column("ended_at")
            .window(settings.ended_sessions)
            .children(SESSION_HISTORY)
            .build(),
        RetentionRule::builder()
            .table("device")
            .age_column("last_signed_in_at")
            .window(settings.unused_devices)
            .build(),
        RetentionRule::builder()
            .table("setup_link")
            .age_column("expires_at")
            .window(settings.old_setup_links)
            .children(SETUP_LINK_CONFIRMS)
            .build(),
        RetentionRule::builder()
            .table("setup_link_confirm")
            .age_column("expires_at")
            .window(settings.old_setup_links)
            .build(),
        RetentionRule::builder()
            .table("account_email_change")
            .age_column("expires_at")
            .window(Duration::ZERO)
            .build(),
        RetentionRule::builder()
            .table("token_signing_key")
            .age_column("expires_at")
            .window(Duration::ZERO)
            .build(),
        RetentionRule::builder()
            .table("sign_in_attempt_receipt")
            .age_column("received_at")
            .window(HOUR)
            .build(),
    ]
}
