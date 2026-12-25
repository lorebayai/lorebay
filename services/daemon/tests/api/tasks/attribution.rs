use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::agents::agent_files::helpers::{complete, register};
use crate::helpers::{
    Server, authorize_for, call, call_error, done_result, millis, request, task_key, upload_ok,
    with_millis,
};

use super::helpers::{SPACE, append, create, outline, read, setup, tasks_path};

#[tokio::test]
async fn get_task_preserves_writer_after_refused_takeover_and_person_cancel() {
    let (server, person, agent) = setup().await;
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    let task = create(&server, &agent, SPACE, "Shared work").await;
    let original = read(&server, &person, &task_key(1)).await;
    assert_actor(&original, Some("Research agent"));
    assert_eq!(original["state_changed_at"], original["created_at"]);
    let first = append(&server, &agent, &task, "First step").await;
    let registered = register(&server, &agent, &task, 12).await;
    upload_ok(&server, &agent, &registered, "First report").await;
    let refused = call_error(
        &server,
        &peer,
        "claim_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(refused["code"], "task.held");
    let held = read(&server, &person, &task_key(1)).await;
    assert_eq!(held["holder_id"], original["holder_id"]);
    let second = append(&server, &agent, &task, "Second step").await;
    complete_ok(&server, &agent, &task, &registered).await;
    let other = register(&server, &agent, &task, 13).await;
    upload_ok(&server, &agent, &other, "Second report").await;
    complete_ok(&server, &agent, &task, &other).await;
    let changed = wait_for_review(&server, &agent, &task).await;
    assert_eq!(
        json!([first["checkpoint"]["agent"], second["checkpoint"]["agent"]]),
        json!([{"id":original["holder_id"],"name":"Research agent"},{"id":held["holder_id"],"name":"Research agent"}])
    );
    let checkpoints = json!([first["checkpoint"], second["checkpoint"]]);
    assert_eq!(outline(&server, &person, &task_key(1)).await, checkpoints);
    let fetched = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"],"include_outline":true}),
    )
    .await;
    assert_eq!(
        fetched["outline"]["items"],
        with_millis(json!([second["checkpoint"], first["checkpoint"]]))
    );
    assert_latest_report(&fetched, &registered["file"]["id"]);
    super::helpers::abandon(&server, &task).await;
    let canceled = cancel_task(&server, &person, &task).await;
    assert_actor(&canceled, None);
    assert_eq!(canceled["state_changed_at"], canceled["ended_at"]);
    assert!(millis(&canceled["state_changed_at"]).as_i64() >= changed["state_changed_at"].as_i64());
    let mut fetched = call(
        &server,
        &peer,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    fetched.as_object_mut().unwrap().remove("news");
    assert_eq!(fetched, with_millis(canceled.clone()));
    assert_eq!(read(&server, &person, &task_key(1)).await, canceled);
    server.stop().await;
}

fn assert_latest_report(task: &Value, file_id: &Value) {
    let files = task["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["id"], *file_id);
    assert_eq!(files[0]["version"], 2);
    assert_eq!(files[0]["agent_name"], "Research agent");
}

fn assert_actor(task: &Value, agent: Option<&str>) {
    assert_eq!(task["state_changed_by"], "alice");
    assert_eq!(task["state_changed_agent_name"], json!(agent));
    assert!(
        with_millis(task.clone())["state_changed_at"]
            .as_i64()
            .unwrap()
            > 0
    );
}

async fn complete_ok(server: &Server, agent: &Value, _task: &Value, registered: &Value) {
    let response = complete(server, agent, registered).await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn wait_for_review(server: &Server, peer: &Value, task: &Value) -> Value {
    call(
        server,
        peer,
        "ask_question", json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":call(server, peer, "list_spaces", json!({})).await["items"][0]["caller_person_id"],"question":"Review?","wait":true}),
    )
    .await;
    let changed = call(server, peer, "get_task", json!({"task_id":task["task_id"]})).await;
    assert_actor(&changed, Some("Research agent"));
    let repeated = call(
        server,
        peer,
        "change_task",
        json!({"task_id":task["task_id"],"title":"Continued research"}),
    )
    .await;
    assert_eq!(repeated["state_changed_at"], changed["state_changed_at"]);
    changed
}

async fn cancel_task(server: &Server, person: &Value, task: &Value) -> Value {
    let response = request(
        server,
        person,
        Method::POST,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Review stopped", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    done_result(response.json::<Value>().await.unwrap())
}
