use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::helpers::{SPACE, create, plan, read, setup};
use crate::helpers::{call, namespace_space_path, request};

#[tokio::test]
async fn authored_task_reason_has_no_catalog_code_or_values() {
    let (server, person, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Close the books").await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"failed","reason":"Waiting for the partner"}),
    )
    .await;
    assert_eq!(finished["state_reason"], "Waiting for the partner");
    for field in ["state_reason_code", "state_reason_values"] {
        assert_eq!(finished.get(field), Some(&Value::Null));
    }
    let task = read(&server, &person, task["key"].as_str().unwrap()).await;
    assert_eq!(task["failure"]["reason_code"], Value::Null);
    assert_eq!(task["failure"]["reason_values"], Value::Null);
    server.stop().await;
}

#[tokio::test]
async fn goal_drop_cancels_planned_task_with_goal_reason_values() {
    let (server, person, agent) = setup().await;
    let path = format!("{}/goals", namespace_space_path(SPACE));
    let response = request(&server, &person, Method::POST, &path,
        json!({"title":"Close the books","outcome":"The team can use the accounts","checks":[{"wording":"The accounts are ready"}],"due":"2099-12-31"})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let goal: Value = response.json().await.unwrap();
    let parent = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Prepare accounts","goal_id":goal["id"]}),
    )
    .await;
    let child = plan(&server, &agent, &parent, "Check the accounts").await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &format!("{path}/G-1/drop"),
        json!({"reason":"Partner pulled out","confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let task = read(&server, &person, child["key"].as_str().unwrap()).await;
    assert_eq!(task["state_reason"], "not needed: G-1 was dropped by alice");
    assert_eq!(task["state_reason_code"], "work_end.goal_dropped");
    assert_eq!(
        task["state_reason_values"],
        json!({"goal":"G-1","name":"alice"})
    );
    server.stop().await;
}
