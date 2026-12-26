use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::spaces::create_with_visibility;

use super::super::helpers::{
    Server, TEST_PASSWORD, create_space, list, namespace_path, namespace_space_path, request,
    without_join_times,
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

pub fn goal_path(key: &str) -> String {
    format!("{}/goals/{key}", namespace_space_path("team"))
}

pub async fn setup() -> (Server, Value) {
    let (server, owner, _) = setup_with_space().await;
    (server, owner)
}

pub async fn setup_private() -> (Server, Value) {
    let server = Server::restart_with_users(TempDir::new().unwrap(), USERS).await;
    let owner = server.tokens().await;
    create_with_visibility(&server, &owner, "Team", "private").await;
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
            if method == Method::DELETE {
                json!({"confirm":true})
            } else {
                json!({"role":role,"confirm":true})
            },
        )
    };
    request(server, tokens, method, &path, body).await
}

fn assert_member_with_id(mut actual: Value, expected: Value) -> String {
    let person_id = actual
        .as_object_mut()
        .and_then(|map| map.remove("person_id"))
        .expect("person_id");
    let person_id = person_id.as_str().expect("person_id string").to_owned();
    assert!(uuid::Uuid::parse_str(&person_id).is_ok(), "{person_id}");
    assert_eq!(actual, expected);
    person_id
}

pub async fn add(server: &Server, tokens: &Value, username: &str, role: &str) {
    let response = mutation(server, tokens, Method::POST, username, role).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let actual = response.json::<Value>().await.unwrap();
    let expected = json!({"outcome":"done","type":"human", "username":username, "name":username, "role":role, "space_role_cap":null, "through_reach":false});
    assert_member_with_id(actual, expected);
}

pub async fn change(server: &Server, tokens: &Value, username: &str, role: &str) {
    let response = mutation(server, tokens, Method::PATCH, username, role).await;
    assert_eq!(response.status(), StatusCode::OK);
    let actual = response.json::<Value>().await.unwrap();
    let expected = json!({"outcome":"done","type":"human", "username":username, "name":username, "role":role, "space_role_cap":null, "through_reach":false});
    assert_member_with_id(actual, expected);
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
    let listed = list(server, tokens, &namespace_path("/spaces")).await;
    assert_eq!(without_join_times(&listed), json!([space]));
}

pub async fn assert_target_role(server: &Server, tokens: &Value, username: &str, role: &str) {
    let roster = list(server, tokens, &members_path()).await;
    let person = roster
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["person"]["username"] == username)
        .unwrap();
    assert_eq!(person["kind"], "person");
    assert_eq!(person["person"]["name"], username);
    assert_eq!(person["role"], role);
}

pub async fn pending_agent(server: &Server, person: &Value, name: &str) -> Value {
    use super::super::helpers::{
        REDIRECT_URI, exchange_client_with, list_page, namespace_space_path,
    };
    let response = request(
        server,
        person,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let client = server.register_client(name).await;
    let tokens = exchange_client_with(server, &client, person, REDIRECT_URI, Some(false)).await;
    let prompt = list_page(
        server,
        person,
        &format!("{}/join-prompt?tool=other", namespace_space_path("team")),
        &[],
    )
    .await;
    let response = request(
        server,
        &tokens,
        Method::POST,
        &format!("{}/join", namespace_space_path("team")),
        json!({"name":name,"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    tokens
}

pub async fn set_goal(server: &Server, tokens: &Value, title: &str) -> Value {
    let path = format!("{}/goals", namespace_space_path("team"));
    let input = json!({"title":title,"outcome":"The release reaches every team","checks":[{"wording":"The release is usable"}],"due":"2099-12-31"});
    let response = request(server, tokens, Method::POST, &path, input).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub fn goal_item(goal: &Value, recipient: &Value) -> Value {
    json!({"kind":"goal", "goal_id":goal["id"], "key":goal["key"], "title":goal["title"], "recipient":recipient})
}

pub async fn assert_only_owner(server: &Server, owner: &Value, path: &str) {
    let rows = list(server, owner, path).await;
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["person"]["username"], "alice");
    assert_eq!(rows[0]["role"], "owner");
    assert_eq!(rows[0]["agents"], json!([]));
}

pub async fn pending_member_join(server: &Server, person: &Value, name: &str) {
    use super::super::helpers::{REDIRECT_URI, exchange_client_with};
    let client = server.register_client(name).await;
    let tokens = exchange_client_with(server, &client, person, REDIRECT_URI, Some(false)).await;
    let prompt = server
        .internal(
            Method::GET,
            &format!("{}/join-prompt?tool=other", namespace_space_path("team")),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt.status(), StatusCode::OK);
    let prompt: Value = prompt.json().await.unwrap();
    let response = request(
        server,
        &tokens,
        Method::POST,
        &format!("{}/join", namespace_space_path("team")),
        json!({"name":name,"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
}
