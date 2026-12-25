use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{assert_problem, list_page, login, namespace_space_path, request};
use crate::idempotency::replay;

use super::helpers::{add, setup_with_space};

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
