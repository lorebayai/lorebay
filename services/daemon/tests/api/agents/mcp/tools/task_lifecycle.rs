use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, authorize_for, call, call_error, create_space, join_agent_in_space, list_page, login,
    namespace_path, namespace_space_path, request, task_key,
};

use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

async fn refused_hold(server: &Server, agent: &Value, task: &Value, tool: &str) -> Value {
    call_error(server, agent, tool, json!({"task_id":task["task_id"]})).await
}

#[tokio::test]
async fn claim_task_refuses_viewer_and_person_cancels_planned_task() {
    let (server, person, agent) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "viewer").await;
    let viewer = authorize_for(&server, &bob, "Viewer agent").await;
    let parent = tasks::create(&server, &agent, SPACE, "Planning work").await;
    assert_eq!(
        call_error(
            &server,
            &viewer,
            "create_task",
            json!({"space_id":server.space_id(),"title":"Viewer child","parent":parent["task_id"]}),
        )
        .await["code"],
        "access.role_not_allowed"
    );
    let task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Planned work","parent":parent["task_id"]}),
    )
    .await;
    let blocked = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Blocked work","parent":parent["task_id"],
            "blocked_by":[task["task_id"]]}),
    )
    .await;
    let read = json!({"task_id":blocked["task_id"]});
    let blocked = call(&server, &agent, "get_task", read).await;
    assert_eq!(blocked["blocked_by"][0]["task_id"], task["task_id"]);
    assert_eq!(
        refused_hold(&server, &viewer, &task, "claim_task").await["code"],
        "access.role_not_allowed"
    );
    tasks::abandon(&server, &task).await;
    let id = task["task_id"].as_str().unwrap();
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/{id}/cancel", tasks_path()),
        json!({"reason":"No longer needed", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = tasks::read(&server, &person, &task_key(2)).await;
    assert_eq!(after["state"], "canceled");
    assert_eq!(after["state_reason"], "No longer needed");
    assert!(after["holder"].is_null());
    assert!(after["started_at"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn start_task_without_space_id_refuses_multiple_spaces() {
    let (server, person, agent) = tasks::setup().await;
    let other = create_space(&server, &person, "Ops").await;
    let other_slug = other["slug"].as_str().unwrap();
    join_agent_in_space(&server, &person, &agent, other_slug, "Research agent").await;
    let error = call_error(&server, &agent, "start_task", json!({"title": "Ambiguous"})).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "space_id");
    let detail = error["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains("Team") && detail.contains(server.space_id()),
        "{detail}"
    );
    assert!(
        detail.contains("Ops") && detail.contains(other["id"].as_str().unwrap()),
        "{detail}"
    );
    assert_eq!(
        list_page(&server, &person, &tasks_path(), &[]).await["items"],
        json!([])
    );
    let other_tasks = format!("{}/tasks", namespace_space_path(other_slug));
    assert_eq!(
        list_page(&server, &person, &other_tasks, &[]).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn review_task_without_reviewer_rotates_outside_lead() {
    let (server, person, agent) = tasks::setup().await;
    tasks::space_member(&server, &person, Method::POST, "admin").await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let bob_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let task = tasks::create(&server, &agent, SPACE, "Default reviewer task").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id": task["task_id"], "state": "done", "result": {"headline": "Ready"}}),
    )
    .await;
    let asked = call(
        &server,
        &agent,
        "review_task",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    assert_eq!(asked["review"], "unreviewed");
    assert_eq!(asked["request"]["waits_on"]["id"], bob_id);
    assert_eq!(asked["request"]["waits_on"]["name"], "bob");
    assert!(asked["say"].as_str().unwrap().contains("bob"));
    server.stop().await;
}
