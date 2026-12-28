use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    Server, assert_problem, call, create_space, list_page, login, namespace_space_path, request,
};
use crate::space_members::helpers::set_goal;

use super::helpers::{SPACE, create, read, setup, space_member, tasks_path};

async fn patch_goal(
    server: &Server,
    tokens: &Value,
    space: &str,
    task: &str,
    goal: &str,
) -> reqwest::Response {
    let path = format!("{}/tasks/{task}", namespace_space_path(space));
    request(
        server,
        tokens,
        Method::PATCH,
        &path,
        json!({ "goal": goal }),
    )
    .await
}

#[tokio::test]
async fn holder_files_and_unfiles_working_task_over_mcp() {
    let (server, person, agent) = setup().await;
    let goal = set_goal(&server, &person, "Launch docs").await;
    let task = create(&server, &agent, SPACE, "Draft guide").await;
    let task_id = task["task_id"].as_str().unwrap();
    let goal_id = goal["id"].as_str().unwrap();

    let filed = call(
        &server,
        &agent,
        "change_task",
        json!({ "task_id": task_id, "goal_id": goal_id }),
    )
    .await;
    assert_eq!(filed["goal"]["id"], goal_id);
    assert_eq!(filed["goal"]["key"], goal["key"]);

    let fetched = read(&server, &person, task["key"].as_str().unwrap()).await;
    assert_eq!(fetched["goal"]["id"], goal_id);

    let list_url = format!("{}?goal={goal_id}", tasks_path());
    let listed = list_page(&server, &person, &list_url, &[]).await;
    assert_eq!(listed["items"][0]["task_id"], task_id);

    let goal_path = format!("{}/goals/{goal_id}", namespace_space_path(SPACE));
    let read_goal: Value = request(&server, &person, Method::GET, &goal_path, json!(null))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(read_goal["work"]["counts"]["working"], 1);

    let unfiled = call(
        &server,
        &agent,
        "change_task",
        json!({ "task_id": task_id, "goal_id": "unfiled" }),
    )
    .await;
    assert_eq!(unfiled["goal"], Value::Null);
    server.stop().await;
}

#[tokio::test]
async fn task_person_moves_done_task_on_web_api() {
    let (server, person, agent) = setup().await;
    let first = set_goal(&server, &person, "First goal").await;
    let second = set_goal(&server, &person, "Second goal").await;
    let created = request(
        &server,
        &agent,
        Method::POST,
        &tasks_path(),
        json!({ "title": "Close sprint", "goal": first["key"] }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let task: Value = created.json().await.unwrap();
    let task_id = task["task_id"].as_str().unwrap();

    let finished = request(
        &server,
        &agent,
        Method::POST,
        &format!("{}/{task_id}/finish", tasks_path()),
        json!({ "state": "done", "result": { "headline": "Wrapped" } }),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);

    let moved = patch_goal(
        &server,
        &person,
        SPACE,
        task_id,
        second["key"].as_str().unwrap(),
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    let body: Value = moved.json().await.unwrap();
    assert_eq!(body["goal"]["id"], second["id"]);
    server.stop().await;
}

#[tokio::test]
async fn unrelated_contributor_cannot_file_task() {
    let (server, owner, agent) = setup().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let goal = set_goal(&server, &owner, "Launch docs").await;
    let task = create(&server, &agent, SPACE, "Draft guide").await;
    let task_id = task["task_id"].as_str().unwrap();

    assert_problem(
        patch_goal(&server, &bob, SPACE, task_id, goal["key"].as_str().unwrap()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        read(&server, &owner, task["key"].as_str().unwrap()).await["goal"],
        Value::Null
    );
    server.stop().await;
}

#[tokio::test]
async fn other_space_goal_is_refused_as_invalid() {
    let (server, person, agent) = setup().await;
    create_space(&server, &person, "Other").await;
    let other_goal_resp = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/goals", namespace_space_path("other")),
        json!({
            "title": "Other goal",
            "outcome": "Ships elsewhere",
            "checks": [{ "wording": "Done" }],
            "due": "2099-12-31"
        }),
    )
    .await;
    assert_eq!(other_goal_resp.status(), StatusCode::CREATED);
    let other_goal: Value = other_goal_resp.json().await.unwrap();
    let task = create(&server, &agent, SPACE, "Draft guide").await;

    let problem = assert_problem(
        patch_goal(
            &server,
            &person,
            SPACE,
            task["task_id"].as_str().unwrap(),
            other_goal["id"].as_str().unwrap(),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "goal");
    assert_eq!(
        read(&server, &person, task["key"].as_str().unwrap()).await["goal"],
        Value::Null
    );
    server.stop().await;
}
