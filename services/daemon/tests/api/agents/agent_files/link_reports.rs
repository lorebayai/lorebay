use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_for, namespace_space_path, request,
};
use crate::idempotency;
use crate::tasks::helpers::{SPACE, create, setup, space_member};

use super::helpers::registration;

const DOC_URL: &str = "https://example.com/restricted-doc";

async fn create_link(server: &Server, agent: &Value) -> Value {
    let task = create(server, agent, SPACE, "Link task").await;
    let path = format!(
        "{}/tasks/{}/link",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let resp = request(
        server,
        agent,
        Method::POST,
        &path,
        json!({"address": DOC_URL, "title": "Restricted doc"}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    resp.json().await.unwrap()
}

#[tokio::test]
async fn viewer_reports_and_replays_link_report() {
    let (server, owner, agent) = setup().await;
    let link = create_link(&server, &agent).await;
    space_member(&server, &owner, Method::POST, "viewer").await;
    let viewer = create_password_session_for(&server, "bob", DEVICE_A).await;
    let file_path = format!(
        "{}/files/{}",
        namespace_space_path(SPACE),
        link["key"].as_str().unwrap()
    );
    let report_path = format!("{file_path}/report");
    let (reported, _) = idempotency::replay(
        &server,
        &viewer,
        (Method::POST, &report_path),
        (json!({}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(reported["outcome"], "done");
    assert_eq!(reported["link"]["reports"].as_array().unwrap().len(), 1);
    assert_eq!(reported["link"]["reports"][0]["name"], "bob");
    let read_resp = server
        .internal(Method::GET, &file_path, "127.0.0.1")
        .bearer_auth(viewer["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    let status = read_resp.status();
    let read: Value = read_resp.json().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["link"]["reports"][0]["name"], "bob", "{read}");
    server.stop().await;
}

#[tokio::test]
async fn link_report_refuses_agent_and_stored_file() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Stored file").await;
    let resp = registration(
        &server,
        &agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({
            "name": "note.txt",
            "size": 3,
            "description": "A note",
            "content": "abc",
            "encoding": "utf-8"
        }),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let stored: Value = resp.json().await.unwrap();
    let report_path = format!(
        "{}/files/{}/report",
        namespace_space_path(SPACE),
        stored["key"].as_str().unwrap()
    );
    assert_problem(
        request(&server, &agent, Method::POST, &report_path, json!({})).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_problem(
        request(&server, &owner, Method::POST, &report_path, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn web_api_uploads_and_reads_link_capture() {
    let (server, _owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Web link copy").await;
    let task_id = task["task_id"].as_str().unwrap();
    let upload_resp = registration(
        &server,
        &agent,
        SPACE,
        task_id,
        json!({
            "name": "snapshot.txt",
            "description": "Web snapshot",
            "capture": true,
            "content": "Captured web text",
            "encoding": "utf-8"
        }),
    )
    .await;
    assert_eq!(upload_resp.status(), StatusCode::CREATED);
    let copy: Value = upload_resp.json().await.unwrap();

    let link_path = format!("{}/tasks/{task_id}/link", namespace_space_path(SPACE));
    let link_resp = request(
        &server,
        &agent,
        Method::POST,
        &link_path,
        json!({
            "address": DOC_URL,
            "capture": {
                "file_id": copy["id"],
                "taken_at": "2026-11-18T10:30:00Z"
            }
        }),
    )
    .await;
    assert_eq!(link_resp.status(), StatusCode::CREATED);
    let linked: Value = link_resp.json().await.unwrap();
    assert_eq!(linked["link"]["capture"]["file_id"], copy["id"]);

    let file_path = format!(
        "{}/files/{}",
        namespace_space_path(SPACE),
        linked["key"].as_str().unwrap()
    );
    let read_resp = server
        .internal(Method::GET, &file_path, "127.0.0.1")
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(read_resp.status(), StatusCode::OK);
    let detail: Value = read_resp.json().await.unwrap();
    assert_eq!(detail["link"]["capture"]["file_id"], copy["id"]);
    assert_eq!(detail["link"]["capture"]["text"], "Captured web text");
    server.stop().await;
}
