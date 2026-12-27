use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::{authorize_only, find_agent_item, finish_task_state, person_id_by_username, task_ref};
use crate::helpers::{
    Server, agents_path, create_space, join_agent_in_space, list_page, namespace_space_path,
    request, two_people,
};
use crate::tasks::helpers as tasks;

const WORKER: &str = "Alice's worker";

/// Alice's agent in her Team space.
async fn worker_in_team() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let alice = server.tokens().await;
    let team = create_space(&server, &alice, "Team").await;
    let worker = authorize_only(&server, &alice, WORKER).await;
    join_agent_in_space(&server, &alice, &worker, "team", WORKER).await;
    (server, alice, team, worker)
}

async fn worker_row(server: &Server, reader: &Value, query: &[(&str, &str)]) -> Value {
    let page = list_page(server, reader, &agents_path(), query).await;
    find_agent_item(&page, WORKER).clone()
}

#[tokio::test]
async fn waiting_agent_names_its_longest_waiting_task() {
    let (server, alice, team, worker) = worker_in_team().await;
    let bob = person_id_by_username(&server, &alice, "bob").await;
    let members = format!("{}/members", namespace_space_path("team"));
    let added = request(
        &server,
        &alice,
        Method::POST,
        &members,
        json!({"person": bob, "role": "contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let oldest = tasks::create(&server, &worker, "team", "Review the ledger").await;
    let path = format!("{}/requests/ask", namespace_space_path("team"));
    let mut task = oldest.clone();
    for title in ["Review the report", "Prepare the handoff"] {
        let body = json!({"task_id": task["task_id"], "wait": true, "to": bob, "question": "Ready for review?"});
        let asked = request(&server, &worker, Method::POST, &path, body).await;
        assert_eq!(asked.status(), StatusCode::CREATED);
        task = tasks::create(&server, &worker, "team", title).await;
    }

    let row = worker_row(&server, &alice, &[]).await;
    assert_eq!(row["status"], "waiting_on");
    assert_eq!(row["waiting_on"], bob);
    assert_eq!(row["current_task"], task_ref(&team, &oldest));
    server.stop().await;
}

#[tokio::test]
async fn waiting_on_you_names_the_request_task() {
    let (server, alice, team, worker) = worker_in_team().await;
    let task = tasks::create(&server, &worker, "team", "Review the ledger").await;
    let reader = person_id_by_username(&server, &alice, "alice").await;
    let path = format!("{}/requests/ask", namespace_space_path("team"));
    let body = json!({"task_id": task["task_id"], "wait": true, "to": reader, "question": "Ready for review?"});
    let asked = request(&server, &worker, Method::POST, &path, body).await;
    assert_eq!(asked.status(), StatusCode::CREATED);
    tasks::create(&server, &worker, "team", "Prepare the handoff").await;

    let row = worker_row(&server, &alice, &[]).await;
    assert_eq!(row["status"], "waiting_on_you");
    assert_eq!(row["current_task"], task_ref(&team, &task));
    server.stop().await;
}

#[tokio::test]
async fn failed_agent_clears_when_its_sponsor_opens_the_task() {
    let (server, alice, _, worker) = worker_in_team().await;
    let task = tasks::create(&server, &worker, "team", "Build index").await;
    let failed = ("failed", Some("boom"));
    finish_task_state(&server, &worker, "team", &task, failed).await;
    assert_eq!(worker_row(&server, &alice, &[]).await["status"], "failed");

    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{id}", namespace_space_path("team"));
    list_page(&server, &alice, &path, &[]).await;

    assert_eq!(worker_row(&server, &alice, &[]).await["status"], "idle");
    server.stop().await;
}

#[tokio::test]
async fn blocked_agent_answers_with_its_blocking_task() {
    let (server, alice, team, worker) = worker_in_team().await;
    let holder = authorize_only(&server, &alice, "Bookkeeper").await;
    join_agent_in_space(&server, &alice, &holder, "team", "Bookkeeper").await;
    let blocker = tasks::create(&server, &holder, "team", "Reconcile ledger").await;
    let parent = tasks::create(&server, &holder, "team", "Close quarter").await;
    let tasks_path = format!("{}/tasks", namespace_space_path("team"));
    let body = json!({"title": "Send report", "parent": parent["task_id"], "blocked_by": [blocker["key"]]});
    let planned = request(&server, &holder, Method::POST, &tasks_path, body).await;
    assert_eq!(planned.status(), StatusCode::CREATED);
    let planned: Value = planned.json().await.unwrap();
    let claim_path = format!(
        "{tasks_path}/{}/claim",
        planned["task_id"].as_str().unwrap()
    );
    let claimed = request(&server, &worker, Method::POST, &claim_path, json!({})).await;
    assert_eq!(claimed.status(), StatusCode::OK);

    let row = worker_row(&server, &alice, &[("status", "blocked")]).await;

    assert_eq!(row["status"], "blocked");
    assert_eq!(row["status_task"], task_ref(&team, &blocker));
    server.stop().await;
}
