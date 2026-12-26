use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, agents_path, assert_problem, authorize_for, call, call_error,
    confirm_agent_join, create_password_session_ok, create_space, join_agent_in_space, list_page,
    login, named_agent_id, namespace_path, namespace_space_path, request, two_people,
};
use crate::idempotency::send;

#[tokio::test]
async fn approve_request_disconnects_agent_when_agent_asked() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    let key = Uuid::now_v7().to_string();
    let raised = waiting(send(&server, &asker, (Method::POST, &path, &key), json!({})).await).await;
    assert_eq!(raised["request"]["key"], Value::Null);
    assert_eq!(raised["request"]["space"], Value::Null);
    assert_eq!(raised["request"]["target"]["id"], id);
    assert_eq!(raised["request"]["target"]["kind"], "agent");
    assert!(!raised["detail"].as_str().unwrap().contains("R-"));
    assert_eq!(agent(&server, &person, &id).await["state"], "connected");
    let tool = call(
        &server,
        &asker,
        "ask_approval",
        json!({"operation":"disconnect_agent", "arguments":{"agent":id}}),
    )
    .await;
    assert_eq!(tool["outcome"], "waiting", "{tool}");
    approve(&server, &raised).await;
    assert_eq!(agent(&server, &person, &id).await["state"], "disconnected");
    let repeat = waiting(send(&server, &asker, (Method::POST, &path, &key), json!({})).await).await;
    assert!(repeat["detail"].as_str().unwrap().contains("approved"));
    assert!(!repeat["detail"].as_str().unwrap().contains("R-"));
    server.stop().await;
}

#[tokio::test]
async fn approve_request_disconnects_sign_in_when_agent_asked() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let sign_ins = list_page(
        &server,
        &person,
        &namespace_path(&format!("/agents/{id}/sign-ins")),
        &[],
    )
    .await;
    let sign_in = sign_ins["items"][0]["id"].as_str().unwrap();
    // A tool carrying two agents can be disconnected without the only-sign-in refusal.
    add_carried_agent(&server, &person, &target, "Shared worker").await;
    let raised = call(
        &server,
        &asker,
        "ask_approval",
        json!({"operation":"disconnect_sign_in", "arguments":{"sign_in":sign_in}}),
    )
    .await;
    assert_eq!(raised["outcome"], "waiting", "{raised}");
    assert_eq!(raised["request"]["target"]["kind"], "sign_in");
    assert_eq!(raised["request"]["target"]["id"], sign_in);
    assert_eq!(
        raised["request"]["target"]["title"],
        sign_ins["items"][0]["tool"]["name"]
    );
    approve(&server, &raised).await;
    let page = list_page(&server, &person, &namespace_path("/sign-ins"), &[]).await;
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == sign_in && row["ending"].is_object())
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_stays_approved_when_it_disconnects_asking_agent() {
    let (server, person, asker, _) = setup().await;
    let id = named_agent_id(&server, &asker).await;
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    let raised = waiting(request(&server, &asker, Method::POST, &path, json!({})).await).await;
    approve(&server, &raised).await;
    let read = read_request(&server, &person, &raised).await;
    assert_eq!(read["status"], "resolved");
    assert_eq!(agent(&server, &person, &id).await["state"], "disconnected");
    server.stop().await;
}

