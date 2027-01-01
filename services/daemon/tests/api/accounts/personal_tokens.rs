use crate::helpers;
use crate::idempotency;
use crate::requests::inbox;
use crate::tasks::helpers as tasks;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{task::yield_now, time::timeout};
use uuid::Uuid;

use helpers::{
    DEVICE_A, NEWEST_VERSION, Server, assert_problem, create_password_session_ok, create_space,
    list_page, mcp_call, namespace_path, request,
};

pub(crate) async fn fresh() -> (Server, Value) {
    let server = Server::configured_with_users(
        &[
            ("alice", helpers::TEST_PASSWORD),
            ("bob", helpers::TEST_PASSWORD),
        ],
        |c| {
            c["sign_in"]["fresh_for"] = json!("15m");
            c["audit"] = json!(true);
        },
    )
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    (server, browser)
}

async fn make(server: &Server, browser: &Value, input: Value, key: &str) -> Response {
    server
        .internal(Method::POST, &namespace_path("/tokens"), "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .header("Idempotency-Key", key)
        .json(&input)
        .send()
        .await
        .unwrap()
}

pub(crate) async fn token(server: &Server, browser: &Value, input: Value) -> Value {
    let response = make(server, browser, input, &Uuid::now_v7().to_string()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

#[tokio::test]
async fn personal_token_is_shown_once_works_until_revoked_and_is_hidden_on_mcp() {
    let (server, browser) = fresh().await;
    let key = Uuid::now_v7().to_string();
    let input = json!({"name":"release-bot"});
    let response = make(&server, &browser, input.clone(), &key).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created: Value = response.json().await.unwrap();
    let bearer = created["secret"].as_str().unwrap();
    assert!(bearer.starts_with("lbt_"));
    let repeated: Value = make(&server, &browser, input, &key)
        .await
        .json()
        .await
        .unwrap();
    assert!(repeated.get("secret").is_none_or(Value::is_null));
    let credentials = json!({"access_token":bearer});
    let listed = list_page(&server, &credentials, &namespace_path("/tokens"), &[]).await;
    assert_eq!(listed["items"][0]["name"], "release-bot");
    assert_eq!(listed["items"][0]["current"], true);
    assert!(listed["items"][0].get("secret").is_none());
    assert_token_pages(&server, &credentials).await;
    assert_problem(
        server
            .json(Method::DELETE, "/v1/sign-in", json!({}), Some(bearer))
            .await,
        StatusCode::FORBIDDEN,
        "token.control",
    )
    .await;
    let response = server
        .internal(
            Method::POST,
            &namespace_path("/tokens/release-bot/revoke"),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_problem(
        server
            .json(Method::GET, "/v1/me/profile", json!({}), Some(bearer))
            .await,
        StatusCode::UNAUTHORIZED,
        "token.revoked",
    )
    .await;
    let refused = mcp_call(&server, "tools/list", NEWEST_VERSION, bearer).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert!(!refused.text().await.unwrap().contains("release-bot"));
    server.stop().await;
}

async fn assert_token_pages(server: &Server, bearer: &Value) {
    server.tokens().await;
    let path = namespace_path("/tokens");
    let first = list_page(server, bearer, &path, &[("limit", "1")]).await;
    assert_eq!(first["items"][0]["kind"], "token");
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = list_page(server, bearer, &path, &[("limit", "1"), ("cursor", cursor)]).await;
    assert_eq!(second["items"][0]["kind"], "cli_sign_in");
    assert!(second["next_cursor"].is_null());
}

#[tokio::test]
async fn personal_token_creation_requires_a_fresh_sign_in_when_window_is_zero() {
    let server = Server::configured(|config| config["sign_in"]["fresh_for"] = json!("0s")).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let response = make(
        &server,
        &browser,
        json!({"name":"stale-bot"}),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_problem(
        response,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await;
    let cli = server.tokens().await;
    let listed = list_page(&server, &cli, &namespace_path("/tokens"), &[]).await;
    assert!(
        !listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["name"] == "stale-bot")
    );
    server.stop().await;
}

#[tokio::test]
async fn personal_token_names_are_unique_until_the_token_expires() {
    let (server, browser) = fresh().await;
    token(&server, &browser, json!({"name":"release-bot"})).await;
    let response = make(
        &server,
        &browser,
        json!({"name":"release-bot"}),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_problem(response, StatusCode::CONFLICT, "token.name_taken").await;
    server.stop().await;
}

#[tokio::test]
async fn read_only_personal_token_refuses_a_write_without_creating_a_space() {
    let (server, browser) = fresh().await;
    let created = token(&server, &browser, json!({"name":"read-bot"})).await;
    let response = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":"Forbidden"}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(response, StatusCode::FORBIDDEN, "token.read_only").await;
    let cli = server.tokens().await;
    let spaces = list_page(&server, &cli, &namespace_path("/spaces"), &[]).await;
    assert!(
        !spaces["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|space| space["name"] == "Forbidden")
    );
    server.stop().await;
}

fn credentials(created: &Value) -> Value {
    json!({"access_token":created["secret"]})
}

async fn read_refused(server: &Server, bearer: &Value, path: &str, code: &str) {
    assert_problem(
        request(server, bearer, Method::GET, path, Value::Null).await,
        StatusCode::FORBIDDEN,
        code,
    )
    .await;
}

#[tokio::test]
async fn space_token_reads_its_space_and_refuses_other_spaces_and_namespace_writes() {
    let (server, browser) = fresh().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Ops").await;
    create_space(&server, &person, "Sales").await;
    let bob = helpers::login(&server, "bob").await;
    create_space(&server, &bob, "Lab").await;
    let created = token(
        &server,
        &browser,
        json!({"name":"ops-bot","can":"read-write","space":"ops"}),
    )
    .await;
    let bearer = credentials(&created);
    let path = namespace_path("/spaces");
    let own = list_page(&server, &bearer, &format!("{path}/ops"), &[]).await;
    assert_eq!(own["name"], "Ops");
    let listed = list_page(&server, &bearer, &path, &[]).await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    for outside in ["sales", "lab"] {
        read_refused(
            &server,
            &bearer,
            &format!("{path}/{outside}"),
            "token.space_only",
        )
        .await;
    }
    let response = request(
        &server,
        &bearer,
        Method::POST,
        &path,
        json!({"name":"Forbidden"}),
    )
    .await;
    assert_problem(response, StatusCode::FORBIDDEN, "token.space_only").await;
    let response = request(
        &server,
        &bearer,
        Method::POST,
        &format!("{path}/lab/join"),
        json!({}),
    )
    .await;
    assert_problem(response, StatusCode::FORBIDDEN, "token.space_only").await;
    let response = request(
        &server,
        &bearer,
        Method::POST,
        &format!("{path}/ops/join"),
        json!({}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let spaces = list_page(&server, &person, &path, &[]).await;
    assert_eq!(spaces["items"].as_array().unwrap().len(), 3);
    server.stop().await;
}

#[tokio::test]
async fn token_finding_is_a_named_claim_rather_than_the_persons_pass() {
    let (server, browser) = fresh().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let goals = namespace_path("/spaces/team/goals");
    let goal = request(&server, &person, Method::POST, &goals,
        json!({"title":"Launch","outcome":"The release is usable","due":"2099-12-31","checks":[{"wording":"It works"}]})).await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let created = token(
        &server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await;
    let bearer = credentials(&created);
    let answer = request(
        &server,
        &bearer,
        Method::POST,
        &format!("{goals}/G-1/checks/C-1/findings"),
        json!({"verdict":"pass","evidence":"https://ci.example.com/runs/1","wording_version":1}),
    )
    .await;
    assert_eq!(answer.status(), StatusCode::CREATED);
    let answer: Value = answer.json().await.unwrap();
    assert_eq!(answer["check"]["state"], "claimed_pass", "{answer}");
    assert_eq!(answer["finding"]["independent"], false);
    assert_eq!(answer["finding"]["source"]["token"]["name"], "release-bot");
    assert!(
        answer.to_string().contains("release-bot (alice's token)"),
        "{answer}"
    );
    let goal = list_page(&server, &person, &format!("{goals}/G-1"), &[]).await;
    assert_eq!(goal["checks"][0]["state"], "claimed_pass");
    assert!(
        goal["checks"][0]["state_line"]
            .as_str()
            .unwrap()
            .contains("release-bot")
    );
    server.stop().await;
}

#[tokio::test]
async fn tokens_pause_while_the_release_key_is_off() {
    let (server, browser) = fresh().await;
    let created = token(&server, &browser, json!({"name":"release-bot"})).await;
    let server = Server::restart_configured(server.stop().await, |c| {
        c["release"]["tokens"] = json!(false)
    })
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let person = server.tokens().await;
    let list = list_page(&server, &person, &namespace_path("/tokens"), &[]).await;
    assert!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["kind"] != "token")
    );
    let response = make(&server, &browser, json!({}), &Uuid::now_v7().to_string()).await;
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let response = request(
        &server,
        &person,
        Method::POST,
        &namespace_path("/tokens/release-bot/revoke"),
        json!({}),
    )
    .await;
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    let response = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn expired_token_is_refused_hidden_and_its_name_can_be_reused() {
    let (server, browser) = fresh().await;
    let created = token(&server, &browser, json!({"name":"release-bot"})).await;
    server
        .set_timestamp_by_id(
            ("personal_token", "expires_at"),
            Uuid::parse_str(created["id"].as_str().unwrap()).unwrap(),
            (chrono::Utc::now() - chrono::TimeDelta::days(1)).fixed_offset(),
        )
        .await;
    let response = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(response, StatusCode::UNAUTHORIZED, "token.expired").await;
    let person = server.tokens().await;
    let listed = list_page(&server, &person, &namespace_path("/tokens"), &[]).await;
    assert!(
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["name"] != "release-bot")
    );
    let replacement = token(&server, &browser, json!({"name":"release-bot"})).await;
    assert_ne!(replacement["id"], created["id"]);
    server.stop().await;
}

#[tokio::test]
async fn signing_out_elsewhere_ends_tokens_and_replays_the_count() {
    let (server, browser) = fresh().await;
    create_password_session_ok(&server, "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA").await;
    let created = token(&server, &browser, json!({"name":"release-bot"})).await;
    let key = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = idempotency::send(
            &server,
            &browser,
            (Method::DELETE, "/v1/me/sessions/others", &key),
            Value::Null,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let ended: Value = response.json().await.unwrap();
        assert_eq!(ended["ended"]["tokens"], 1, "{ended}");
    }
    let response = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(response, StatusCode::UNAUTHORIZED, "token.revoked").await;
    server.stop().await;
}

#[tokio::test]
async fn viewer_cannot_make_a_writing_token_and_departure_stops_a_scoped_token() {
    use helpers::{TEST_PASSWORD, TEST_USERNAME, create_password_session_for};
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |c| c["sign_in"]["fresh_for"] = json!("15m"),
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    tasks::space_member(&server, &owner, Method::POST, "viewer").await;
    let browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let refused = make(
        &server,
        &browser,
        json!({"name":"writing","space":"team","can":"read-write"}),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_problem(refused, StatusCode::FORBIDDEN, "token.viewer_read_only").await;
    let created = token(&server, &browser, json!({"name":"ops-bot","space":"team"})).await;
    let read_token = token(&server, &browser, json!({"name":"reader"})).await;
    let response = request(
        &server,
        &owner,
        Method::DELETE,
        &namespace_path("/spaces/team/members/bob"),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bob = assert_stopped(&server, &created).await;
    let inbox = inbox::wait_for_inbox_update(
        &server,
        bob["access_token"].as_str().unwrap(),
        "/v1/namespaces/team/inbox",
        |i| i.to_string().contains("ops-bot"),
    )
    .await
    .unwrap();
    let notice = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i.to_string().contains("ops-bot"))
        .unwrap();
    assert!(notice.to_string().contains("stopped"));
    assert_security_hidden(&server, &credentials(&read_token), notice).await;
    server.stop().await;
}

async fn scoped_team() -> (Server, Value, Value) {
    let (server, browser) = fresh().await;
    let person = server.tokens().await;
    let bob = helpers::login(&server, "bob").await;
    for (name, slug) in [("Ops", "ops"), ("Sales", "sales")] {
        create_space(&server, &bob, name).await;
        let response = request(
            &server,
            &bob,
            Method::POST,
            &namespace_path(&format!("/spaces/{slug}/members")),
            json!({"person":"alice","role":"contributor"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let created = token(
        &server,
        &browser,
        json!({"name":"ops-bot","can":"read-write","space":"ops"}),
    )
    .await;
    (server, person, credentials(&created))
}

#[tokio::test]
async fn token_search_and_audit_exclude_other_spaces_and_csv_is_control() {
    let (server, person, token) = scoped_team().await;
    let agent = helpers::authorize_for(&server, &person, "Worker").await;
    helpers::join_agent_in_space(&server, &person, &agent, "sales", "Worker").await;
    tasks::create(&server, &agent, "sales", "Needle work").await;
    let bob = helpers::login(&server, "bob").await;
    create_space(&server, &bob, "Needle lab").await;
    let search = namespace_path("/search");
    let own = list_page(&server, &person, &search, &[("q", "Needle")]).await;
    assert!(own.to_string().contains("Needle work"), "{own}");
    assert!(own.to_string().contains("Needle lab"), "{own}");
    let scoped = list_page(&server, &token, &search, &[("q", "Needle")]).await;
    assert!(!scoped.to_string().contains("Needle work"), "{scoped}");
    assert!(!scoped.to_string().contains("Needle lab"), "{scoped}");
    read_refused(
        &server,
        &token,
        &format!("{search}?q=Needle&space=sales"),
        "token.space_only",
    )
    .await;
    assert_inbox_scope(&server, &person, &token).await;
    let audit = namespace_path("/audit-events");
    audit_with(&server, &person, "Needle work").await;
    let scoped_audit = list_page(&server, &token, &audit, &[]).await;
    assert!(
        !scoped_audit.to_string().contains("Needle work"),
        "{scoped_audit}"
    );
    assert_eq!(scoped_audit["hidden"]["events"], 0, "{scoped_audit}");
    assert_eq!(
        scoped_audit["hidden"]["private_spaces"], 0,
        "{scoped_audit}"
    );

    let response = server
        .client
        .get(format!("{}/api{audit}", server.public_url))
        .bearer_auth(token["access_token"].as_str().unwrap())
        .header("Accept", "text/csv")
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::FORBIDDEN, "token.control").await;
    let after = list_page(&server, &person, &audit, &[("limit", "100")]).await;
    assert!(!after.to_string().contains("audit_log.exported"), "{after}");
    read_refused(
        &server,
        &token,
        &namespace_path("/inbox?space=sales"),
        "token.space_only",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn token_agent_catalog_does_not_name_memberships_or_tasks_outside_its_space() {
    let (server, person, token) = scoped_team().await;
    let agent = helpers::authorize_for(&server, &person, "Worker").await;
    helpers::join_agent_in_space(&server, &person, &agent, "sales", "Worker").await;
    let task = tasks::create(&server, &agent, "sales", "Private sales task").await;
    let path = namespace_path("/agents");
    let own = list_page(&server, &person, &path, &[]).await;
    assert!(own.to_string().contains("Sales"), "{own}");
    let scoped = list_page(&server, &token, &path, &[]).await;
    assert!(!scoped.to_string().contains("Sales"), "{scoped}");
    assert!(
        !scoped
            .to_string()
            .contains(task["task_id"].as_str().unwrap()),
        "{scoped}"
    );
    let id = own["items"][0]["id"].as_str().unwrap();
    let detail = list_page(&server, &token, &format!("{path}/{id}"), &[]).await;
    for row in [&scoped["items"][0], &detail] {
        assert_eq!(row["private_spaces"], 0, "{row}");
        assert!(row["current_task"].is_null(), "{row}");
        assert_eq!(row["status"], "idle", "{row}");
    }
    assert!(!detail.to_string().contains("Sales"), "{detail}");
    assert!(
        !detail.to_string().contains("Private sales task"),
        "{detail}"
    );
    server.stop().await;
}

#[tokio::test]
async fn personal_token_cannot_click_an_approval() {
    let (server, browser) = fresh().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = helpers::authorize_for(&server, &person, "Asker").await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let to = &people["items"][0]["id"];
    let asked = helpers::call(
        &server,
        &agent,
        "ask_approval",
        json!({"space_id":server.space_id(),"to":to,"action":"Deploy"}),
    )
    .await;
    let created = token(
        &server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await;
    let token = credentials(&created);
    let path = namespace_path(&format!("/requests/{}", asked["id"].as_str().unwrap()));
    let response = request(
        &server,
        &token,
        Method::POST,
        &format!("{path}/approve"),
        json!({}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let waiting: Value = response.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting", "{waiting}");
    let current = list_page(&server, &person, &path, &[]).await;
    assert_eq!(current["status"], "pending");
    assert!(current["resolution"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn create_token_refuses_unknown_space_with_not_found() {
    let (server, browser) = fresh().await;
    let response = make(
        &server,
        &browser,
        json!({"name":"bad-space","space":"no-such-space"}),
        &Uuid::now_v7().to_string(),
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn revoke_token_refuses_ambiguous_and_unmatched_ids_without_ending_tokens() {
    let (server, browser) = fresh().await;
    let first = token(&server, &browser, json!({"name":"first"})).await;
    let collision = token(&server, &browser, json!({"name":first["id"]})).await;
    let unmatched_id = Uuid::now_v7().to_string();
    let named = token(&server, &browser, json!({"name":unmatched_id})).await;
    let cli = server.tokens().await;
    for reference in [first["id"].as_str().unwrap(), &unmatched_id] {
        let response = request(
            &server,
            &cli,
            Method::POST,
            &namespace_path(&format!("/tokens/{reference}/revoke")),
            json!({}),
        )
        .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    for created in [&first, &collision, &named] {
        let live = request(
            &server,
            &credentials(created),
            Method::GET,
            "/v1/me/profile",
            Value::Null,
        )
        .await;
        assert_eq!(live.status(), StatusCode::OK);
    }
    let revoked = request(
        &server,
        &cli,
        Method::POST,
        &namespace_path(&format!("/tokens/{}/revoke", named["id"].as_str().unwrap())),
        json!({}),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::OK);
    let refused = request(
        &server,
        &credentials(&named),
        Method::GET,
        "/v1/me/profile",
        Value::Null,
    )
    .await;
    assert_problem(refused, StatusCode::UNAUTHORIZED, "token.revoked").await;
    server.stop().await;
}

#[tokio::test]
async fn token_cannot_bypass_sign_in_security_gate_on_session_delete() {
    let (server, browser) = fresh().await;
    let created = token(&server, &browser, json!({"name":"release-bot"})).await;
    let server = Server::restart_configured(server.stop().await, |c| {
        c["release"]["sign_in_security"] = json!(false)
    })
    .await;
    let path = format!("/v1/me/sessions/{}", created["id"].as_str().unwrap());
    let response = server
        .json(Method::DELETE, &path, json!({}), created["secret"].as_str())
        .await;
    assert_problem(
        response,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    server.stop().await;
}

pub(crate) async fn backdate_token(server: &Server, created: &Value) {
    server
        .set_timestamp_by_id(
            ("personal_token", "expires_at"),
            Uuid::parse_str(created["id"].as_str().unwrap()).unwrap(),
            (chrono::Utc::now() - chrono::TimeDelta::days(1)).fixed_offset(),
        )
        .await;
}

#[tokio::test]
async fn expired_token_stays_expired_without_notice_when_member_is_removed() {
    use helpers::{TEST_PASSWORD, TEST_USERNAME, create_password_session_for};
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |c| c["sign_in"]["fresh_for"] = json!("15m"),
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    tasks::space_member(&server, &owner, Method::POST, "contributor").await;
    let browser = create_password_session_for(&server, "bob", DEVICE_A).await;
    let created = token(
        &server,
        &browser,
        json!({"name":"stale-ops","space":"team"}),
    )
    .await;
    backdate_token(&server, &created).await;
    let removed = request(
        &server,
        &owner,
        Method::DELETE,
        &namespace_path("/spaces/team/members/bob"),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let refused = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(refused, StatusCode::UNAUTHORIZED, "token.expired").await;
    let bob = helpers::login(&server, "bob").await;
    let updates = list_page(&server, &bob, &namespace_path("/inbox"), &[]).await;
    assert!(
        !updates.to_string().contains("stale-ops"),
        "unexpected stopped notice: {updates}"
    );
    server.stop().await;
}

#[tokio::test]
async fn expired_token_stays_expired_when_removed_from_org() {
    use crate::accounts::database_accounts::{join_ren, restart_on_database_accounts_with};
    use helpers::TEST_USERNAME;
    let server = Server::start().await;
    let owner = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |c| {
        c["sign_in"]["fresh_for"] = json!("15m");
    })
    .await;
    let (browser, ren_id) = join_ren(&server).await;
    let created = token(&server, &browser, json!({"name":"stale-org"})).await;
    backdate_token(&server, &created).await;
    let removed = server
        .json(
            Method::DELETE,
            &namespace_path(&format!("/people/{ren_id}")),
            json!({"confirm":true}),
            owner["access_token"].as_str(),
        )
        .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let added = server
        .json(
            Method::POST,
            &namespace_path("/people"),
            json!({"name":"Ren"}),
            owner["access_token"].as_str(),
        )
        .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let refused = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    assert_problem(refused, StatusCode::UNAUTHORIZED, "token.expired").await;
    server.stop().await;
}

async fn assert_security_hidden(server: &Server, token: &Value, notice: &Value) {
    let path = namespace_path("/inbox");
    let page = list_page(server, token, &path, &[]).await;
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"] != notice["id"])
    );
    read_refused(
        server,
        token,
        &format!("{path}/{}", notice["id"].as_str().unwrap()),
        "inbox.security_token",
    )
    .await;
}

async fn assert_stopped(server: &Server, created: &Value) -> Value {
    let bob = helpers::login(server, "bob").await;
    let list = list_page(server, &bob, &namespace_path("/tokens"), &[]).await;
    assert_eq!(
        list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "ops-bot")
            .unwrap()["reason"],
        "stopped: you left Team",
        "{list}"
    );
    let response = server
        .json(
            Method::GET,
            "/v1/me/profile",
            json!({}),
            created["secret"].as_str(),
        )
        .await;
    let problem = assert_problem(response, StatusCode::UNAUTHORIZED, "token.stopped").await;
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("stopped: you left Team")
    );
    bob
}

pub(crate) async fn audit_with(server: &Server, person: &Value, words: &str) -> Value {
    timeout(Duration::from_secs(60), async {
        loop {
            let page = list_page(
                server,
                person,
                &namespace_path("/audit-events"),
                &[("limit", "100")],
            )
            .await;
            if page.to_string().contains(words) {
                return page;
            }
            yield_now().await;
        }
    })
    .await
    .unwrap()
}

async fn assert_inbox_scope(server: &Server, person: &Value, token: &Value) {
    let path = namespace_path("/inbox");
    for slug in ["ops", "sales"] {
        inbox::wait_for_inbox_update(
            server,
            person["access_token"].as_str().unwrap(),
            &path,
            |item| item["space"]["slug"] == slug,
        )
        .await
        .unwrap();
    }
    let scoped = list_page(server, token, &path, &[]).await;
    let items = scoped["items"].as_array().unwrap();
    assert!(
        items.iter().any(|item| item["space"]["slug"] == "ops"),
        "{scoped}"
    );
    assert!(
        items.iter().all(|item| item["space"]["slug"] == "ops"),
        "{scoped}"
    );
}

async fn seed_sales_agent_requests() -> (Server, Value, Value, String) {
    let (server, person, token) = scoped_team().await;
    let agent = helpers::authorize_for(&server, &person, "Worker").await;
    helpers::join_agent_in_space(&server, &person, &agent, "sales", "Worker").await;
    let task = tasks::create(&server, &agent, "sales", "Sales task").await;
    let sales = list_page(&server, &person, &namespace_path("/spaces/sales"), &[]).await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["username"] == "alice")
        .unwrap()["id"];
    for (q, resolve) in [("Still waiting?", false), ("Already answered?", true)] {
        let asked = helpers::call(
            &server,
            &agent,
            "ask_question",
            json!({"space_id":sales["id"],"task_id":task["task_id"],"to":to,"question":q}),
        )
        .await;
        if resolve {
            let p = namespace_path(&format!(
                "/requests/{}/answer",
                asked["id"].as_str().unwrap()
            ));
            let answered = request(&server, &person, Method::POST, &p, json!({"text":"Yes"})).await;
            assert_eq!(answered.status(), StatusCode::OK);
        }
    }
    let agents = list_page(
        &server,
        &token,
        &namespace_path("/agents"),
        &[("all", "true")],
    )
    .await;
    let id = agents["items"][0]["id"].as_str().unwrap().to_owned();
    (server, person, token, id)
}

#[tokio::test]
async fn space_token_narrows_agent_waiting_and_resolved_requests() {
    let (server, _person, token, id) = seed_sales_agent_requests().await;
    let agents = list_page(
        &server,
        &token,
        &namespace_path("/agents"),
        &[("all", "true")],
    )
    .await;
    assert_eq!(agents["resolved_requests"]["private_spaces"], 0, "{agents}");
    assert!(
        agents["resolved_requests"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let detail = list_page(
        &server,
        &token,
        &namespace_path(&format!("/agents/{id}")),
        &[],
    )
    .await;
    assert!(detail["waiting"].as_array().unwrap().is_empty(), "{detail}");
    server.stop().await;
}

#[tokio::test]
async fn space_token_narrows_agent_prompts_and_run_spaces() {
    let (server, person, token, id) = seed_sales_agent_requests().await;
    let prompt_path = namespace_path(&format!("/agents/{id}/prompt"));
    let stop = list_page(&server, &token, &prompt_path, &[("kind", "stop")]).await;
    assert!(!stop["prompt"].as_str().unwrap().contains("T-1"), "{stop}");
    let follow = list_page(&server, &token, &prompt_path, &[("kind", "follow_up")]).await;
    assert!(
        !follow["prompt"].as_str().unwrap().contains("Sales"),
        "{follow}"
    );
    let rename = list_page(
        &server,
        &token,
        &prompt_path,
        &[("kind", "rename"), ("name", "Worker2")],
    )
    .await;
    let ops_prompt = list_page(
        &server,
        &person,
        &namespace_path("/spaces/ops/join-prompt"),
        &[("tool", "other")],
    )
    .await;
    let sales_prompt = list_page(
        &server,
        &person,
        &namespace_path("/spaces/sales/join-prompt"),
        &[("tool", "other")],
    )
    .await;
    assert!(
        rename["prompt"]
            .as_str()
            .unwrap()
            .contains(ops_prompt["join_code"].as_str().unwrap()),
        "{rename}"
    );
    assert!(
        !rename["prompt"]
            .as_str()
            .unwrap()
            .contains(sales_prompt["join_code"].as_str().unwrap()),
        "{rename}"
    );
    server.stop().await;
}

async fn removed_sales_notice_code(server: &Server, browser: &Value) -> String {
    let bob = helpers::login(server, "bob").await;
    create_space(server, &bob, "Sales").await;
    let add = request(
        server,
        &bob,
        Method::POST,
        &namespace_path("/spaces/sales/members"),
        json!({"person":"alice","role":"contributor"}),
    )
    .await;
    assert_eq!(add.status(), StatusCode::CREATED);
    token(server, browser, json!({"name":"sales-bot","space":"sales"})).await;
    let del = request(
        server,
        &bob,
        Method::DELETE,
        &namespace_path("/spaces/sales/members/alice"),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(del.status(), StatusCode::OK);
    let bearer = browser["access_token"].as_str().unwrap();
    let inbox = inbox::wait_for_inbox_update(server, bearer, &namespace_path("/inbox"), |i| {
        i.to_string().contains("sales-bot")
    })
    .await
    .unwrap();
    inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i.to_string().contains("sales-bot"))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn personal_ops_token(server: &Server, browser: &Value) -> (String, Value) {
    let bearer = browser["access_token"].as_str().unwrap();
    let namespaces: Value = server
        .internal(Method::GET, "/v1/namespaces", "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let personal = namespaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "personal")
        .unwrap()["slug"]
        .as_str()
        .unwrap();
    let other_ns = format!("/v1/namespaces/{personal}");
    let created = server
        .internal(Method::POST, &format!("{other_ns}/spaces"), "127.0.0.1")
        .bearer_auth(bearer)
        .json(&json!({"name":"Ops"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let ops: Value = server
        .internal(Method::POST, &format!("{other_ns}/tokens"), "127.0.0.1")
        .bearer_auth(bearer)
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"name":"ops-bot","space":"ops"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    (other_ns, ops)
}

#[tokio::test]
async fn space_token_hides_security_notice_from_another_namespace_as_not_found() {
    let server = Server::configured_with_users(
        &[
            (helpers::TEST_USERNAME, helpers::TEST_PASSWORD),
            ("bob", helpers::TEST_PASSWORD),
        ],
        |c| {
            c["sign_in"]["fresh_for"] = json!("15m");
            c["release"]["personal_spaces"] = json!(true);
        },
    )
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let code = removed_sales_notice_code(&server, &browser).await;
    let (other_ns, ops) = personal_ops_token(&server, &browser).await;
    let response = request(
        &server,
        &credentials(&ops),
        Method::GET,
        &format!("{other_ns}/inbox/{code}"),
        Value::Null,
    )
    .await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn personal_token_reads_profile_and_refuses_profile_change() {
    let (server, browser) = fresh().await;
    let created = token(
        &server,
        &browser,
        json!({"name":"profile-bot","can":"read-write"}),
    )
    .await;
    let bearer = credentials(&created);
    let before = request(&server, &bearer, Method::GET, "/v1/me/profile", Value::Null).await;
    assert_eq!(before.status(), StatusCode::OK);
    let before: Value = before.json().await.unwrap();
    assert_eq!(before["username"], helpers::TEST_USERNAME);
    let refused = idempotency::send(
        &server,
        &bearer,
        (Method::PATCH, "/v1/me/profile", &Uuid::now_v7().to_string()),
        json!({"name":"Changed","time_zone":"Europe/Berlin"}),
    )
    .await;
    let problem = assert_problem(refused, StatusCode::FORBIDDEN, "token.control").await;
    assert_eq!(problem["exit_code"], 1);
    let after = request(&server, &bearer, Method::GET, "/v1/me/profile", Value::Null).await;
    assert_eq!(after.status(), StatusCode::OK);
    assert_eq!(after.json::<Value>().await.unwrap(), before);
    server.stop().await;
}
