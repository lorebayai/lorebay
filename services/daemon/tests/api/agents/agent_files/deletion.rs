use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use super::helpers::registration;
use crate::helpers::{Server, assert_problem, list_page, login, namespace_space_path, request};
use crate::idempotency::{replay, send};
use crate::tasks::helpers::{SPACE, create, setup, space_member};

fn file_path(file: &Value) -> String {
    format!(
        "{}/files/{}",
        namespace_space_path(SPACE),
        file["key"].as_str().unwrap()
    )
}

async fn store(server: &Server, caller: &Value, task: &Value, text: &str) -> Value {
    let response = registration(
        server,
        caller,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"report.txt", "description":text, "content":text, "encoding":"utf-8"}),
    )
    .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn delete(
    server: &Server,
    caller: &Value,
    file: &Value,
    version: i64,
    body: Value,
) -> Response {
    request(
        server,
        caller,
        Method::DELETE,
        &format!("{}/versions/{version}", file_path(file)),
        body,
    )
    .await
}

#[tokio::test]
async fn delete_file_version_maps_preview_and_tombstone() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Release evidence").await;
    let file = store(&server, &agent, &task, "Report").await;
    let response = delete(&server, &owner, &file, 1, json!({"reason":"Outdated"})).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let preview = response.json::<Value>().await.unwrap();
    assert_eq!(preview["preview"][0]["number"], 1);
    assert!(preview["preview"][1].as_str().unwrap().contains("for good"));
    let response = delete(
        &server,
        &owner,
        &file,
        1,
        json!({"reason":"Outdated", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let deleted = response.json::<Value>().await.unwrap();
    assert_eq!(deleted["id"], file["id"]);
    assert_eq!(deleted["tombstone_code"], "file_gone.deleted");
    assert_eq!(deleted["tombstone_values"]["reason"], "Outdated");
    server.stop().await;
}

#[tokio::test]
async fn agent_delete_file_raises_approval() {
    let (server, _owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Reviewed deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    let asked = delete(&server, &agent, &file, 1, json!({"reason":"Outdated"})).await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    let asked = asked.json::<Value>().await.unwrap();
    assert_eq!(asked["outcome"], "waiting");
    assert!(asked["request"]["id"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn demoted_lead_cannot_replay_file_deletion() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Replayed deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let admin = login(&server, "bob").await;
    let path = format!("{}/versions/1", file_path(&file));
    let body = json!({"reason":"Outdated", "confirm":true});
    let (_, key) = replay(
        &server,
        &admin,
        (Method::DELETE, &path),
        (body.clone(), None),
        StatusCode::OK,
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "contributor").await;
    assert_problem(
        send(&server, &admin, (Method::DELETE, &path, &key), body).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let tombstone = list_page(&server, &owner, &file_path(&file), &[("v", "1")]).await;
    assert!(tombstone.get("id").is_none());
    assert_eq!(tombstone["tombstone_values"]["by"], "bob");
    assert_eq!(tombstone["tombstone_values"]["reason"], "Outdated");
    server.stop().await;
}
