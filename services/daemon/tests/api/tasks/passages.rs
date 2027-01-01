use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{Server, authorize_for, call, call_error, namespace_space_path, request};
use crate::idempotency::send;

use super::helpers::{SPACE, create, setup};

async fn upload_deliverable(
    server: &Server,
    agent: &Value,
    task: &Value,
    (role, name, content): (&str, &str, &str),
) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/upload",
            namespace_space_path(SPACE),
            task["task_id"].as_str().unwrap()
        ),
        json!({
            "name": name,
            "size": content.len(),
            "role": role,
            "description": format!("{role} artifact"),
            "content": content,
            "encoding": "utf-8"
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()
}

#[tokio::test]
async fn finish_task_resolves_passage_from_file_and_quote() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Quote only passage").await;
    let content = "<!--note-->\r\nUsers: 25\r\nTeams: 3\n";
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", content)).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Quote resolved",
                "open": [{
                    "kind": "note",
                    "text": "Check the user count",
                    "passage": {"file": file["id"], "quote": "Users: 25"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(
        finished["result"]["open"][0]["passage"],
        json!({
            "file": {"id": file["id"], "key": "F-1", "name": "T-1/faq.md", "short_link": file["short_link"]},
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        })
    );
    server.stop().await;
}

#[tokio::test]
async fn change_task_in_archived_space_refuses_space_archived_before_not_holder() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Archived lookup").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    let other = authorize_for(&server, &person, "Other agent").await;
    let preview = send(
        &server,
        &person,
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/archive",
            &Uuid::now_v7().to_string(),
        ),
        json!({"confirm": false}),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let confirmation = preview.json::<Value>().await.unwrap()["confirmation"]
        .as_str()
        .unwrap()
        .to_owned();
    let archive_key = Uuid::now_v7().to_string();
    let archive = send(
        &server,
        &person,
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/archive",
            &archive_key,
        ),
        json!({"confirm": true, "confirmation": confirmation}),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::OK);
    let problem = call_error(
        &server,
        &other,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Draft",
                "open": [{
                    "kind": "note",
                    "text": "Blocked",
                    "passage": {"file": file["id"], "quote": "a"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "space.archived");
    server.stop().await;
}
