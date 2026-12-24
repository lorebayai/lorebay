use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, call,
    call_error, create_password_session_for, create_password_session_ok, create_space, list_page,
    namespace_space_path, request, two_people, two_people_with_personal_spaces,
};
use crate::idempotency::send;

use super::helpers::*;

#[tokio::test]
async fn change_space_raises_approval_when_agent_calls_it() {
    let (server, _, agent) = setup_agent(two_people().await).await;
    let space = namespace_space_path("team");
    let rotate = format!("{space}/rotate-join-code");
    for (operation, method, path, arguments) in [
        (
            "change_space",
            Method::PATCH,
            &space,
            json!({"name":"Crew"}),
        ),
        ("rotate_join_code", Method::POST, &rotate, json!({})),
    ] {
        let body = match method {
            Method::PATCH => arguments.clone(),
            _ => Value::Null,
        };
        let key = Uuid::now_v7().to_string();
        let call_as_agent = || send(&server, &agent, (method.clone(), path, &key), body.clone());
        let first = waiting(call_as_agent().await).await;
        assert_eq!(waiting(call_as_agent().await).await, first);
        let asked = json!({"space_id":server.space_id(), "operation":operation,
            "arguments":arguments});
        let tool = call(&server, &agent, "ask_approval", asked).await;
        for answer in [&first, &tool] {
            assert_eq!(answer["outcome"], "waiting", "{answer}");
            assert_eq!(answer["waiting_on"], "alice");
            assert_eq!(answer["request"]["status"], "pending");
            let link = answer["request"]["short_link"].as_str().unwrap();
            assert!(answer.to_string().matches(link).count() > 1, "{answer}");
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn approve_request_answers_recorded_outcome_when_key_repeats() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let path = approve_path(&raise(&server, &agent, json!({"name":"Crew"})).await);
    let key = Uuid::now_v7().to_string();
    let approve = || send(&server, &session, (Method::POST, &path, &key), json!({}));
    let (first, second) = tokio::join!(approve(), approve());
    let first = body(first, StatusCode::OK).await;
    assert_eq!(first["status"], "resolved");
    assert_eq!(body(second, StatusCode::OK).await, first);
    assert_eq!(body(approve().await, StatusCode::OK).await, first);
    let team = list_page(&server, &owner, &namespace_space_path("team"), &[]).await;
    assert_eq!(team["name"], "Crew");
    server.stop().await;
}

#[tokio::test]
async fn approve_request_keeps_key_when_slug_is_taken() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    create_space(&server, &owner, "Taken").await;
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let id = raise(&server, &agent, json!({"slug":"taken"})).await;
    let path = approve_path(&id);
    let key = Uuid::now_v7().to_string();
    let approve = || send(&server, &session, (Method::POST, &path, &key), json!({}));
    assert_problem(approve().await, StatusCode::CONFLICT, "space.slug_taken").await;
    assert_eq!(read(&server, &owner, &id).await["status"], "pending");
    let freed = request(
        &server,
        &owner,
        Method::PATCH,
        &namespace_space_path("taken"),
        json!({"slug":"free"}),
    )
    .await;
    assert_eq!(freed.status(), StatusCode::OK);
    body(approve().await, StatusCode::OK).await;
    let moved = list_page(&server, &owner, &namespace_space_path("taken"), &[]).await;
    assert_eq!(moved["name"], "Team");
    server.stop().await;
}

#[tokio::test]
async fn control_approval_is_not_found_for_other_org() {
    let (server, owner, agent) = setup_agent(two_people_with_personal_spaces().await).await;
    let id = raise(&server, &agent, json!({"name":"Crew"})).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let path = format!("/v1/namespaces/bob/requests/{id}");
    for (method, path) in [
        (Method::GET, path.clone()),
        (Method::POST, format!("{path}/approve")),
    ] {
        let answer = browser_request(&server, &bob, method, &path).json(&json!({}));
        let answer = answer.send().await.unwrap();
        assert_problem(answer, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    assert_eq!(read(&server, &owner, &id).await["status"], "pending");
    server.stop().await;
}

#[tokio::test]
async fn change_space_cleans_asked_text_before_person_approves_it() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let secret = "ghp_abcdefghijklmnopqrstuvwxyzABCDEFGHIJ";
    let path = namespace_space_path("team");
    let changes = json!({"name":"Cr\u{200b}ew", "about":format!("Key {secret}")});
    let raised = waiting(request(&server, &agent, Method::PATCH, &path, changes).await).await;
    assert!(!raised.to_string().contains(secret), "{raised}");
    assert_eq!(raised["removed"].as_array().unwrap().len(), 2, "{raised}");
    let session = create_password_session_ok(&server, DEVICE_A).await;
    let approve = approve_path(raised["request"]["id"].as_str().unwrap());
    let key = Uuid::now_v7().to_string();
    let approved = send(&server, &session, (Method::POST, &approve, &key), json!({}));
    body(approved.await, StatusCode::OK).await;
    let team = list_page(&server, &owner, &path, &[]).await;
    assert_eq!(team["name"], "Crew");
    assert_eq!(team["about"], "Key [secret removed by Lorebay]");
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_gives_shared_channel_no_link_in_words_for_space_change() {
    let (server, owner, _) = setup_agent(two_people().await).await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &owner, REDIRECT_URI, Some(true)).await;
    let asked = json!({"space_id":server.space_id(), "operation":"change_space",
        "arguments":{"name":"Crew"}});
    let answer = call(&server, &bot.tokens, "ask_approval", asked).await;
    assert_eq!(answer["outcome"], "waiting", "{answer}");
    let say = answer["say"].as_str().unwrap();
    for hidden in ["http", "alice", "R-1"] {
        assert!(!say.contains(hidden), "{say}");
    }
    server.stop().await;
}

#[tokio::test]
async fn ask_approval_refuses_space_change_without_space_id() {
    let (server, _, agent) = setup_agent(two_people().await).await;
    let asked = json!({"operation":"change_space", "arguments":{"name":"Crew"}});
    let error = call_error(&server, &agent, "ask_approval", asked).await;
    assert_eq!(error["code"], "validation.failed", "{error}");
    assert_eq!(error["errors"][0]["field"], "space_id", "{error}");
    let detail = error["detail"].as_str().unwrap();
    assert!(detail.contains("space_id"), "{error}");
    server.stop().await;
}

async fn setup_agent(server: Server) -> (Server, Value, Value) {
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Scout").await;
    (server, owner, agent)
}

/// The ID of the Approval the agent's change to Team raised.
async fn raise(server: &Server, agent: &Value, changes: Value) -> String {
    let path = namespace_space_path("team");
    let raised = waiting(request(server, agent, Method::PATCH, &path, changes).await).await;
    raised["request"]["id"].as_str().unwrap().to_owned()
}

async fn waiting(response: Response) -> Value {
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    body
}

fn approve_path(id: &str) -> String {
    by_key(&format!("{id}/approve"))
}
