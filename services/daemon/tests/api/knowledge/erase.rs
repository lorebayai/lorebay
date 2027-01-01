use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{by_key, create, knowledge_path, read, seed, setup};
use crate::helpers::{
    Server, assert_problem, authorize_for, call, create_space, login, namespace_space_path,
    preview_confirmation, request, two_people,
};
use crate::idempotency::send;
use crate::requests::person_requests::helpers as proposals;
use crate::tasks::helpers::{create as create_task, space_member};

#[tokio::test]
async fn erase_knowledge_replays_by_id_key_and_path_without_erasing_replacement() {
    let (server, owner) = setup().await;
    for selector in ["id", "key", "path"] {
        let name = format!("Guide/{selector}");
        let entry = seed(&server, &owner, &name).await;
        let path = format!("{}/history", by_key(entry[selector].as_str().unwrap()));
        let key = Uuid::now_v7().to_string();
        let body = confirmed_at(&server, &owner, &path, entry["name"].as_str().unwrap()).await;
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
            confirmed("Other name", body["confirmation"].as_str().unwrap()),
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
    let body = confirmed_at(&server, &owner, &path, "Discounts").await;
    let first = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let replay = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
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
    let refused = send(&server, &owner, (Method::DELETE, &path, &key), body).await;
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
    let erase_path = format!("{}/history", by_key(entry["key"].as_str().unwrap()));
    let body = confirmed_at(&server, &owner, &erase_path, "Discounts").await;
    let response = request(&server, &owner, Method::DELETE, &erase_path, body).await;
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
    let erase_path = format!("{}/history", by_key(child["key"].as_str().unwrap()));
    let body = confirmed_at(
        &server,
        &owner,
        &erase_path,
        child["name"].as_str().unwrap(),
    )
    .await;
    let erased = request(&server, &owner, Method::DELETE, &erase_path, body).await;
    assert_eq!(
        erased.status(),
        StatusCode::OK,
        "{}",
        erased.text().await.unwrap()
    );
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_removes_entry_after_batch_approval() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Discounts").await;
    let agent = authorize_for(&server, &owner, "Pricing agent").await;
    let pending = proposals::submit(
        &server,
        &agent,
        json!({"action": "change", "target_key": entry["key"], "version": 1, "content": "Updated", "rationale": "Update"}),
    )
    .await;
    proposals::read(&server, &owner, pending["key"].as_str().unwrap()).await;
    let proposal_id = pending["proposals"][0]["id"].as_str().unwrap();
    let approve = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/proposals/{proposal_id}/approve", knowledge_path()),
        json!({"all": true}),
    )
    .await;
    assert_eq!(approve.status(), StatusCode::OK);

    let path = by_key(entry["key"].as_str().unwrap());
    let erase_path = format!("{path}/history");
    let body = confirmed_at(&server, &owner, &erase_path, "Discounts").await;
    let erased = request(&server, &owner, Method::DELETE, &erase_path, body).await;
    assert_eq!(
        erased.status(),
        StatusCode::OK,
        "{}",
        erased.text().await.unwrap()
    );
    assert_problem(
        request(&server, &owner, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

fn confirmed(name: &str, confirmation: &str) -> Value {
    json!({"confirm":true,"name":name,"confirmation":confirmation})
}

async fn confirmed_at(server: &Server, owner: &Value, path: &str, name: &str) -> Value {
    let confirmation = preview_confirmation(server, owner, Method::DELETE, path, json!({})).await;
    confirmed(name, &confirmation)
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
    let body = confirmed_at(
        &server,
        &owner,
        &path,
        child["proposed_title"].as_str().unwrap(),
    )
    .await;
    let response = request(&server, &owner, Method::DELETE, &path, body).await;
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
