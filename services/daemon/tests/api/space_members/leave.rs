use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    assert_problem, authorize_for, create_space, join_agent_in_space, list_page, login,
    namespace_space_path, request,
};
use crate::idempotency::{replay, send};

use super::helpers::{add, setup_private, setup_with_space};

#[tokio::test]
async fn private_space_leave_with_reused_key_returns_not_found() {
    let (server, owner) = setup_private().await;
    let other = create_space(&server, &owner, "Open").await;
    let other_id = other["id"].as_str().unwrap();
    let bob = login(&server, "bob").await;
    let add_path = format!("{}/members", namespace_space_path(other_id));
    let added = request(
        &server,
        &owner,
        Method::POST,
        &add_path,
        json!({"person":"bob","role":"contributor"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let (_, reused_key) = replay(
        &server,
        &bob,
        (
            Method::POST,
            &format!("{}/leave", namespace_space_path(other_id)),
        ),
        (json!({"confirm":true}), None),
        StatusCode::OK,
    )
    .await;
    let probe = send(
        &server,
        &bob,
        (
            Method::POST,
            &format!("{}/leave", namespace_space_path("team")),
            &reused_key,
        ),
        json!({"confirm":false}),
    )
    .await;
    assert_problem(probe, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn leave_route_previews_confirms_replays_and_hides_missing_space() {
    let (server, owner, space) = setup_with_space().await;
    let space_id = space["id"].as_str().unwrap();
    add(&server, &owner, "bob", "contributor").await;
    let bob = login(&server, "bob").await;

    let path = format!("{}/leave", namespace_space_path(space_id));
    let preview = assert_problem(
        request(&server, &bob, Method::POST, &path, json!({"confirm":false})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(preview["preview"][0], "You lose access to Team now.");

    let (done, _) = replay(
        &server,
        &bob,
        (Method::POST, &path),
        (json!({"confirm":true}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(done, json!({"outcome":"done"}));

    let missing = request(
        &server,
        &bob,
        Method::GET,
        &format!("{}/members", namespace_space_path("team")),
        Value::Null,
    )
    .await;
    assert_problem(missing, StatusCode::NOT_FOUND, "not_found.generic").await;

    let last = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/leave", namespace_space_path("team")),
        json!({"confirm":true}),
    )
    .await;
    assert_problem(last, StatusCode::CONFLICT, "space.last_owner").await;

    let foreign = request(
        &server,
        &bob,
        Method::POST,
        "/v1/namespaces/other-org/spaces/team/leave",
        json!({"confirm":true}),
    )
    .await;
    assert_problem(foreign, StatusCode::NOT_FOUND, "not_found.generic").await;

    let _ = list_page(&server, &owner, &namespace_space_path("team"), &[]).await;
    server.stop().await;
}

#[tokio::test]
async fn leave_preview_counts_withdrawn_offer() {
    let (server, owner, space) = setup_with_space().await;
    let space_id = space["id"].as_str().unwrap();
    let bob_resp =
        super::helpers::mutation(&server, &owner, Method::POST, "bob", "contributor").await;
    let bob_id = bob_resp.json::<Value>().await.unwrap()["person_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (bob, agent) = (
        login(&server, "bob").await,
        authorize_for(&server, &owner, "Owner agent").await,
    );
    join_agent_in_space(&server, &owner, &agent, "team", "Owner agent").await;
    let tasks = format!("{}/tasks", namespace_space_path("team"));
    let body = json!({"title": "Hand over"});
    let task: Value = request(&server, &agent, Method::POST, &tasks, body)
        .await
        .json()
        .await
        .unwrap();
    let offer_url = format!("{tasks}/{}/offer", task["task_id"].as_str().unwrap());
    let _ = request(
        &server,
        &agent,
        Method::POST,
        &offer_url,
        json!({"to": bob_id}),
    )
    .await;
    let path = format!("{}/leave", namespace_space_path(space_id));
    let preview = assert_problem(
        request(&server, &bob, Method::POST, &path, json!({"confirm":false})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let items = preview["preview"].as_array().unwrap();
    assert!(
        items.contains(&json!({"kind": "withdrawn_requests", "count": 1})),
        "{items:?}"
    );
    server.stop().await;
}
