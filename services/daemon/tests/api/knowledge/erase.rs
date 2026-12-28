use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    by_key, change, create, knowledge_path, mark, read, seed, setup, without_health_fields,
};
use crate::helpers::{
    Server, assert_problem, authorize_for, call, create_space, list_page, login, namespace_path,
    namespace_space_path, request, two_people,
};
use crate::idempotency::send;
use crate::requests::person_requests::helpers as proposals;
use crate::tasks::helpers::{create as create_task, space_member};

#[tokio::test]
async fn erase_knowledge_removes_entry_and_every_served_copy() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Discounts").await;
    let path = by_key(entry["key"].as_str().unwrap());
    mark(&server, &owner, &path, true).await;
    let agent = authorize_for(&server, &owner, "Pricing agent").await;
    let short = entry["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{path}/history"),
        confirmed("Discounts"),
    )
    .await;
    assert_missing(&server, &owner, &path).await;
    assert_eq!(response.status(), StatusCode::OK);
    for suffix in ["", "/rules"] {
        assert_eq!(
            list_page(
                &server,
                &owner,
                &format!("{}{suffix}", knowledge_path()),
                &[]
            )
            .await["items"],
            json!([])
        );
    }
    let search = list_page(
        &server,
        &owner,
        &namespace_path("/search"),
        &[("q", "Discounts")],
    )
    .await;
    assert!(!search.to_string().contains(entry["id"].as_str().unwrap()));
    let start = call(
        &server,
        &agent,
        "get_session_start",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert!(!start.to_string().contains("Discounts"));
    assert_missing(
        &server,
        &owner,
        &format!("/v1/namespaces/team/links/{short}"),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_previews_counts_and_recall_limit_without_changing_entry() {
    let (server, owner) = setup().await;
    let entry = seed(&server, &owner, "Discounts").await;
    let path = by_key(entry["key"].as_str().unwrap());
    let preview = assert_problem(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{path}/history"),
            json!({}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let text = preview["preview"].to_string();
    assert!(
        text.contains("Versions: 1") && text.contains("Proposals: 0"),
        "{text}"
    );
    assert!(text.contains("can't be recalled"), "{text}");
    assert_eq!(
        without_health_fields(read(&server, &owner, &path).await),
        entry
    );
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_refuses_nonowners_and_wrong_name_without_changes() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let entry = seed(&server, &owner, "Discounts").await;
    let path = by_key(entry["key"].as_str().unwrap());
    space_member(&server, &owner, Method::POST, "admin").await;
    let bob = login(&server, "bob").await;
    for role in ["admin", "contributor", "viewer"] {
        space_member(&server, &owner, Method::PATCH, role).await;
        let refused = assert_problem(
            request(
                &server,
                &bob,
                Method::DELETE,
                &format!("{path}/history"),
                confirmed("Discounts"),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_eq!(
            refused["detail"],
            "Only an Owner of Team can erase Knowledge."
        );
        assert_eq!(
            without_health_fields(read(&server, &owner, &path).await),
            entry
        );
    }
    assert_problem(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{path}/history"),
            confirmed("discounts"),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "knowledge.confirm_mismatch",
    )
    .await;
    assert_eq!(
        without_health_fields(read(&server, &owner, &path).await),
        entry
    );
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
async fn erase_knowledge_replays_when_history_route_becomes_entry_path() {
    let (server, owner) = setup().await;
    seed(&server, &owner, "Guide").await;
    let path = by_key("Guide/history");
    let key = Uuid::now_v7().to_string();
    let body = confirmed("Guide");
    let first = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let replacement = seed(&server, &owner, "Guide/history").await;
    let replay = send(&server, &owner, (Method::DELETE, &path, &key), body).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(read(&server, &owner, &path).await["id"], replacement["id"]);
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_follows_old_path_and_replays_without_erasing_replacement() {
    let (server, owner) = setup().await;
    let old = by_key("old-note");
    seed(&server, &owner, "old-note").await;
    let moved = change(&server, &owner, &old, json!({"path":"new-note"})).await;
    let path = format!("{old}/history");
    let preview = assert_problem(
        request(&server, &owner, Method::DELETE, &path, json!({})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(preview["preview"].to_string().contains("Versions: 2"));
    assert_eq!(read(&server, &owner, &old).await["id"], moved["id"]);
    let key = Uuid::now_v7().to_string();
    let body = confirmed(moved["name"].as_str().unwrap());
    let erased = send(&server, &owner, (Method::DELETE, &path, &key), body.clone()).await;
    assert_eq!(
        erased.status(),
        StatusCode::OK,
        "{}",
        erased.text().await.unwrap()
    );
    assert_missing(&server, &owner, &by_key(moved["key"].as_str().unwrap())).await;
    let replacement = seed(&server, &owner, "old-note").await;
    let replay = send(&server, &owner, (Method::DELETE, &path, &key), body).await;
    assert_eq!(replay.status(), StatusCode::OK);
    assert_eq!(read(&server, &owner, &old).await["id"], replacement["id"]);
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
    let after = proposals::read(&server, &owner, pending["id"].as_str().unwrap()).await;
    assert_eq!(after["status"], "withdrawn");
    assert_eq!(after["cause"], "knowledge_erased");
    assert_eq!(after["proposals"], json!([]));
    assert!(after["words"]["erased_at"].is_string(), "{after}");
    assert!(!after.to_string().contains("Confidential"));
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
    let text = outline["text"].as_str().unwrap();
    for erased in [
        "Confidential original",
        "Confidential draft",
        "Confidential reason",
    ] {
        assert!(!text.contains(erased), "{outline}");
    }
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

#[tokio::test]
async fn erase_knowledge_clears_duplicate_and_relay_references_before_rows() {
    let (server, owner, relay, proposer, task) = proposals::setup_team().await;
    let entry = seed(&server, &owner, "Discounts").await;
    let pending = proposals::submit(&server, &proposer, proposals::with_task(json!({"action":"change","target_key":entry["key"],"version":1,"content":"Private revision","rationale":"Correct the pricing"}), &task)).await;
    call(&server, &relay, "decline_knowledge", json!({"space_id":server.space_id(),"proposal_id":pending["proposals"][0]["id"],"hash":pending["proposals"][0]["hash"],"quote":"Please decline this change."})).await;
    let mut other = proposals::creation("Other discounts");
    other["rationale"] = json!("Avoid duplicate guidance");
    let duplicate = proposals::submit(&server, &proposer, other).await;
    let declined = format!(
        "{}/decline",
        proposals::proposal_path(&server, duplicate["proposals"][0]["id"].as_str().unwrap()).await
    );
    let response = request(&server, &owner, Method::POST, &declined, json!({"hash":duplicate["proposals"][0]["hash"],"reason":"duplicate","duplicate_of":entry["key"]})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let path = by_key(entry["key"].as_str().unwrap());
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{path}/history"),
        confirmed("Discounts"),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let kept = proposals::read(&server, &owner, duplicate["id"].as_str().unwrap()).await;
    assert_eq!(kept["proposals"][0]["status"], "rejected");
    assert!(kept["proposals"][0]["decline_duplicate_of"].is_null());
    assert_missing(&server, &owner, &path).await;
    server.stop().await;
}

async fn assert_missing(server: &Server, owner: &Value, path: &str) {
    assert_problem(
        request(server, owner, Method::GET, path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}
