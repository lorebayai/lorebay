use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::accounts::database_accounts::{
    join_ren, restart_on_database_accounts, restart_on_database_accounts_with,
};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, assert_problem, authorize_for, call, connect_personal_agent,
    create_password_session_for, create_password_session_ok, create_space, list_page, login,
    named_agent_id, namespace_path, namespace_space_path, request, two_people,
    two_people_with_personal_spaces,
};
use crate::tasks::helpers::{create as create_task, read as read_task};

#[tokio::test]
async fn approve_request_changes_person_when_agent_asked() {
    let (server, owner, agent, bob) = setup().await;
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"name":"Robert", "role":"admin"}),
        )
        .await,
    )
    .await;
    assert_eq!(person(&server, &owner, &bob).await["name"], "bob");
    assert_eq!(raised["request"]["target"]["kind"], "person");
    assert_eq!(raised["request"]["target"]["id"], bob);
    let tool = call(&server, &agent, "ask_approval", json!({"operation":"change_person", "arguments":{"person":"bob", "name":"Robert", "role":"admin"}})).await;
    assert_eq!(tool["request"]["target"]["id"], bob);
    assert_eq!(tool["outcome"], "waiting");
    approve(&server, &raised).await;
    let changed = person(&server, &owner, &bob).await;
    assert_eq!(changed["name"], "Robert");
    assert_eq!(changed["role"], "admin");
    server.stop().await;
}

