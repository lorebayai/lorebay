use chrono::Utc;
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Server, assert_problem, create_space, list_page, login, namespace_space_path, request,
};
use crate::idempotency::{replay, send};

use super::helpers::{add, set_goal, setup_private, setup_with_space};
use super::person_id;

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

    assert_departed_probes(&server, &bob, &path).await;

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

async fn assert_departed_probes(server: &Server, bob: &Value, path: &str) {
    for target in ["alice", "unknown"] {
        let key = Uuid::now_v7().to_string();
        let probe = send(
            server,
            bob,
            (Method::POST, path, key.as_str()),
            json!({"confirm":true,"requests":target}),
        )
        .await;
        assert_problem(probe, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

#[tokio::test]
async fn departed_leave_replays_goal_key_and_removed_recipient_id() {
    let (server, owner, space) = setup_with_space().await;
    let space_id = space["id"].as_str().unwrap();
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "contributor").await;
    let bob = login(&server, "bob").await;
    let goal = set_goal(&server, &bob, "Release plan").await;
    let goal_id = goal["id"].as_str().unwrap();
    let goal_key = goal["key"].as_str().unwrap();
    let carol_id = person_id(&server, &owner, "carol").await;
    let carol_id = carol_id.as_str().unwrap();
    let path = format!("{}/leave", namespace_space_path(space_id));
    let key = Uuid::now_v7().to_string();
    let first = send(
        &server,
        &bob,
        (Method::POST, &path, key.as_str()),
        json!({"confirm":true,"goals":{goal_key:"carol"},"requests":"carol"}),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);
    let dedup = send(
        &server,
        &bob,
        (Method::POST, &path, key.as_str()),
        json!({"confirm":true,"goals":{goal_key:"carol",goal_id:"carol"},"requests":carol_id}),
    )
    .await;
    assert_eq!(dedup.status(), StatusCode::OK);
    let database = server.directory.open_database().await;
    let carol_uuid = Uuid::parse_str(carol_id).unwrap();
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("removed_at"), Utc::now().fixed_offset())
                .and_where(Expr::col(Alias::new("id")).eq(carol_uuid))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    let after_removal = send(
        &server,
        &bob,
        (Method::POST, &path, key.as_str()),
        json!({"confirm":true,"goals":{goal_id:carol_id},"requests":carol_id}),
    )
    .await;
    assert_eq!(after_removal.status(), StatusCode::OK);
    server.stop().await;
}
