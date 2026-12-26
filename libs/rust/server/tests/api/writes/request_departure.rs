use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::{closable_server, close_server, expect_json, signed_in_builder};
use crate::helpers::{Fixture, sign_in_config, users_file_builder, write_users_file};

#[tokio::test]
async fn users_file_departure_promotes_admins_and_passes_requests_before_next_read() {
    let mut fixture = Fixture::new().await;
    let (router, database) = closable_server(signed_in_builder(&mut fixture)).await;
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let (base, request) = pending_departure_request(&router, &alice, &bob).await;
    close_server(router, database).await;
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["bob", "carol"],
    ));
    let router = users_file_builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let members = expect_json(
        &router,
        (Method::GET, &format!("{base}/members")),
        None,
        (Some(&bob), None),
        StatusCode::OK,
    )
    .await;
    let members = members["items"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    for member in members {
        assert_eq!(member["role"], "owner");
    }
    let passed = expect_json(
        &router,
        (
            Method::GET,
            &format!("{base}/requests/{}", request["id"].as_str().unwrap()),
        ),
        None,
        (Some(&bob), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(passed["waits_on"]["name"], "bob");
    assert_eq!(passed["status"], "pending");
    assert_eq!(passed["assignments"].as_array().unwrap().len(), 1);
    assert_eq!(passed["assignments"][0]["from"]["name"], "alice");
    assert_eq!(passed["assignments"][0]["cause"], "person_removed");
    assert_eq!(passed["proposals"][0]["id"], request["proposals"][0]["id"]);
    assert_request_decidable(&router, &bob, &base, &passed).await;
    fixture.close().await;
}

async fn pending_departure_request(router: &Router, alice: &str, bob: &str) -> (String, Value) {
    let space = expect_json(
        router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":"Succession"})),
        (Some(alice), None),
        StatusCode::CREATED,
    )
    .await;
    let base = format!(
        "/api/v1/namespaces/team/spaces/{}",
        space["slug"].as_str().unwrap()
    );
    for name in ["bob", "carol"] {
        add_admin(router, alice, &base, name).await;
    }
    let response = expect_json(router, (Method::POST, &format!("{base}/knowledge/propose")),
        Some(json!({"proposals":[{"action":"create","path":"Guide","summary":"Review","content":"Body"}]})),
        (Some(bob), None), StatusCode::CREATED).await;
    let request = response["requests"][0].clone();
    assert_eq!(request["waits_on"]["name"], "alice");
    (base, request)
}

async fn add_admin(router: &Router, owner: &str, base: &str, name: &str) {
    expect_json(
        router,
        (Method::POST, &format!("{base}/members")),
        Some(json!({"person":name,"role":"contributor"})),
        (Some(owner), None),
        StatusCode::CREATED,
    )
    .await;
    expect_json(
        router,
        (Method::PATCH, &format!("{base}/members/{name}")),
        Some(json!({"role":"admin"})),
        (Some(owner), None),
        StatusCode::OK,
    )
    .await;
}

async fn assert_request_decidable(router: &Router, person: &str, base: &str, request: &Value) {
    let proposal = request["proposals"][0]["id"].as_str().unwrap();
    let decided = expect_json(
        router,
        (
            Method::POST,
            &format!("{base}/knowledge/proposals/{proposal}/approve"),
        ),
        Some(json!({"hash":request["proposals"][0]["hash"]})),
        (Some(person), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(decided["status"], "resolved");
    assert_eq!(decided["proposals"][0]["status"], "approved");
    assert_eq!(
        decided["proposals"][0]["target"]["id"],
        request["proposals"][0]["target"]["id"]
    );
}
