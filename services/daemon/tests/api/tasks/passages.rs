use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Server, authorize_for, call, call_error, done_result, namespace_space_path, request, task_key,
};
use crate::idempotency::send;

use super::helpers::{SPACE, create, expire_claim, read, setup, tasks_path};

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

async fn change(server: &Server, agent: &Value, task: &Value, body: Value) -> Value {
    let response = request(
        server,
        agent,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    done_result(response.json::<Value>().await.unwrap())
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
async fn change_task_refuses_ambiguous_passage_quote_without_writing() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Ambiguous quote").await;
    let file = upload_deliverable(
        &server,
        &agent,
        &task,
        ("requested", "dup.md", "repeat\nmiddle\nrepeat\n"),
    )
    .await;
    change(
        &server,
        &agent,
        &task,
        json!({"result": {"headline": "Baseline"}}),
    )
    .await;
    let baseline = read(&server, &person, &task_key(1)).await;
    let problem = call_error(
        &server,
        &agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Should not save",
                "open": [{
                    "kind": "note",
                    "text": "Ambiguous",
                    "passage": {"file": file["id"], "quote": "repeat"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.passage_ambiguous");
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("1, 3") && detail.ends_with(", or give version and lines."),
        "{detail}"
    );
    assert_eq!(read(&server, &person, &task_key(1)).await, baseline);
    server.stop().await;
}

#[tokio::test]
async fn change_task_in_archived_space_refuses_space_archived_before_not_holder() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Archived lookup").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    let other = authorize_for(&server, &person, "Other agent").await;
    let archive_key = Uuid::now_v7().to_string();
    let archive = send(
        &server,
        &person,
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/archive",
            &archive_key,
        ),
        json!({"confirm": true}),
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

#[tokio::test]
async fn finish_task_refuses_overdue_claim_before_passage_lookup() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Overdue claim lookup").await;
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", "a\n")).await;
    expire_claim(&server, &task, Duration::from_secs(86_460)).await;
    let problem = call_error(
        &server,
        &agent,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Done",
                "open": [{
                    "kind": "note",
                    "text": "Overdue",
                    "passage": {"file": file["id"], "quote": "absent"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.failed");
    server.stop().await;
}

#[tokio::test]
async fn change_task_caps_listed_passage_lines_and_counts_remainder() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Many matching lines").await;
    let content = "hit\n".repeat(12);
    let file =
        upload_deliverable(&server, &agent, &task, ("requested", "many.txt", &content)).await;
    let problem = call_error(
        &server,
        &agent,
        "change_task",
        json!({
            "task_id": task["task_id"],
            "result": {
                "headline": "Draft",
                "open": [{
                    "kind": "note",
                    "text": "Too many hits",
                    "passage": {"file": file["id"], "quote": "hit"}
                }]
            }
        }),
    )
    .await;
    assert_eq!(problem["code"], "task.passage_ambiguous");
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("is on 12 lines of")
            && detail.contains("lines 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, and 2 more"),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn add_checkpoint_resolves_passage_from_file_and_quote() {
    let (server, _person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Checkpoint quote passage").await;
    let content = "<!--note-->\r\nUsers: 25\r\nTeams: 3\n";
    let file = upload_deliverable(&server, &agent, &task, ("requested", "faq.md", content)).await;
    let added = call(
        &server,
        &agent,
        "add_checkpoint",
        json!({
            "task_id": task["task_id"],
            "headline": "Checked faq",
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
        added["checkpoint"]["result"]["result"]["open"][0]["passage"],
        json!({
            "file": {"id": file["id"], "key": "F-1", "name": "T-1/faq.md", "short_link": file["short_link"]},
            "version": 1,
            "lines": {"start": 2, "end": 2},
            "quote": "Users: 25"
        })
    );
    server.stop().await;
}
