use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{by_key, create, knowledge_path, read, seed, setup};
use crate::helpers::{
    Server, assert_problem, authorize_for, call, create_space, login, namespace_space_path,
    request, two_people,
};
use crate::idempotency::send;
use crate::requests::person_requests::helpers as proposals;
use crate::tasks::helpers::{create as create_task, space_member};

#[tokio::test]
async fn erase_knowledge_route_removes_entry_and_short_link() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Discounts").await;
    let path = by_key(entry["key"].as_str().unwrap());
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{path}/history"),
        confirmed("Discounts"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_missing(&server, &owner, &path).await;
    let short = entry["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    assert_missing(
        &server,
        &owner,
        &format!("/v1/namespaces/team/links/{short}"),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_replays_by_id_key_and_path_without_erasing_replacement() {
    let (server, owner) = setup().await;
    for selector in ["id", "key", "path"] {
        let name = format!("Guide/{selector}");
        let entry = seed(&server, &owner, &name).await;
        let path = format!("{}/history", by_key(entry[selector].as_str().unwrap()));
        let key = Uuid::now_v7().to_string();
        let body = confirmed(entry["name"].as_str().unwrap());
        let first = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
        assert_eq!(first.status(), StatusCode::OK);
        let replacement = seed(&server, &owner, &name).await;
        let replay = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
        assert_eq!(
            replay.status(),
            StatusCode::OK,
            "{selector}: {}",
            replay.text().await.unwrap()
        );
        assert_eq!(
            read(
                &server,
                &owner,
                &by_key(replacement["key"].as_str().unwrap())
            )
            .await["id"],
            replacement["id"],
        );
        let changed = send(
            &server,
            &owner,
            (Method::DELETE, &path, &key),
            confirmed("Other name"),
        )
        .await;
        assert_problem(
            changed,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_repeat_rechecks_owner_after_demotion() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let entry = seed(&server, &owner, "Discounts").await;
    let path = format!("{}/history", by_key(entry["key"].as_str().unwrap()));
    space_member(&server, &owner, Method::POST, "owner").await;
    let bob = login(&server, "bob").await;
    let key = Uuid::now_v7().to_string();
    let first = send(
        &server,
        &owner,
        (Method::DELETE, &path, &key),
        confirmed("Discounts"),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let replay = send(
        &server,
        &owner,
        (Method::DELETE, &path, &key),
        confirmed("Discounts"),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::OK);
    let alice = format!("{}/members/alice", namespace_space_path("team"));
    assert_eq!(
        request(
            &server,
            &bob,
            Method::PATCH,
            &alice,
            json!({"role":"admin"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let refused = send(
        &server,
        &owner,
        (Method::DELETE, &path, &key),
        confirmed("Discounts"),
    )
    .await;
    assert_problem(refused, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_withdraws_open_proposal_and_keeps_erased_request() {
    let (server, owner) = setup().await;
    let entry = create(
        &server,
        &owner,
        "Discounts",
        "Pricing",
        "Confidential original",
    )
    .await;
    let agent = authorize_for(&server, &owner, "Pricing agent").await;
    let task = create_task(&server, &agent, "team", "Review discounts").await;
    let pending = proposals::submit(&server, &agent, proposals::with_task(json!({"action":"change","target_key":entry["key"],"version":1,"content":"Confidential draft","rationale":"Confidential reason"}), &task)).await;
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{}/history", by_key(entry["key"].as_str().unwrap())),
        confirmed("Discounts"),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let mcp = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":pending["id"]}),
    )
    .await;
    assert!(mcp["say"].as_str().unwrap().starts_with("Erased · "));
    let outline = call(
        &server,
        &agent,
        "get_task_outline",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert!(
        !outline["text"].as_str().unwrap().contains("Confidential"),
        "{outline}"
    );
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_disambiguates_entry_named_history_from_erasure() {
    let (server, owner) = setup().await;
    let child = seed(&server, &owner, "Guide/history").await;
    let path = format!("{}/Guide/history?version=1", knowledge_path());
    assert_eq!(
        request(&server, &owner, Method::DELETE, &path, Value::Null)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        read(&server, &owner, &by_key(child["key"].as_str().unwrap())).await["state"],
        "removed"
    );
    let erased = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{}/history", by_key(child["key"].as_str().unwrap())),
        confirmed(child["name"].as_str().unwrap()),
    )
    .await;
    assert_eq!(
        erased.status(),
        StatusCode::OK,
        "{}",
        erased.text().await.unwrap()
    );
    server.stop().await;
}

fn confirmed(name: &str) -> Value {
    json!({"confirm":true,"name":name})
}

async fn assert_missing(server: &Server, owner: &Value, path: &str) {
    assert_problem(
        request(server, owner, Method::GET, path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn erase_knowledge_version_route_returns_previous_version() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Guide").await;
    let path = by_key(entry["key"].as_str().unwrap());
    super::helpers::change(&server, &owner, &path, json!({"content":"Revised"})).await;
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{path}/versions/2"),
        confirmed("Guide"),
    )
    .await;
    let after = read(&server, &owner, &path).await;
    assert_eq!(after["version"], 1);
    assert_eq!(response.status(), StatusCode::OK);
    let history = read(&server, &owner, &format!("{path}/history")).await;
    assert!(history["items"][0]["erased"]["by"]["name"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn erase_proposal_route_keeps_decision_and_returns_erasure() {
    let (server, owner) = setup().await;
    let pending = proposals::submit(&server, &owner, proposals::creation("Private draft")).await;
    let request_id = pending["id"].as_str().unwrap();
    proposals::reject(&server, &owner, request_id).await;
    let child = &pending["proposals"][0];
    let path = format!(
        "{}/knowledge/proposals/{}/text",
        namespace_space_path("team"),
        child["id"].as_str().unwrap()
    );
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &path,
        confirmed(child["proposed_title"].as_str().unwrap()),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let read = proposals::read(&server, &owner, request_id).await;
    assert_eq!(read["proposals"][0]["status"], "rejected");
    assert!(read["proposals"][0]["erased"]["at"].is_string());
    let agent = authorize_for(&server, &owner, "Quill").await;
    let mcp = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":request_id}),
    )
    .await;
    assert!(mcp["say"].as_str().unwrap().contains("Change erased by"));
    server.stop().await;
}
