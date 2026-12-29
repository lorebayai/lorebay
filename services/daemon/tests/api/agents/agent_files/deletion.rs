use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::helpers::registration;
use crate::helpers::{Server, assert_problem, list_page, login, namespace_space_path, request};
use crate::idempotency::{replay, send};
use crate::tasks::helpers::{SPACE, create, setup, setup_on, space_member};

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

#[tokio::test]
async fn trim_deletes_only_counted_unheld_versions() {
    let server =
        Server::configured(|config| config["files"]["advanced"]["trim"]["batch"] = json!(1)).await;
    let (server, owner, agent) = setup_on(server).await;
    let task = create(&server, &agent, SPACE, "Trim old drafts").await;
    let file = store(&server, &agent, &task, "Pinned").await;
    store(&server, &agent, &task, "Free").await;
    store(&server, &agent, &task, "Free").await;
    store(&server, &agent, &task, "Current").await;
    let pin = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/pins", namespace_space_path(SPACE)),
        json!({"target":format!("/team/team/files/{}?v=1", file["key"].as_str().unwrap())}),
    )
    .await;
    assert_eq!(pin.status(), StatusCode::CREATED);
    let held = result_held_version(&server, &agent).await;
    let storage_path = format!("{}/files/storage", namespace_space_path(SPACE));
    let before = list_page(&server, &owner, &storage_path, &[]).await;
    let response = trim_call(&server, &owner, json!({"reason":"Old drafts"})).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let preview = response.json::<Value>().await.unwrap();
    assert_eq!(preview["preview"][0]["versions"], 2, "{preview}");
    assert_eq!(preview["preview"][0]["bytes"], 8);
    let response = trim_call(
        &server,
        &owner,
        json!({"plan":preview["preview"][0]["plan"], "confirm":true, "reason":"Old drafts"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let run = wait_trim(&server, &owner, response.json::<Value>().await.unwrap()).await;
    assert_eq!(run["state"], "done");
    assert_eq!(run["versions_deleted"], 2);
    let tombstone = list_page(&server, &owner, &file_path(&file), &[("v", "2")]).await;
    assert_eq!(tombstone["tombstone_values"]["reason"], "Old drafts");
    let kept = list_page(&server, &owner, &file_path(&file), &[("v", "1")]).await;
    assert!(kept["versions"].is_array(), "{kept}");
    let kept = list_page(&server, &owner, &file_path(&held), &[("v", "1")]).await;
    assert!(kept["versions"].is_array(), "{kept}");
    let after = list_page(&server, &owner, &storage_path, &[]).await;
    assert_eq!(
        before["total"].as_u64().unwrap() - after["total"].as_u64().unwrap(),
        8
    );
    server.stop().await;
}

async fn trim_call(server: &Server, caller: &Value, body: Value) -> Response {
    request(
        server,
        caller,
        Method::DELETE,
        &format!(
            "{}/files/versions?superseded=true",
            namespace_space_path(SPACE)
        ),
        body,
    )
    .await
}

async fn result_held_version(server: &Server, agent: &Value) -> Value {
    let task = create(server, agent, SPACE, "A retained result").await;
    let file = store(server, agent, &task, "Published").await;
    let task_path = format!(
        "{}/tasks/{}",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let checkpoint = request(
        server,
        agent,
        Method::POST,
        &format!("{task_path}/checkpoints"),
        json!({"headline":"Published", "result":{"headline":"Published"}}),
    )
    .await;
    assert_eq!(checkpoint.status(), StatusCode::CREATED);
    store(server, agent, &task, "New edition").await;
    file
}

#[tokio::test]
async fn trim_refusals() {
    let (server, owner, agent) = setup().await;
    assert_problem(
        trim_call(&server, &owner, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let contributor = login(&server, "bob").await;
    assert_problem(
        trim_call(&server, &contributor, json!({"reason":"Old"})).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let task = create(&server, &agent, SPACE, "Agent trim approval").await;
    store(&server, &agent, &task, "First").await;
    store(&server, &agent, &task, "Second").await;
    let response = trim_call(&server, &agent, json!({"reason":"Old"})).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(response.json::<Value>().await.unwrap()["request"]["id"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn trim_unsupported_is_refused() {
    let server = Server::configured(|config| config["release"]["trim"] = json!(false)).await;
    let (server, owner, _) = setup_on(server).await;
    assert_problem(
        trim_call(&server, &owner, json!({"reason":"Old"})).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    server.stop().await;
}

async fn wait_trim(server: &Server, caller: &Value, mut run: Value) -> Value {
    let completed = timeout(Duration::from_secs(120), async {
        while run["state"] == "running" {
            let response = trim_call(
                server,
                caller,
                json!({"reason":"A later reason", "confirm":true, "plan":run["plan"]["plan"]}),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            run = response.json::<Value>().await.unwrap();
        }
        run.clone()
    })
    .await;
    completed.unwrap_or_else(|error| panic!("Trim did not end: {error}; last progress {run}"))
}
