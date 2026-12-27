use crate::helpers::done_result;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, create_space, list_page, namespace_space_path, request,
};

pub const CONTENT_LIMIT: usize = 50_000;
pub const ENTRY_BODY_LIMIT: usize =
    12 * CONTENT_LIMIT + 12 * (200 + 200 + 120 + 200 + 200) + 6 + 1024;

pub fn knowledge_path() -> String {
    format!("{}/knowledge", namespace_space_path("team"))
}

pub async fn setup() -> (Server, Value) {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    (server, owner)
}

pub fn active_team_identity(server: &Server) -> Value {
    json!({"id":server.space_id(), "name":"Team", "slug":"team", "state":"active", "archived_at":null, "archived_by":null, "hold":null})
}

pub async fn body(response: Response, status: StatusCode) -> Value {
    let observed = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(observed, status);
    done_result(body)
}

pub async fn create(
    server: &Server,
    owner: &Value,
    name: &str,
    summary: &str,
    content: &str,
) -> Value {
    body(
        request(
            server,
            owner,
            Method::POST,
            &knowledge_path(),
            json!({"path": name, "summary": summary, "content": content}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn seed(server: &Server, owner: &Value, name: &str) -> Value {
    create(server, owner, name, "Summary", "Content").await
}

pub fn by_key(key: &str) -> String {
    format!("{}/{key}", knowledge_path())
}

/// Drops current-version person health fields when comparing a GET against a write response.
pub fn without_health_fields(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.remove("flags");
        object.remove("review_date");
        object.remove("can_mark");
        object.remove("linked_from");
    }
    value
}

pub fn resource(path: &str, suffix: &str) -> String {
    format!("{path}/{suffix}")
}

pub fn version_metadata(entry: &Value) -> Value {
    json!({
        "version": entry["version"], "kind": entry["kind"], "rule": entry["rule"],
        "provenance": entry["provenance"],
        "request_key": null, "not_me": null,
    })
}

pub async fn mark(server: &Server, caller: &Value, path: &str, rule: bool) -> Value {
    let version = read(server, caller, path).await["version"].clone();
    body(
        request(
            server,
            caller,
            Method::POST,
            &resource(path, "rule"),
            json!({"version":version,"rule":rule}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn roll_back(server: &Server, caller: &Value, path: &str, version: i64) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &resource(path, "restore"),
            json!({"from": version, "version": read(server, caller, path).await["version"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn assert_history_target_error(
    server: &Server,
    caller: &Value,
    target: &str,
    status: StatusCode,
    code: &str,
) {
    for (method, path) in [
        (Method::GET, resource(target, "history")),
        (Method::GET, format!("{target}?r=1")),
        (Method::POST, resource(target, "restore")),
    ] {
        assert_problem(
            request(server, caller, method, &path, json!({"from":1,"version":1})).await,
            status,
            code,
        )
        .await;
    }
}

pub fn padded_body(mut body: String, length: usize) -> String {
    body.push_str(&" ".repeat(length - body.len()));
    body
}

pub async fn read(server: &Server, caller: &Value, path: &str) -> Value {
    list_page(server, caller, path, &[]).await
}

pub async fn change(server: &Server, owner: &Value, path: &str, mut changes: Value) -> Value {
    let mut entry = read(server, owner, path).await;
    if let Some(to) = changes.as_object_mut().unwrap().remove("path") {
        entry = body(
            request(
                server,
                owner,
                Method::POST,
                &format!("{path}/move"),
                json!({"version":entry["version"],"to":to}),
            )
            .await,
            StatusCode::OK,
        )
        .await;
        if changes.as_object().unwrap().is_empty() {
            return entry;
        }
    }
    changes["version"] = entry["version"].clone();
    body(
        request(
            server,
            owner,
            Method::PATCH,
            &by_key(entry["id"].as_str().unwrap()),
            changes,
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn delete(server: &Server, owner: &Value, path: &str) -> Value {
    let version = read(server, owner, path).await["version"].as_i64().unwrap();
    let path = format!("{path}?version={version}");
    body(
        request(server, owner, Method::DELETE, &path, Value::Null).await,
        StatusCode::OK,
    )
    .await
}

pub async fn keyword_pages(
    server: &Server,
    owner: &Value,
    keyword: &str,
    expected: usize,
) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = vec![("keyword", keyword), ("limit", "1")];
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page = list_page(server, owner, &knowledge_path(), &query).await;
        let items = page["items"].as_array().unwrap();
        assert!(items.len() <= 1);
        rows.extend(items.iter().cloned());
        assert!(rows.len() <= expected);
        let Some(next) = page["next_cursor"].as_str() else {
            break;
        };
        assert_eq!(items.len(), 1);
        assert_ne!(cursor.as_deref(), Some(next));
        cursor = Some(next.to_owned());
    }
    assert_eq!(rows.len(), expected);
    rows
}

pub async fn unicode_level(server: &Server, owner: &Value, prefix: &str) {
    let entry = seed(server, owner, &format!("{prefix}/Next/entry")).await;
    let page = list_page(server, owner, &knowledge_path(), &[("prefix", prefix)]).await;
    assert_eq!(
        page["items"],
        json!([{"path":format!("{prefix}/Next/"),"name":"Next","short_link":null,"space":active_team_identity(server)}])
    );
    let next = page["items"][0]["path"].as_str().unwrap();
    let page = list_page(server, owner, &knowledge_path(), &[("prefix", next)]).await;
    assert_eq!(page["items"][0]["key"], entry["key"]);
}

pub async fn raw(
    server: &Server,
    owner: &Value,
    method: Method,
    path: &str,
    body: String,
) -> Response {
    server
        .client
        .request(method, format!("{}{path}", server.api_base()))
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap()
}

pub fn text_refusals() -> Vec<(Value, &'static str, &'static str)> {
    vec![
        (json!({"summary":""}), "summary", "Must not be empty."),
        (
            json!({"summary":"s".repeat(121)}),
            "summary",
            "The summary is 121 characters; the limit is 120.",
        ),
        (
            json!({"summary":"🚀".repeat(121)}),
            "summary",
            "The summary is 121 characters; the limit is 120.",
        ),
        (
            json!({"content":"a".repeat(CONTENT_LIMIT + 1)}),
            "content",
            "The body is 50,001 characters; the limit is 50,000.",
        ),
        (
            json!({"content":"🚀".repeat(CONTENT_LIMIT + 1)}),
            "content",
            "The body is 50,001 characters; the limit is 50,000.",
        ),
    ]
}
