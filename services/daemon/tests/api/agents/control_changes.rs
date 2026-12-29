use crate::requests::person_requests::arrivals::connect_shared_agent;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::accounts::database_accounts::restart_on_database_accounts_with;
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, agents_path, approval, assert_problem, authorize_for, call,
    call_error, confirm_agent_join, create_password_session_ok, create_space, list_page, login,
    named_agent_id, namespace_path, namespace_space_path, request, two_people,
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
async fn approve_request_adds_person_when_agent_asked_via_mcp() {
    let server = Server::start().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let asker = authorize_for(&server, &person, "Scout").await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |_| {}).await;
    // Alice has no password on database accounts, so the helpers can't look Team up as they do.
    server
        .namespace_id(person["access_token"].as_str(), "team")
        .await;
    let ask = |arguments: Value| json!({"operation":"add_person", "arguments":arguments});
    for (arguments, code) in [
        (json!({"name":"Lee Park"}), "person.username_required"),
        (
            json!({"name":"Lee Park","username":TEST_USERNAME}),
            "tenant.slug_taken",
        ),
    ] {
        let refused = call_error(&server, &asker, "ask_approval", ask(arguments)).await;
        assert_eq!(refused["code"], code, "{refused}");
    }

    let lee = ask(json!({"name":"Lee Park","username":"lee"}));
    let raised = call(&server, &asker, "ask_approval", lee).await;

    let say = raised["say"].as_str().unwrap();
    assert!(say.contains("adding Lee Park to Team with the username lee"));
    let path = format!("{}/approve", request_path(&raised));
    let approved = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(approved.status(), StatusCode::OK);
    assert!(!approved.text().await.unwrap().contains("setup_link"));
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let rows = people["items"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["name"] == "Lee Park"), "{people}");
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
    let session = create_password_session_ok(server, DEVICE_A).await;
    let path = request_path(raised);
    let body = approval(server, &session, &path).await;
    let response = server
        .browser_post("alice", &format!("{path}/approve"), &body)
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
    let people = list_page(&server, &asker, &namespace_path("/people"), &[]).await;
    let person = people["items"][0]["id"].as_str().unwrap();
    for (method, path) in [
        (Method::DELETE, namespace_path(&format!("/people/{person}"))),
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

#[tokio::test]
async fn shared_control_repeats_keep_notice_through_web_api_and_auth() {
    let (server, person, _, target) = setup().await;
    let id = named_agent_id(&server, &target).await;
    let sign_ins = list_page(
        &server,
        &person,
        &namespace_path(&format!("/agents/{id}/sign-ins")),
        &[],
    )
    .await;
    let sign_in = sign_ins["items"][0]["id"].as_str().unwrap();
    add_carried_agent(&server, &person, &target, "Other worker").await;
    let shared = connect_shared_agent(&server, &person).await;
    for (method, path) in [
        (
            Method::DELETE,
            format!("{}/agents/{id}", namespace_space_path("team")),
        ),
        (
            Method::POST,
            namespace_path(&format!("/sign-ins/{sign_in}/disconnect")),
        ),
    ] {
        let key = Uuid::now_v7().to_string();
        waiting(send(&server, &shared, (method.clone(), &path, &key), json!({})).await).await;
        let repeated =
            waiting(send(&server, &shared, (method, &path, &key), json!({})).await).await;
        assert_eq!(repeated.as_object().unwrap().len(), 3, "{repeated}");
        assert_eq!(repeated["outcome"], "waiting");
        assert!(
            repeated["say"]
                .as_str()
                .unwrap()
                .starts_with("A request is waiting · open in Lorebay: "),
            "{repeated}"
        );
    }
    let input = json!({"space_id":server.space_id(),"operation":"rotate_join_code","idempotency_key":Uuid::now_v7()});
    call(&server, &shared, "ask_approval", input.clone()).await;
    let mut repeated = call(&server, &shared, "ask_approval", input).await;
    repeated.as_object_mut().unwrap().remove("next_calls");
    assert_eq!(repeated.as_object().unwrap().len(), 3, "{repeated}");
    assert_eq!(repeated["outcome"], "waiting");
    server.stop().await;
}
