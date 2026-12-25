use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{authorize_only, find_agent_item, finish_task_state};
use crate::helpers::{
    Server, agents_path, create_space, grant_org_admin, join_agent_in_space, list_page, login,
    namespace_space_path, request, two_people,
};
use crate::spaces::create_with_visibility;
use crate::tasks::helpers as tasks;

const WORKER: &str = "Bob's worker";

/// Bob's agent in the Team space of Alice, who administers the organization.
async fn bob_worker_in_team() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    grant_org_admin(&server, &alice, "alice").await;
    create_space(&server, &alice, "Team").await;
    let added = request(
        &server,
        &alice,
        Method::POST,
        &format!("{}/members", namespace_space_path("team")),
        json!({"person": "bob", "role": "contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let worker = authorize_only(&server, &bob, WORKER).await;
    join_agent_in_space(&server, &bob, &worker, "team", WORKER).await;
    (server, alice, bob, worker)
}

/// Bob's agent holds a task that another agent's open task blocks, in Bob's Private space.
async fn blocked_worker() -> (Server, Value, Value, Value, Value) {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    grant_org_admin(&server, &alice, "alice").await;
    create_with_visibility(&server, &bob, "Bob Private", "private").await;
    let worker = authorize_only(&server, &bob, WORKER).await;
    let holder = authorize_only(&server, &bob, "Bob's bookkeeper").await;
    join_agent_in_space(&server, &bob, &worker, "bob-private", WORKER).await;
    join_agent_in_space(&server, &bob, &holder, "bob-private", "Bob's bookkeeper").await;
    let blocker = tasks::create(&server, &holder, "bob-private", "Reconcile ledger").await;
    let parent = tasks::create(&server, &holder, "bob-private", "Close quarter").await;
    let planned = request(
        &server,
        &holder,
        Method::POST,
        &format!("{}/tasks", namespace_space_path("bob-private")),
        json!({"title": "Send report", "parent": parent["task_id"], "blocked_by": [blocker["key"]]}),
    )
    .await;
    assert_eq!(planned.status(), StatusCode::CREATED);
    let planned: Value = planned.json().await.unwrap();
    let id = planned["task_id"].as_str().unwrap();
    let claimed = request(
        &server,
        &worker,
        Method::POST,
        &format!("{}/tasks/{id}/claim", namespace_space_path("bob-private")),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status(), StatusCode::OK);
    (server, bob, worker, holder, blocker)
}

async fn worker_row(server: &Server, reader: &Value, query: &[(&str, &str)]) -> Value {
    let page = list_page(server, reader, &agents_path(), query).await;
    find_agent_item(&page, WORKER).clone()
}

async fn fail_new_task(server: &Server, agent: &Value, title: &str) -> Value {
    let task = tasks::create(server, agent, "team", title).await;
    finish_task_state(server, agent, "team", &task, ("failed", Some("boom"))).await;
    task
}

#[tokio::test]
async fn failed_agent_clears_when_its_sponsor_opens_the_task() {
    let (server, alice, bob, worker) = bob_worker_in_team().await;
    let task = fail_new_task(&server, &worker, "Build index").await;
    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{id}", namespace_space_path("team"));

    for reader in [&worker, &alice] {
        list_page(&server, reader, &path, &[]).await;
    }
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "failed");
    let registry = worker_row(&server, &alice, &[("all", "true")]).await;
    assert_eq!(registry["status"], "idle");

    list_page(&server, &bob, &path, &[]).await;
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "idle");

    fail_new_task(&server, &worker, "Build index again").await;
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "failed");
    tasks::create(&server, &worker, "team", "Third try").await;
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "working");
    server.stop().await;
}

#[tokio::test]
async fn blocked_agent_names_the_blocking_task_to_its_readers() {
    let (server, bob, _, holder, blocker) = blocked_worker().await;
    let alice = server.tokens().await;

    let row = worker_row(&server, &bob, &[]).await;
    assert_eq!(row["status"], "blocked");
    assert_eq!(row["status_task"]["task_id"], blocker["task_id"]);
    assert_eq!(row["status_task"]["key"], blocker["key"]);

    let query = [("all", "true"), ("status", "blocked")];
    let hidden = worker_row(&server, &alice, &query).await;
    assert_eq!(hidden["status"], "blocked");
    assert!(hidden.get("status_task").is_none());
    for secret in [&blocker["task_id"], &blocker["key"], &blocker["title"]] {
        assert!(!hidden.to_string().contains(secret.as_str().unwrap()));
    }

    let failed = ("failed", Some("boom"));
    finish_task_state(&server, &holder, "bob-private", &blocker, failed).await;
    let row = worker_row(&server, &bob, &[]).await;
    assert_eq!(row["status"], "blocked");
    assert_eq!(row["status_task"]["key"], blocker["key"]);
    server.stop().await;
}

#[tokio::test]
async fn blocked_agent_reads_working_when_it_holds_unblocked_task_or_blocker_is_done() {
    let (server, bob, worker, holder, blocker) = blocked_worker().await;

    let free = tasks::create(&server, &worker, "bob-private", "Tidy notes").await;
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "working");
    finish_task_state(&server, &worker, "bob-private", &free, ("done", None)).await;
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "blocked");

    finish_task_state(&server, &holder, "bob-private", &blocker, ("done", None)).await;
    let row = worker_row(&server, &bob, &[]).await;
    assert_eq!(row["status"], "working");
    assert!(row.get("status_task").is_none());
    server.stop().await;
}

#[tokio::test]
async fn failed_agent_reads_idle_while_its_space_stores_no_opening() {
    let (server, alice, bob, worker) = bob_worker_in_team().await;
    fail_new_task(&server, &worker, "Build index").await;
    let space = list_page(&server, &alice, &namespace_space_path("team"), &[]).await;
    let tenant = space["namespace"]["id"].as_str().unwrap();
    let id = Some(Uuid::parse_str(space["id"].as_str().unwrap()).unwrap());
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "failed");

    let hold = Some(("review_required", "Space under review."));
    server.set_test_space_hold(tenant, id, hold).await.unwrap();
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "idle");
    server.set_test_space_hold(tenant, id, None).await.unwrap();
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "failed");

    let archived = request(
        &server,
        &alice,
        Method::POST,
        &format!("{}/archive", namespace_space_path("team")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(archived.status(), StatusCode::OK);
    assert_eq!(worker_row(&server, &bob, &[]).await["status"], "idle");
    server.stop().await;
}