#[tokio::test]
async fn disconnect_sign_in_refuses_only_sign_in() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let sign_ins = list_page(
        &server,
        &person,
        &namespace_path(&format!("/agents/{id}/sign-ins")),
        &[],
    )
    .await;
    let sign_in = sign_ins["items"][0]["id"].as_str().unwrap();
    let path = namespace_path(&format!("/sign-ins/{sign_in}/disconnect"));
    assert_problem(
        request(&server, &asker, Method::POST, &path, json!({})).await,
        StatusCode::CONFLICT,
        "agent_sign_in.only_one",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn approve_request_keeps_key_when_sign_in_is_only_one() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let sign_ins = list_page(
        &server,
        &person,
        &namespace_path(&format!("/agents/{id}/sign-ins")),
        &[],
    )
    .await;
    let sign_in = sign_ins["items"][0]["id"].as_str().unwrap();
    add_carried_agent(&server, &person, &target, "Worker2").await;
    let raised = waiting(
        request(
            &server,
            &asker,
            Method::POST,
            &namespace_path(&format!("/sign-ins/{sign_in}/disconnect")),
            json!({}),
        )
        .await,
    )
    .await;
    let removed = request(
        &server,
        &person,
        Method::POST,
        &namespace_path("/agents/Worker2/disconnect"),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let path = format!("{}/approve", request_path(&raised));
    let key = Uuid::now_v7().to_string();
    let approve = || send(&server, &session, (Method::POST, &path, &key), json!({}));
    assert_problem(
        approve().await,
        StatusCode::CONFLICT,
        "agent_sign_in.only_one",
    )
    .await;
    assert_eq!(
        read_request(&server, &person, &raised).await["status"],
        "pending"
    );
    add_carried_agent(&server, &person, &target, "Worker2").await;
    assert_eq!(approve().await.status(), StatusCode::OK);
    assert_eq!(
        read_request(&server, &person, &raised).await["status"],
        "resolved"
    );
    server.stop().await;
}

#[tokio::test]
async fn agent_change_names_no_one_to_other_people() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let raised = waiting(
        request(
            &server,
            &asker,
            Method::POST,
            &namespace_path(&format!("/agents/{id}/disconnect")),
            json!({}),
        )
        .await,
    )
    .await;
    let bob = login(&server, "bob").await;
    let read = read_request(&server, &bob, &raised).await;
    assert_eq!(
        read["words"]["action"],
        "A change only the people it concerns can see"
    );
    assert_eq!(read["target"], Value::Null);
    assert!(!read.to_string().contains("Worker"));
    let listed = list_page(&server, &bob, &namespace_path("/requests"), &[]).await;
    assert!(!listed.to_string().contains("Worker"));
    let path = request_path(&raised);
    assert_problem(
        request(&server, &target, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        read_request(&server, &person, &raised).await["target"]["id"],
        id
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_disconnects_agent_once_when_approved_twice() {
    let (server, person, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let raised = waiting(
        request(
            &server,
            &asker,
            Method::POST,
            &namespace_path(&format!("/agents/{id}/disconnect")),
            json!({}),
        )
        .await,
    )
    .await;
    let path = format!("{}/approve", request_path(&raised));
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let (first, second) = tokio::join!(
        browser_request(&server, &session, Method::POST, &path)
            .json(&json!({}))
            .send(),
        browser_request(&server, &session, Method::POST, &path)
            .json(&json!({}))
            .send(),
    );
    let first = first.unwrap();
    let second = second.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(second.status(), StatusCode::OK);
    let first = first.json::<Value>().await.unwrap();
    let second = second.json::<Value>().await.unwrap();
    assert_eq!(
        first["request"]["resolution"],
        second["request"]["resolution"]
    );
    assert_eq!(
        read_request(&server, &person, &raised).await["status"],
        "resolved"
    );
    assert_eq!(agent(&server, &person, &id).await["state"], "disconnected");
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_checks_space_for_its_operation() {
    let (server, _, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let error = call_error(&server, &asker, "ask_approval", json!({"space_id": server.space_id(), "operation":"disconnect_agent", "arguments":{"agent":id}})).await;
    assert_eq!(error["code"], "validation.failed");
    let path = namespace_path("/requests/ask-approval");
    assert_problem(
        request(
            &server,
            &asker,
            Method::POST,
            &path,
            json!({"operation":"remove_agent", "arguments":{"agent":id}}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_problem(
        request(
            &server,
            &asker,
            Method::POST,
            &path,
            json!({"action":"Change"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_without_space_needs_agent_in_a_space() {
    let (server, person, asker, _) = setup().await;
    let id = named_agent_id(&server, &asker).await;
    let path = namespace_path("/requests/ask-approval");
    let input = json!({"operation":"disconnect_agent", "arguments":{"agent":"Scout"}});
    let removed = request(
        &server,
        &person,
        Method::DELETE,
        &format!("{}/agents/{id}", namespace_space_path("team")),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    // First call consumes the departure notice; the second observes `agent.no_space`.
    assert_problem(
        request(&server, &asker, Method::POST, &path, input.clone()).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    assert_problem(
        request(&server, &asker, Method::POST, &path, input.clone()).await,
        StatusCode::FORBIDDEN,
        "agent.no_space",
    )
    .await;
    join_agent_in_space(&server, &person, &asker, server.space_id(), "Scout").await;
    let member = format!("{}/members/{id}", namespace_space_path("team"));
    let changed = request(
        &server,
        &person,
        Method::PATCH,
        &member,
        json!({"role":"viewer", "sponsor":"alice"}),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    assert_eq!(changed.json::<Value>().await.unwrap()["role"], "viewer");
    waiting(request(&server, &asker, Method::POST, &path, input).await).await;
    server.stop().await;
}

async fn add_carried_agent(server: &Server, person: &Value, tokens: &Value, name: &str) {
    let prompt = list_page(
        server,
        person,
        &format!("{}/join-prompt", namespace_space_path("team")),
        &[("tool", "other")],
    )
    .await;
    let response = request(
        server,
        tokens,
        Method::POST,
        &format!("{}/join", namespace_space_path("team")),
        json!({"name": name, "code": prompt["join_code"], "new_agent": true}),
    )
    .await;
    let waiting = waiting(response).await;
    confirm_agent_join(server, person, &waiting).await;
}

async fn setup() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let asker = authorize_for(&server, &person, "Scout").await;
    let target = authorize_for(&server, &person, "Worker").await;
    (server, person, asker, target)
}

async fn agent(server: &Server, person: &Value, id: &str) -> Value {
    list_page(server, person, &format!("{}/{id}", agents_path()), &[]).await
}

async fn waiting(response: reqwest::Response) -> Value {
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    body
}

async fn approve(server: &Server, raised: &Value) {
    let response = server
        .browser_post(
            "alice",
            &format!("{}/approve", request_path(raised)),
            &json!({}),
        )
        .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
}

fn request_path(raised: &Value) -> String {
    namespace_path(&format!(
        "/requests/{}",
        raised["request"]["id"].as_str().unwrap()
    ))
}

async fn read_request(server: &Server, person: &Value, raised: &Value) -> Value {
    list_page(server, person, &request_path(raised), &[]).await
}

#[tokio::test]
async fn agent_changes_refuse_confirm_sent_by_agent() {
    let (server, _, asker, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    for (method, path) in [
        (
            Method::POST,
            namespace_path(&format!("/agents/{id}/disconnect")),
        ),
        (
            Method::POST,
            namespace_path("/sign-ins/not-an-id/disconnect"),
        ),
        (
            Method::DELETE,
            format!("{}/agents/{id}", namespace_space_path("team")),
        ),
    ] {
        assert_problem(
            request(&server, &asker, method, &path, json!({"confirm":true})).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    server.stop().await;
}
