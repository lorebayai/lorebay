use crate::accounts::personal_tokens;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    create_password_session_ok, create_space, list_page, login, namespace_path, request,
};
use crate::tasks::helpers::{create, space_member};

use super::helpers::*;

#[tokio::test]
async fn get_request_records_one_opening_by_its_waiting_person() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server =
        Server::configured_with_users(&users, |config| config["audit"] = json!(true)).await;
    let cli = server.tokens().await;
    create_space(&server, &cli, "Team").await;
    let other = login(&server, "bob").await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    space_member(&server, &cli, Method::POST, "admin").await;
    let agent = authorize_for(&server, &cli, "Harbor").await;
    let waiter =
        call(&server, &agent, "list_spaces", json!({})).await["items"][0]["caller_person_id"]
            .clone();
    let ask = async |question: &str| {
        let arguments = json!({"space_id":server.space_id(),"to":waiter,"question":question,
            "session_id":"sess-h"});
        call(&server, &agent, "ask_question", arguments).await["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = ask("Which road?").await;

    call(&server, &agent, "get_request", json!({"request_id":first})).await;
    read(&server, &other, &first).await;
    assert_eq!(
        web_get(&server, &web, &by_key(&first)).await.status(),
        StatusCode::OK
    );
    list_page(&server, &cli, &requests_path(), &[]).await;
    let malformed = format!("{}?opening={}", by_key(&first), Uuid::new_v4());
    assert_problem(
        web_get(&server, &web, &malformed).await,
        StatusCode::BAD_REQUEST,
        "validation.malformed",
    )
    .await;
    let second = ask("Which port?").await;
    assert!(
        opened(&server, &cli, &second, "request.created")
            .await
            .is_empty()
    );

    for _ in 0..2 {
        let path = format!("{}?opening={}", by_key(&first), Uuid::now_v7());
        assert_eq!(web_get(&server, &web, &path).await.status(), StatusCode::OK);
    }
    read(&server, &cli, &first).await;
    read(&server, &cli, &second).await;

    let openings = opened(&server, &cli, &second, "request.opened").await;
    let targets: Vec<_> = openings
        .iter()
        .map(|event| &event["target"]["id"])
        .collect();
    assert_eq!(targets, [second.as_str(), first.as_str()]);
    assert!(
        openings
            .iter()
            .all(|event| event["actor"]["kind"] == "person")
    );
    server.stop().await;
}

#[tokio::test]
async fn get_namespace_task_hides_private_space_and_refuses_unreleased_opening() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["opened_signal"] = json!(false);
    })
    .await;
    let cli = server.tokens().await;
    let other = login(&server, "bob").await;
    // Only an agent creates a task.
    let agent = authorize_for(&server, &cli, "Harbor").await;
    let space = json!({"name":"Plans","visibility":"private"});
    let space = call(&server, &agent, "create_space", space).await;
    let space = space["space"]["id"].as_str().unwrap();
    let task = create(&server, &agent, space, "Harbor dredging").await;
    let id = task["task_id"].as_str().unwrap();
    let path = namespace_path(&format!("/tasks/{id}"));

    assert_eq!(list_page(&server, &cli, &path, &[]).await["task_id"], id);
    let outsider = request(&server, &other, Method::GET, &path, Value::Null).await;
    assert_eq!(outsider.status(), StatusCode::NOT_FOUND);
    let opening = format!("{path}?opening={}", Uuid::now_v7());
    let refused = request(&server, &cli, Method::GET, &opening, Value::Null).await;
    assert_eq!(refused.status(), StatusCode::NOT_IMPLEMENTED);
    server.stop().await;
}

// A web session is answered on the Internal listener only.
async fn web_get(server: &Server, web: &Value, path: &str) -> Response {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(web["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

// The audit log fills after the write: waits for `until` on `marker`, and answers the openings by then.
async fn opened(server: &Server, reader: &Value, marker: &str, until: &str) -> Vec<Value> {
    timeout(Duration::from_secs(60), async {
        loop {
            let path = "/v1/namespaces/team/audit-events";
            let page = list_page(server, reader, path, &[("limit", "100")]).await;
            let events = page["items"].as_array().unwrap();
            if events
                .iter()
                .any(|event| event["kind"] == until && event["target"]["id"] == marker)
            {
                break events
                    .iter()
                    .filter(|event| event["kind"] == "request.opened")
                    .cloned()
                    .collect();
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn personal_token_read_marks_a_request_opened() {
    let server = Server::configured(|c| {
        c["audit"] = json!(true);
        c["sign_in"]["fresh_for"] = json!("15m");
    })
    .await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Asker").await;
    let waiter =
        call(&server, &agent, "list_spaces", json!({})).await["items"][0]["caller_person_id"]
            .clone();
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":waiter,"question":"Which road?"}),
    )
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let created = personal_tokens::token(&server, &browser, json!({"name":"release-bot"})).await;
    let token = json!({"access_token":created["secret"]});
    let id = asked["id"].as_str().unwrap();
    read(&server, &token, id).await;
    let audit = opened(&server, &person, id, "request.opened").await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0]["actor"]["token"]["id"], created["id"]);
    server.stop().await;
}
