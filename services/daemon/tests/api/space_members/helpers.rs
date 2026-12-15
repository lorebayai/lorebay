use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::super::helpers::{
    Server, TEST_PASSWORD, create_space, list, namespace_path, namespace_space_path, request,
};

pub const USERS: &[(&str, &str)] = &[
    ("alice", TEST_PASSWORD),
    ("bob", TEST_PASSWORD),
    ("carol", TEST_PASSWORD),
    ("dave", TEST_PASSWORD),
];

pub fn members_path() -> String {
    format!("{}/members", namespace_space_path("team"))
}

pub async fn setup() -> (Server, Value) {
    let (server, owner, _) = setup_with_space().await;
    (server, owner)
}

pub async fn setup_with_space() -> (Server, Value, Value) {
    let server = Server::restart_with_users(TempDir::new().unwrap(), USERS).await;
    let owner = server.tokens().await;
    let space = create_space(&server, &owner, "Team").await;
    (server, owner, space)
}

pub async fn mutation(
    server: &Server,
    tokens: &Value,
    method: Method,
    username: &str,
    role: &str,
) -> Response {
    let (path, body) = if method == Method::POST {
        (members_path(), json!({"person":username,"role":role}))
    } else {
        (
            format!("{}/{username}", members_path()),
            json!({"role":role}),
        )
    };
    request(server, tokens, method, &path, body).await
}

pub async fn add(server: &Server, tokens: &Value, username: &str, role: &str) {
    let response = mutation(server, tokens, Method::POST, username, role).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome":"done","type":"human", "username":username, "name":username, "role":role})
    );
}

pub async fn change(server: &Server, tokens: &Value, username: &str, role: &str) {
    let response = mutation(server, tokens, Method::PATCH, username, role).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome":"done","type":"human", "username":username, "name":username, "role":role})
    );
}

pub async fn assert_role(server: &Server, tokens: &Value, role: &str) {
    let response = request(
        server,
        tokens,
        Method::GET,
        &namespace_space_path("team"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let space = response.json::<Value>().await.unwrap();
    assert_eq!(space["role"], role);
    assert_eq!(space["slug"], "team");
    assert_eq!(
        list(server, tokens, &namespace_path("/spaces")).await,
        json!([space])
    );
}

pub async fn assert_target_role(server: &Server, tokens: &Value, username: &str, role: &str) {
    let roster = list(server, tokens, &members_path()).await;
    let person = roster
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == username && row["type"] == "human")
        .unwrap();
    assert_eq!(
        person,
        &json!({"username":username, "name":username, "type":"human", "role":role})
    );
}