#[tokio::test]
async fn approve_request_removes_person_when_agent_asked() {
    let (server, owner, agent, bob) = setup_audited().await;
    let (tokens, worker, task, question) = departure_work(&server, &owner, &agent, &bob).await;
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(request(&server, &agent, Method::DELETE, &path, json!({})).await).await;
    assert!(person(&server, &owner, &bob).await["removed_at"].is_null());
    approve(&server, &raised).await;
    assert!(!person(&server, &owner, &bob).await["removed_at"].is_null());
    let ended = list_page(
        &server,
        &owner,
        &namespace_path(&format!("/agents/{worker}")),
        &[],
    )
    .await;
    assert_eq!(ended["state"], "disconnected");
    let task = read_task(&server, &owner, task["key"].as_str().unwrap()).await;
    assert_eq!(task["state"], "canceled");
    let passed = list_page(
        &server,
        &owner,
        &namespace_path(&format!("/requests/{question}")),
        &[],
    )
    .await;
    assert_eq!(passed["waits_on"]["name"], "alice");
    assert_eq!(
        request(
            &server,
            &tokens,
            Method::GET,
            &namespace_path("/people"),
            Value::Null
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(removal_events(&server, &owner, &bob, &[raised]).await, 1);
    server.stop().await;
}

async fn setup() -> (Server, Value, Value, String) {
    let server = database_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Scout").await;
    let people = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    let bob = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (server, owner, agent, bob)
}

async fn person(server: &Server, owner: &Value, id: &str) -> Value {
    list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("former", "true")],
    )
    .await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone()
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
            &namespace_path(&format!(
                "/requests/{}/approve",
                raised["request"]["id"].as_str().unwrap()
            )),
            &json!({}),
        )
        .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn approve_request_withdraws_when_person_is_gone() {
    let (server, owner, agent, bob) = setup().await;
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"name":"Robert"}),
        )
        .await,
    )
    .await;
    let removed = request(
        &server,
        &owner,
        Method::DELETE,
        &path,
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = browser_request(&server, &browser, Method::POST, &approval_path(&raised))
            .header("Idempotency-Key", &key)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_problem(response, StatusCode::CONFLICT, "request.already_withdrawn").await;
    }
    assert_eq!(
        read_request(&server, &owner, &raised).await["status"],
        "withdrawn"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_resolves_when_person_is_already_removed() {
    let (server, owner, agent, bob) = setup_audited().await;
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(request(&server, &agent, Method::DELETE, &path, json!({})).await).await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::DELETE,
            &path,
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    approve(&server, &raised).await;
    assert_eq!(
        read_request(&server, &owner, &raised).await["status"],
        "resolved"
    );
    assert_eq!(removal_events(&server, &owner, &bob, &[raised]).await, 1);
    server.stop().await;
}

#[tokio::test]
async fn approve_request_resolves_when_person_change_already_holds() {
    let (server, owner, agent, bob) = setup().await;
    let path = namespace_path(&format!("/people/{bob}"));
    let change = json!({"name":"Robert", "role":"admin"});
    let raised =
        waiting(request(&server, &agent, Method::PATCH, &path, change.clone()).await).await;
    assert_eq!(
        request(&server, &owner, Method::PATCH, &path, change)
            .await
            .status(),
        StatusCode::OK
    );
    approve(&server, &raised).await;
    assert_eq!(
        read_request(&server, &owner, &raised).await["status"],
        "resolved"
    );
    server.stop().await;
}

#[tokio::test]
async fn remove_person_needs_admin_at_ask_and_approval() {
    let (server, owner, _agent, bob) = setup().await;
    let bob_tokens = login(&server, "bob").await;
    create_space(&server, &bob_tokens, "Bob work").await;
    let bob_agent = authorize_for(&server, &bob_tokens, "Helper").await;
    let target = namespace_path(&format!("/people/{}", own_id(&server, &owner).await));
    assert_problem(
        request(&server, &bob_agent, Method::DELETE, &target, json!({})).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let path = namespace_path(&format!("/people/{bob}"));
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &path,
            json!({"role":"admin"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let (_, ren) = join_ren(&server).await;
    let raised = waiting(
        request(
            &server,
            &bob_agent,
            Method::DELETE,
            &namespace_path(&format!("/people/{ren}")),
            json!({}),
        )
        .await,
    )
    .await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &path,
            json!({"role":"member"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let response = server
        .browser_post("bob", &approval_path(&raised), &json!({}))
        .await;
    assert_problem(response, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    assert_eq!(
        read_request(&server, &owner, &raised).await["status"],
        "pending"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_keeps_configured_server_admin() {
    let (server, owner, agent, bob) = setup().await;
    let path = namespace_path(&format!("/people/{bob}"));
    let changes = [
        (Method::DELETE, json!({})),
        (Method::PATCH, json!({"role":"member"})),
    ];
    let mut approvals = Vec::new();
    for (method, body) in &changes {
        approvals.push(
            waiting(request(&server, &agent, method.clone(), &path, body.clone()).await).await,
        );
    }
    let server = restart_on_database_accounts(server.stop().await, &["alice", "bob"]).await;
    for ((method, body), raised) in changes.into_iter().zip(approvals) {
        assert_problem(
            request(&server, &agent, method, &path, body).await,
            StatusCode::CONFLICT,
            "server.configured_admin",
        )
        .await;
        assert_problem(
            server
                .browser_post("alice", &approval_path(&raised), &json!({}))
                .await,
            StatusCode::CONFLICT,
            "server.configured_admin",
        )
        .await;
        assert_eq!(
            read_request(&server, &owner, &raised).await["status"],
            "pending"
        );
    }
    let person = person(&server, &owner, &bob).await;
    assert!(person["removed_at"].is_null());
    assert_eq!(person["role"], "admin");
    server.stop().await;
}

#[tokio::test]
async fn approve_request_answers_approver_who_leaves() {
    let (server, owner, agent, _) = setup().await;
    let alice = own_id(&server, &owner).await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &["bob"]).await;
    let raised = waiting(
        request(
            &server,
            &agent,
            Method::DELETE,
            &namespace_path(&format!("/people/{alice}")),
            json!({}),
        )
        .await,
    )
    .await;
    let response = server
        .browser_post("alice", &approval_path(&raised), &json!({}))
        .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "resolved");
    let bob = login(&server, "bob").await;
    assert!(!person(&server, &bob, &alice).await["removed_at"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn ask_to_remove_person_counts_private_spaces_only() {
    let (server, owner, agent, bob) = setup().await;
    let bob_tokens = login(&server, "bob").await;
    let private = request(
        &server,
        &bob_tokens,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name":"Confidential board", "visibility":"private"}),
    )
    .await;
    assert_eq!(private.status(), StatusCode::CREATED);
    let target = authorize_for(&server, &bob_tokens, "Worker").await;
    create_task(&server, &target, "confidential-board", "Secret acquisition").await;
    let raised = waiting(
        request(
            &server,
            &agent,
            Method::DELETE,
            &namespace_path(&format!("/people/{bob}")),
            json!({}),
        )
        .await,
    )
    .await;
    let text = raised.to_string();
    assert!(
        !text.contains("Confidential board") && !text.contains("Secret acquisition"),
        "{text}"
    );
    assert!(text.contains("1 spaces"), "{text}");
    assert!(text.contains("1 tasks canceled"), "{text}");
    assert_eq!(
        read_request(&server, &owner, &raised).await["words"]["values"],
        raised["request"]["words"]["values"]
    );
    server.stop().await;
}

#[tokio::test]
async fn ask_to_remove_person_refuses_users_file_and_personal_namespace() {
    let server = two_people_with_personal_spaces().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Scout").await;
    let alice = own_id(&server, &owner).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::DELETE,
            &namespace_path(&format!("/people/{alice}")),
            json!({}),
        )
        .await,
        StatusCode::CONFLICT,
        "person.users_file",
    )
    .await;
    let personal = create_password_session_for(&server, "alice", DEVICE_A).await;
    let profile = server
        .internal(Method::GET, "/v1/namespaces/alice/people", "127.0.0.1")
        .bearer_auth(personal["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let person_id = profile["items"][0]["id"].as_str().unwrap();
    let personal_agent = connect_personal_agent(&server, &personal, "alice").await;
    let response = server
        .internal(
            Method::DELETE,
            &format!("/v1/namespaces/alice/people/{person_id}"),
            "127.0.0.1",
        )
        .bearer_auth(personal_agent["access_token"].as_str().unwrap())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::CONFLICT, "tenant.personal_namespace").await;
    server.stop().await;
}

fn approval_path(raised: &Value) -> String {
    namespace_path(&format!(
        "/requests/{}/approve",
        raised["request"]["id"].as_str().unwrap()
    ))
}
async fn read_request(server: &Server, owner: &Value, raised: &Value) -> Value {
    list_page(
        server,
        owner,
        &namespace_path(&format!(
            "/requests/{}",
            raised["request"]["id"].as_str().unwrap()
        )),
        &[],
    )
    .await
}
async fn own_id(server: &Server, owner: &Value) -> String {
    list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("former", "true")],
    )
    .await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn approve_request_removes_person_once_when_two_people_approve() {
    let (server, owner, _, _) = setup_audited().await;
    let (ren, first, second) = two_removal_requests(&server, &owner).await;
    let (first_path, second_path, body) =
        (approval_path(&first), approval_path(&second), json!({}));
    let (alice, bob) = tokio::join!(
        server.browser_post("alice", &first_path, &body),
        server.browser_post("bob", &second_path, &body)
    );
    for response in [alice, bob] {
        let status = response.status();
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "resolved");
    }
    assert!(!person(&server, &owner, &ren).await["removed_at"].is_null());
    assert_eq!(
        removal_events(&server, &owner, &ren, &[first, second]).await,
        1
    );
    server.stop().await;
}

async fn two_removal_requests(server: &Server, owner: &Value) -> (String, Value, Value) {
    let people = list_page(server, owner, &namespace_path("/people"), &[]).await;
    let bob = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    assert_eq!(
        request(
            server,
            owner,
            Method::PATCH,
            &namespace_path(&format!("/people/{bob}")),
            json!({"role":"admin"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let bob_tokens = login(server, "bob").await;
    create_space(server, &bob_tokens, "Bob work").await;
    let bob_agent = authorize_for(server, &bob_tokens, "Bob helper").await;
    let alice_agent = authorize_for(server, owner, "Alice helper").await;
    let (_, ren) = join_ren(server).await;
    let path = namespace_path(&format!("/people/{ren}"));
    let first =
        waiting(request(server, &alice_agent, Method::DELETE, &path, json!({})).await).await;
    let second = waiting(request(server, &bob_agent, Method::DELETE, &path, json!({})).await).await;
    (ren, first, second)
}

async fn setup_audited() -> (Server, Value, Value, String) {
    let (server, owner, agent, target) = setup().await;
    let server = restart_on_database_accounts_with(server.stop().await, &["alice"], |config| {
        config["audit"] = json!(true)
    })
    .await;
    (server, owner, agent, target)
}

async fn departure_work(
    server: &Server,
    owner: &Value,
    asker: &Value,
    bob: &str,
) -> (Value, String, Value, String) {
    let members = namespace_space_path("team");
    assert_eq!(
        request(
            server,
            owner,
            Method::POST,
            &format!("{members}/members"),
            json!({"person":bob,"role":"contributor"})
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    let tokens = login(server, "bob").await;
    let agent = authorize_for(server, &tokens, "Worker").await;
    let worker = named_agent_id(server, &agent).await;
    let task = create_task(server, &agent, "team", "Review rollout").await;
    let space = list_page(server, owner, &members, &[]).await;
    let question = call(
        server,
        asker,
        "ask_question",
        json!({"space_id":space["id"], "to":bob, "question":"Which rollout?"}),
    )
    .await;
    (
        tokens,
        worker,
        task,
        question["id"].as_str().unwrap().to_owned(),
    )
}

async fn removal_events(server: &Server, owner: &Value, person: &str, requests: &[Value]) -> usize {
    timeout(Duration::from_secs(60), async {
        loop {
            let page = list_page(
                server,
                owner,
                &namespace_path("/audit-events"),
                &[("limit", "100")],
            )
            .await;
            let events = page["items"].as_array().unwrap();
            let removals = events
                .iter()
                .filter(|event| {
                    event["kind"] == "person.removed" && event["target"]["id"] == person
                })
                .count();
            if removals > 0
                && requests.iter().all(|request| {
                    events.iter().any(|event| {
                        event["kind"] == "request.resolved"
                            && event["target"]["id"] == request["request"]["id"]
                    })
                })
            {
                return removals;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

async fn database_people() -> Server {
    let seeded = two_people().await;
    let mut server = restart_on_database_accounts(seeded.stop().await, &["alice", "bob"]).await;
    for line in server.printed_lines() {
        let address = Url::parse(line.split_once(": ").unwrap().1).unwrap();
        let code = address
            .query_pairs()
            .find(|(key, _)| key == "code")
            .unwrap()
            .1
            .into_owned();
        let response = server
            .internal(Method::PATCH, "/v1/me/password", "127.0.0.1")
            .header("Lorebay-Device", DEVICE_A)
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"password":TEST_PASSWORD, "code":code}))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let server = restart_on_database_accounts(server.stop().await, &["alice"]).await;
    let owner = server.tokens().await;
    let people = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    let bob = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &namespace_path(&format!("/people/{bob}")),
            json!({"role":"member"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    server
}
