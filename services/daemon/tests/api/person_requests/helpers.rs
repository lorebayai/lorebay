use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, create_space, knowledge_key, list_page, namespace_space_path, request, request_key,
    space_path,
};

pub const BODY_LIMIT: usize = 6 * 1024 * 1024 + 12 * (200 + 500 + 200) + 6 + 1024;

pub fn knowledge_path() -> String {
    format!("{}/knowledge", space_path("team"))
}

pub fn requests_path() -> String {
    format!("{}/requests", namespace_space_path("team"))
}

pub fn submit_path() -> String {
    format!("{}/knowledge/propose", namespace_space_path("team"))
}

pub fn proposal_path(key: &str) -> String {
    format!("{}/knowledge/proposals/{key}", namespace_space_path("team"))
}

pub async fn setup() -> (Server, Value) {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team", "Shared").await;
    (server, owner)
}

pub async fn data(response: Response, status: StatusCode) -> Value {
    let observed = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(observed, status, "{body}");
    body["data"].clone()
}

pub async fn body(response: Response, status: StatusCode) -> Value {
    let observed = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(observed, status, "{body}");
    body
}

pub fn creation(name: &str) -> Value {
    json!({"action":"create", "name":name, "summary":"Summary", "content":"Content"})
}

pub fn by_key(key: &str) -> String {
    format!("{}/{key}", requests_path())
}

pub async fn submit(server: &Server, caller: &Value, request_body: Value) -> Value {
    body(
        request(server, caller, Method::POST, &submit_path(), request_body).await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn read(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(server, caller, &by_key(key), &[]).await
}

pub async fn approve(server: &Server, caller: &Value, key: &str) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/approve", proposal_path(key)),
            json!({"revision":1}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn reject(server: &Server, caller: &Value, key: &str) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/decline", proposal_path(key)),
            json!({"reason":"Superseded","revision":1}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn seed(server: &Server, owner: &Value, name: &str) -> Value {
    let mut body = creation(name);
    body.as_object_mut().unwrap().remove("action");
    data(
        request(server, owner, Method::POST, &knowledge_path(), body).await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn entry(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/by-key/{key}", knowledge_path()),
        &[],
    )
    .await["data"]
        .clone()
}

pub fn with_task(mut body: Value, task: &Value) -> Value {
    body["task_id"] = task["task_id"].clone();
    body
}

pub async fn submit_from_task(server: &Server, agent: &Value, task: &Value) -> Value {
    body(
        request(
            server,
            agent,
            Method::POST,
            &submit_path(),
            with_task(creation("Agent guide"), task),
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn raw(server: &Server, caller: &Value, path: &str, body: String) -> Response {
    server
        .client
        .post(format!("{}{path}", server.api_base()))
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap()
}

pub async fn submit_deleted_targets(server: &Server, owner: &Value, agent: &Value, task: &Value) {
    let seeded = seed(server, owner, "Deleted guide").await;
    data(
        request(
            server,
            owner,
            Method::DELETE,
            &format!("{}/by-key/{}?version=1", knowledge_path(), knowledge_key(1)),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let result = body(
        request(
            server,
            agent,
            Method::POST,
            &submit_path(),
            with_task(
                json!({"action":"change","target_name":"deleted GUIDE","summary":"Restore summary"}),
                task,
            ),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(result["base_version"], 2);
    assert_eq!(
        result["target"],
        json!({"id":seeded["id"],"key":knowledge_key(1),"name":"Deleted guide"})
    );
    assert_eq!(result["task_title"], "Improve guide");
    assert_eq!(
        read(server, owner, &request_key(2)).await["new_summary"],
        "Restore summary"
    );
    assert_eq!(
        submit(
            server,
            owner,
            json!({"action":"delete","target_key":knowledge_key(1)})
        )
        .await["base_version"],
        2
    );
}

pub async fn versions(server: &Server, caller: &Value, key: &str) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/by-key/{key}/versions", knowledge_path()),
        &[("page_size", "100")],
    )
    .await["data"]
        .clone()
}

pub async fn old_entry(server: &Server, caller: &Value, key: &str, version: i64) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/by-key/{key}/versions/{version}", knowledge_path()),
        &[],
    )
    .await["data"]
        .clone()
}

pub async fn change_entry(server: &Server, owner: &Value, key: &str, mut changes: Value) -> Value {
    changes["version"] = entry(server, owner, key).await["version"].clone();
    data(
        request(
            server,
            owner,
            Method::PATCH,
            &format!("{}/by-key/{key}", knowledge_path()),
            changes,
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub async fn delete_entry(server: &Server, owner: &Value, key: &str) -> Value {
    let version = entry(server, owner, key).await["version"].as_i64().unwrap();
    data(
        request(
            server,
            owner,
            Method::DELETE,
            &format!("{}/by-key/{key}?version={version}", knowledge_path()),
            Value::Null,
        )
        .await,
        StatusCode::OK,
    )
    .await
}

pub fn assert_version(
    version: &Value,
    number: i64,
    kind: &str,
    person: &str,
    person_request: Option<&str>,
) {
    assert_eq!(version["version"], number);
    assert_eq!(version["kind"], kind);
    assert_eq!(version["applied_by"], person);
    assert!(version["applied_at"].as_i64().unwrap() > 0);
    assert_eq!(version["request_key"], json!(person_request));
}

pub async fn revise(server: &Server, caller: &Value, key: &str, changes: Value) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/revisions", by_key(key)),
            changes,
        )
        .await,
        StatusCode::CREATED,
    )
    .await
}

pub async fn approve_revision(server: &Server, caller: &Value, key: &str, revision: i64) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/approve", proposal_path(key)),
            json!({"revision":revision}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}
