use std::time::Duration;

use chrono::DateTime;
use serde_json::{Value, json};

pub use addresses::*;
pub use database::{
    Directory, backdate_device_last_signed_in, demote_space_owners, grant_org_admin, grant_reach,
};
pub use files::*;
pub use lorebay_testkit::{PKCE_CHALLENGE, PKCE_VERIFIER, assert_problem, write_users_file};
pub use mcp::*;
pub use server::{
    Server, approval, create_space, create_space_with_slug, done_result, list, list_page,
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

mod addresses;
mod database;
mod files;
mod mcp;
pub mod server;
mod sign_in;
mod worker_events;

/// A failed finish with all eight note-sized text sections present.
pub fn full_failed_finish() -> Value {
    let note = "😀".repeat(20_000);
    json!({"state":"failed", "reason":"The service needs another review", "tried":note, "needs":note, "next":note,
        "result":{"headline":"Recorded the partial result", "decisions":[{"choice":note}],
        "verified":[{"what":note,"outcome":"pass"}], "open":[{"text":note}],
        "next":note,"confidence":{"level":"high","reason":note}}})
}

pub fn escaped_notes(body: &Value) -> String {
    body.to_string().replace('😀', "\\ud83d\\ude00")
}

pub async fn archive_space_confirmed(server: &Server, tokens: &Value, space: &str) -> Value {
    let path = format!("{}/archive", namespace_space_path(space));
    confirmed_empty_write(server, tokens, reqwest::Method::POST, &path).await
}

pub async fn remove_space_member_confirmed(
    server: &Server,
    tokens: &Value,
    space: &str,
    username: &str,
) -> Value {
    let path = format!("{}/members/{username}", namespace_space_path(space));
    confirmed_empty_write(server, tokens, reqwest::Method::DELETE, &path).await
}

pub async fn preview_confirmation(
    server: &Server,
    tokens: &Value,
    method: reqwest::Method,
    path: &str,
    mut body: Value,
) -> String {
    body["confirm"] = json!(false);
    let preview = request(server, tokens, method, path, body).await;
    assert_eq!(preview.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    preview.json::<Value>().await.unwrap()["confirmation"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn confirmed_empty_write(
    server: &Server,
    tokens: &Value,
    method: reqwest::Method,
    path: &str,
) -> Value {
    let confirmation = preview_confirmation(server, tokens, method.clone(), path, json!({})).await;
    let response = request(
        server,
        tokens,
        method,
        path,
        json!({"confirm":true,"confirmation":confirmation}),
    )
    .await;
    let status = response.status();
    let text = response.text().await.unwrap();
    assert_eq!(status, reqwest::StatusCode::OK, "{text}");
    serde_json::from_str(&text).unwrap()
}
