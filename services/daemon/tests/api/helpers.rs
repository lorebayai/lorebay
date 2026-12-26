use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::DateTime;
use reqwest::StatusCode;
use serde_json::{Value, json};

pub use addresses::*;
pub use database::{
    Directory, backdate_device_last_signed_in, demote_space_owners, grant_org_admin, grant_reach,
    inject_legacy_personal_context_text, observe_postgres_event_log, pause_postgres_event_log,
    promote_person_admin, sqlite_database, wait_for_postgres_locks,
};
pub use files::*;
pub use fixtures::{password_hash, write_users};
pub use mcp::*;
pub use server::{
    Server, assert_problem, create_space, create_space_with_slug, done_result, list, list_page,
    list_response, request, two_people, two_people_with_personal_spaces, walk, web_page,
    web_response, without_join_times,
};
pub use sign_in::*;

pub const TEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
pub const TEST_USERNAME: &str = "alice";
pub const TEST_PASSWORD: &str = "correct horse battery staple";
pub const ADMIN_PERMISSIONS: &[&str] = &[
    "read_tenant",
    "manage_tenant",
    "manage_members",
    "manage_agents",
    "read_audit_log",
    "export_org",
    "read_content",
    "write_content",
];

pub async fn assert_invalid_cursor_times(
    server: &Server,
    tokens: &Value,
    path: &str,
    cursor: &str,
    value: impl Fn(i64) -> String,
) {
    let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).unwrap()).unwrap();
    let parts: Vec<&str> = decoded.splitn(4, '\n').collect();
    assert_eq!(
        parts.len(),
        4,
        "expected 4-line keyset cursor, got: {decoded}"
    );
    let prefix = format!("{}\n{}\n{}", parts[0], parts[1], parts[2]);
    let tag = &parts[3][..1];
    let control = URL_SAFE_NO_PAD.encode(format!("{prefix}\n{tag}{}", value(1_700_000_000_000)));
    assert_eq!(
        list_response(path, server, tokens, &[("cursor", &control)])
            .await
            .status(),
        StatusCode::OK
    );
    for time in [-1, 253_402_300_800_000, i64::MAX] {
        let forged = URL_SAFE_NO_PAD.encode(format!("{prefix}\n{tag}{}", value(time)));
        assert_problem(
            list_response(path, server, tokens, &[("cursor", &forged)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

pub fn millis(time: &Value) -> Value {
    json!(
        DateTime::parse_from_rfc3339(time.as_str().unwrap())
            .unwrap()
            .timestamp_millis()
    )
}

/// Drops each agent's tool mark and person, which only Web API task and Knowledge answers carry.
pub fn without_marks(value: Value) -> Value {
    match value {
        Value::Object(mut fields) => {
            for mark in ["agent", "planner_agent", "state_changed_agent"] {
                fields.remove(&format!("{mark}_vendor"));
                fields.remove(&format!("{mark}_sponsor"));
            }
            if let Some(Value::Object(by)) = fields.get_mut("by") {
                by.remove("vendor");
                by.remove("sponsor");
            }
            if let Some(Value::Object(writer)) = fields.get_mut("written_by")
                && let Some(Value::Object(agent)) = writer.get_mut("agent")
            {
                agent.remove("vendor");
            }
            Value::Object(
                fields
                    .into_iter()
                    .map(|(key, field)| (key, without_marks(field)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(without_marks).collect()),
        value => value,
    }
}

/// The MCP form of a Web API answer: times in milliseconds and no tool marks.
pub fn with_millis(value: Value) -> Value {
    times_in_millis(without_marks(value))
}

fn times_in_millis(value: Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, field)| match field {
                    // Request `asked_at`, `resolved_at` and space `archived_at` stay RFC 3339 (`ApiTime`) on MCP too.
                    Value::String(_)
                        if key == "time"
                            || key == "at"
                            || (key.ends_with("_at")
                                && !matches!(
                                    key.as_str(),
                                    "archived_at" | "asked_at" | "resolved_at"
                                )) =>
                    {
                        (key, millis(&field))
                    }
                    field => (key, times_in_millis(field)),
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(times_in_millis).collect()),
        value => value,
    }
}

mod addresses;
mod database;
mod files;
mod fixtures;
mod mcp;
pub mod server;
mod sign_in;
mod worker_events;
