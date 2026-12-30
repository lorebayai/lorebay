use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::accounts::database_accounts::{
    restart_on_database_accounts, restart_on_database_accounts_with,
};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, approval, assert_problem, authorize_for, call,
    connect_personal_agent, create_password_session_for, create_password_session_ok, create_space,
    list_page, namespace_path, request, two_people, two_people_with_personal_spaces,
};

#[tokio::test]
async fn approve_request_changes_person_when_agent_asked() {
    let (server, owner, agent, bob) = setup().await;
    let name = "Robert with a name over twenty";
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"name":name, "role":"admin"}),
        )
        .await,
    )
    .await;
    assert_eq!(person(&server, &owner, &bob).await["name"], "bob");
    assert_eq!(raised["request"]["target"]["kind"], "person");
    assert_eq!(raised["request"]["target"]["id"], bob);
    let tool = call(&server, &agent, "ask_approval", json!({"operation":"change_person", "arguments":{"person":"bob", "name":name, "role":"admin"}})).await;
    assert_eq!(tool["request"]["target"]["id"], bob);
    assert_eq!(tool["outcome"], "waiting");
    let server = restart_on_database_accounts_with(server.stop().await, &["alice"], |config| {
        config["texts"]["advanced"]["name"] = json!(20);
    })
    .await;
    let refused = assert_problem(
        request(
            &server,
            &agent,
            Method::PATCH,
            &path,
            json!({"name": "x".repeat(21)}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let detail = refused["errors"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("21") && detail.contains("20"), "{refused}");
    approve(&server, &raised).await;
    let changed = person(&server, &owner, &bob).await;
    assert_eq!(changed["name"], name);
    assert_eq!(changed["role"], "admin");
    server.stop().await;
}

#[tokio::test]
async fn approve_request_removes_person_when_agent_asked() {
    let (server, owner, agent, bob) = setup().await;
    let bob_browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_token = bob_browser["access_token"].as_str().unwrap();
    let add_member = request(
        &server,
        &owner,
        Method::POST,
        &namespace_path("/spaces/team/members"),
        json!({"person": "bob", "role": "contributor"}),
    )
    .await;
    assert_eq!(add_member.status(), StatusCode::CREATED);
    let goal = server
        .internal(
            Method::POST,
            &namespace_path("/spaces/team/goals"),
            "127.0.0.1",
        )
        .bearer_auth(bob_token)
        .json(&json!({"title":"Launch FAQ","outcome":"Published","checks":[{"wording":"Reviewed"}],"due":"2099-12-31"}))
        .send()
        .await
        .unwrap();
    assert_eq!(goal.status(), StatusCode::CREATED);
    let path = namespace_path(&format!("/people/{bob}"));
    let raised = waiting(request(&server, &agent, Method::DELETE, &path, json!({})).await).await;
    let shown: Value = server
        .internal(
            Method::GET,
            &namespace_path(&format!(
                "/requests/{}",
                raised["request"]["id"].as_str().unwrap()
            )),
            "127.0.0.1",
        )
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let shown_text = shown.to_string();
    assert!(
        shown_text.contains("Goal in Team") && shown_text.contains("Launch FAQ"),
        "{shown_text}"
    );
    assert!(person(&server, &owner, &bob).await["removed_at"].is_null());
    approve(&server, &raised).await;
    assert!(!person(&server, &owner, &bob).await["removed_at"].is_null());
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
    let session = create_password_session_ok(server, DEVICE_A).await;
    let shown = namespace_path(&format!(
        "/requests/{}",
        raised["request"]["id"].as_str().unwrap()
    ));
    let mark = approval(server, &session, &shown).await;
    let response = server
        .browser_post("alice", &approval_path(raised), &mark)
        .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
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
