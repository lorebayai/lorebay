use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{assert_problem, create_space, login, namespace_space_path, request};
use crate::idempotency::{replay, send};

use super::helpers::setup_private;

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
    let leave_path = format!("{}/leave", namespace_space_path(other_id));
    let preview = request(
        &server,
        &bob,
        Method::POST,
        &leave_path,
        json!({"confirm":false}),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let confirmation = preview.json::<Value>().await.unwrap()["confirmation"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, reused_key) = replay(
        &server,
        &bob,
        (Method::POST, &leave_path),
        (json!({"confirm":true, "confirmation":confirmation}), None),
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
