use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::DateTime;
use reqwest::StatusCode;
use serde_json::{Value, json};

pub use addresses::*;
pub use database::{Directory, sqlite_database, wait_for_postgres_locks};
pub use files::*;
pub use fixtures::write_users;
pub use mcp::*;
pub use server::{
    Server, Settings, assert_problem, create_space, list, list_page, list_response, request,
    two_people, walk,
};
pub use sign_in::*;

pub const TEST_TIMEOUT: Duration = Duration::from_secs(15);
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
pub const TEST_USERNAME: &str = "alice";
pub const TEST_PASSWORD: &str = "correct horse battery staple";

pub async fn assert_invalid_cursor_times(
    server: &Server,
    tokens: &Value,
    path: &str,
    cursor: &str,
    value: impl Fn(i64) -> String,
) {
    let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).unwrap()).unwrap();
    let (binding, _) = decoded.rsplit_once('\n').unwrap();
    for time in [-1, 253_402_300_800_000, i64::MAX] {
        let forged = URL_SAFE_NO_PAD.encode(format!("{binding}\n{}", value(time)));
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

pub fn with_message(errors: &Value) -> Value {
    errors
        .as_array()
        .unwrap()
        .iter()
        .map(|error| {
            let mut error = error.as_object().unwrap().clone();
            let detail = error.remove("detail").unwrap();
            error.insert("message".to_owned(), detail);
            Value::Object(error)
        })
        .collect()
}

pub fn with_millis(value: Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, field)| match field {
                    Value::String(_) if key == "time" || key == "at" || key.ends_with("_at") => {
                        (key, millis(&field))
                    }
                    field => (key, with_millis(field)),
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(with_millis).collect()),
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
