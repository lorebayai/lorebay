use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::authorization::read_request;
use crate::helpers::{
    AuthorizedAgent, REDIRECT_URI, Server, Settings, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME,
    agent_path, agents_path, assert_problem, authorize_for, authorize_for_client,
    authorize_for_client_with, create_space, decode_claims, list_page, list_response, login,
    named_agent_id, namespace_path, two_people, walk,
};

#[tokio::test]
async fn list_agents_returns_own_agents_only() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let (shared, alice_only, bob_only) = register_own_agent_clients(&server).await;
    authorize_for_client_with(&server, &shared, &alice, REDIRECT_URI, None).await;
    authorize_for_client_with(
        &server,
        &alice_only,
        &alice,
        "https://chatgpt.com/callback",
        Some(false),
    )
    .await;
    authorize_for_client_with(&server, &shared, &bob, REDIRECT_URI, None).await;
    authorize_for_client(&server, &bob_only, &bob).await;
    for (person, expected) in [
        (&alice, json!(["Alice only", "Shared name"])),
        (&bob, json!(["Bob only", "Shared name"])),
    ] {
        let page = list_page(&server, person, &agents_path(), &[]).await;
        assert_eq!(names(&page), expected);
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
        for agent in page["items"].as_array().unwrap() {
            assert_listed_agent_metadata(agent, (&shared, &alice_only, &bob_only));
        }
    }
    assert_retained_agent_order(&server, &alice).await;
    assert_problem(
        server
            .json(Method::GET, &agents_path(), Value::Null, None)
            .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert_problem(
        revoke(&server, "Alice only", None).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    server.stop().await;
}

async fn register_own_agent_clients(server: &Server) -> (String, String, String) {
    let shared = server
        .register_client_with(json!({
            "client_name": "Shared name",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "software_id": "claude-code",
            "software_version": "2.1.0",
            "software_statement": "eyJhbGciOiJFUzI1NiJ9.e30.sig",
            "posts": true
        }))
        .await;
    let alice_only = server
        .register_client_with(json!({
            "client_name": "Alice only",
            "redirect_uris": ["https://chatgpt.com/callback"],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "software_id": "chatgpt",
            "software_version": "2026.1"
        }))
        .await;
    let bob_only = server.register_client("Bob only").await;
    (shared, alice_only, bob_only)
}

fn assert_listed_agent_metadata(agent: &Value, (shared, alice_only, bob_only): (&str, &str, &str)) {
    assert_eq!(agent.as_object().unwrap().len(), 8);
    let (expected_client, expected_tool, expected_vendor, expected_posts, expected_source) =
        match agent["name"].as_str().unwrap() {
            "Shared name" => (
                shared,
                json!({"name": "Shared name", "software_id": "claude-code", "version": "2.1.0"}),
                json!({"code": "claude", "name": "Claude", "strength": "declared"}),
                true,
                "tool",
            ),
            "Alice only" => (
                alice_only,
                json!({"name": "Alice only", "software_id": "chatgpt", "version": "2026.1"}),
                json!({"code": "chatgpt", "name": "ChatGPT", "strength": "verified"}),
                false,
                "person",
            ),
            "Bob only" => (
                bob_only,
                json!({"name": "Bob only", "software_id": null, "version": null}),
                json!({"code": null, "name": "Bob only", "strength": "self_described"}),
                false,
                "person",
            ),
            name => panic!("unexpected agent {name}"),
        };
    assert!(agent["id"].is_string());
    assert_eq!(agent["state"], "connected");
    let connection = &agent["sign_ins"][0];
    assert_eq!(connection["client_id"], *expected_client);
    assert_eq!(connection["tool"], expected_tool);
    assert_eq!(connection["vendor"], expected_vendor);
    assert_eq!(connection["posts"], expected_posts);
    assert_eq!(connection["posts_set_by"], expected_source);
    assert!(connection["created_at"].is_string());
}

#[tokio::test]
async fn list_agents_returns_next_page_when_cursor_is_given() {
    let server = Server::configured_with_users(
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["identity"]["registration_rate_limit"] = json!(200);
            config["identity"]["agent_sign_in_limit"] = json!(200);
            config["identity"]["agent_sign_in_rate_limit"] = json!(200);
        },
    )
    .await;
    let person = server.tokens().await;
    seed_agents(&server, &person).await;
    let expected: Vec<_> = (0..101).map(|i| format!("Agent-{i:03}")).collect();
    let first = list_page(&server, &person, &agents_path(), &[]).await;
    assert_eq!(names(&first), json!(&expected[..25]));
    let cursor = first["next_cursor"].as_str().unwrap();
    assert!(!cursor.contains("Agent-024"));
    let second = list_page(&server, &person, &agents_path(), &[("cursor", cursor)]).await;
    assert_eq!(names(&second), json!(&expected[25..50]));
    let largest = list_page(&server, &person, &agents_path(), &[("limit", "100")]).await;
    assert_eq!(names(&largest), json!(&expected[..100]));
    let cursor = largest["next_cursor"].as_str().unwrap();
    let last = list_page(&server, &person, &agents_path(), &[("cursor", cursor)]).await;
    assert_eq!(names(&last), json!(&expected[100..]));
    assert_eq!(last.get("next_cursor"), Some(&Value::Null));
    assert_eq!(
        walk(&server, &person, &agents_path(), "17", 101)
            .await
            .into_iter()
            .map(|agent| agent["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        revoke(&server, "Agent-024", person["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    let after_deleted = list_page(
        &server,
        &person,
        &agents_path(),
        &[("cursor", first["next_cursor"].as_str().unwrap())],
    )
    .await;
    assert_eq!(names(&after_deleted), json!(&expected[25..50]));
    let bob = login(&server, "bob").await;
    assert_invalid_page(&server, &bob, &[("cursor", cursor)], "cursor").await;
    assert_invalid_agent_cursors(&server, &person).await;
    assert_sign_in_cursors(&server, &person, &bob).await;
    server.stop().await;
}

async fn assert_invalid_agent_cursors(server: &Server, person: &Value) {
    for size in [
        "0",
        "101",
        "18446744073709551615",
        "text",
        "-1",
        "18446744073709551616",
    ] {
        assert_invalid_page(server, person, &[("limit", size)], "limit").await;
    }
    for cursor in ["", "not-a-cursor", "YWdlbnRzLXYx"] {
        assert_invalid_page(server, person, &[("cursor", cursor)], "cursor").await;
    }
}

async fn assert_sign_in_cursors(server: &Server, person: &Value, bob: &Value) {
    let sign_ins_path = namespace_path("/sign-ins");
    let first = list_page(server, person, &sign_ins_path, &[("limit", "1")]).await;
    let first_items = first["items"].as_array().unwrap();
    assert_eq!(first_items.len(), 1);
    let cursor = first["next_cursor"].as_str().unwrap();
    let rest = list_page(
        server,
        person,
        &sign_ins_path,
        &[("limit", "100"), ("cursor", cursor)],
    )
    .await;
    let rest_items = rest["items"].as_array().unwrap();
    assert_eq!(rest_items.len(), 100);
    assert_eq!(rest.get("next_cursor"), Some(&Value::Null));
    let ids: Vec<Uuid> = first_items
        .iter()
        .chain(rest_items.iter())
        .map(|item| {
            let raw = item["id"].as_str().unwrap();
            let id = Uuid::parse_str(raw).unwrap();
            assert_eq!(raw, id.to_string());
            id
        })
        .collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    for (caller, bad_cursor) in [(bob, cursor), (person, "YWdlbnRzLXYx")] {
        let error = assert_problem(
            list_response(&sign_ins_path, server, caller, &[("cursor", bad_cursor)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], "cursor");
    }
}

#[tokio::test]
async fn disconnect_agent_ends_agent_sign_in() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let people = list_page(&server, &person, &namespace_path("/people"), &[]).await;
    let sponsor_id = people["items"][0]["id"].as_str().unwrap();
    let sponsor_name = TEST_USERNAME;
    let org = "Team";
    let name = "Build agent / home? #+%";
    let agent = server.authorize_agent(name).await;
    assert_eq!(agent.tokens["expires_in"], 900);
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    assert_agent_not_found(revoke(&server, "Unknown agent", person["access_token"].as_str()).await)
        .await;
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!([name])
    );
    let response = revoke(&server, name, person["access_token"].as_str()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    assert_eq!(body["agent"]["state"], "disconnected");
    assert!(body["agent"]["sign_ins"].is_array());
    let refused = assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_invalid_refresh(&server, &agent).await;
    let retained = list_page(&server, &person, &agents_path(), &[]).await;
    assert_eq!(names(&retained), json!([name]));
    let listed = &retained["items"][0];
    assert_eq!(listed["state"], "disconnected");
    assert_eq!(listed["disconnected"]["actor"], sponsor_id);
    assert_eq!(listed["disconnected"]["reason"], "disconnected");
    let ended_at = listed["sign_ins"][0]["ending"]["at"].as_str().unwrap();
    let ended_at = DateTime::parse_from_rfc3339(ended_at)
        .unwrap()
        .with_timezone(&Utc);
    let time = ended_at.format("%H:%M UTC");
    let detail = format!(
        "{sponsor_name} disconnected {name} from {org} at {time}. To come back, \
         {sponsor_name} reconnects Lorebay in this tool, then pastes a join prompt."
    );
    assert_eq!(refused["detail"], detail);
    assert_eq!(
        revoke(&server, name, person["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    assert_reauthorized_agent(&server, &person, &agent, name).await;
    server.stop().await;
}

#[tokio::test]
async fn disconnect_agent_fails_when_name_is_not_utf8() {
    let server = Server::start().await;
    let person = server.tokens().await;
    server.authorize_agent("Build agent").await;
    let response = server
        .json(
            Method::POST,
            &format!("{}/disconnect", agent_path("%FF")),
            json!({"confirm":true}),
            person["access_token"].as_str(),
        )
        .await;
    assert_agent_not_found(response).await;
    let sp = create_space(&server, &person, "S", "S").await;
    let sid = sp["id"].as_str().unwrap();
    let tok = person["access_token"].as_str();
    for id in ["not-a-uuid", "00000000000000000000000000000001"] {
        let rm = namespace_path(&format!("/spaces/{sid}/agents/{id}"));
        let si = namespace_path(&format!("/sign-ins/{id}/disconnect"));
        let ad = format!("{}/disconnect", agent_path(id));
        for c in [false, true] {
            let (b, sb) = (
                json!({"confirm": c}),
                json!({"confirm": c, "sponsor": "alice"}),
            );
            assert_agent_not_found(server.json(Method::POST, &ad, sb.clone(), tok).await).await;
            assert_agent_not_found(server.json(Method::POST, &si, b.clone(), tok).await).await;
            assert_agent_not_found(server.json(Method::DELETE, &rm, b, tok).await).await;
            assert_agent_not_found(server.json(Method::DELETE, &rm, sb, tok).await).await;
        }
    }
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    assert_eq!(
        revoke(&server, "Build agent", person["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK,
    );
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    server.stop().await;
}

#[tokio::test]
async fn disconnect_agent_fails_when_agent_belongs_to_another_person() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let agent = server.authorize_agent("Alice only").await;
    let other_body =
        assert_agent_not_found(revoke(&server, "Alice only", bob["access_token"].as_str()).await)
            .await;
    assert_eq!(
        names(&list_page(&server, &alice, &agents_path(), &[]).await),
        json!(["Alice only"])
    );
    assert_eq!(
        names(&list_page(&server, &bob, &agents_path(), &[]).await),
        json!([])
    );
    let response = server
        .refresh_oauth(
            &agent.client_id,
            agent.tokens["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let tokens = response.json::<Value>().await.unwrap();
    assert_ne!(tokens["refresh_token"], agent.tokens["refresh_token"]);
    assert_contract_person_required(list_response(&agents_path(), &server, &tokens, &[]).await)
        .await;
    assert_eq!(
        revoke(&server, "Alice only", alice["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    let unknown_body =
        assert_agent_not_found(revoke(&server, "Alice only", bob["access_token"].as_str()).await)
            .await;
    assert_eq!(other_body, unknown_body);
    assert_admin_agent_control(&server, &alice, &bob).await;
    server.stop().await;
}

#[tokio::test]
async fn list_agents_fails_when_caller_is_agent() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let agent = server.authorize_agent("Build agent").await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    assert_contract_person_required(
        revoke(
            &server,
            "Build agent",
            agent.tokens["access_token"].as_str(),
        )
        .await,
    )
    .await;
    let input = json!({"client_id": agent.client_id, "redirect_uri": REDIRECT_URI,
        "response_type": "code", "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256"});
    assert_contract_person_required(
        read_request(&server, input.clone(), Some(&agent.tokens)).await,
    )
    .await;
    assert_contract_person_required(
        server
            .internal(Method::POST, "/v1/namespaces/team/sign-ins", "127.0.0.1")
            .bearer_auth(agent.tokens["access_token"].as_str().unwrap())
            .json(&json!({"request": input, "decision": "connect", "posts": false}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_contract_person_required(server.log_out(agent.tokens["access_token"].as_str()).await)
        .await;
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_agents_retains_history_when_connection_has_expired() {
    let disconnect_days = 60;
    let server = Server::configured(|config| {
        config["credential_cleanup_interval_seconds"] = json!(1);
        config["timers"]["sign_in_disconnect"] = json!(format!("{disconnect_days}d"));
    })
    .await;
    let person = server.tokens().await;
    let agent = server.authorize_agent("Build agent").await;
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    server
        .expire_oauth_credential("agent_sign_in", "last_used_at")
        .await;
    timeout(TEST_TIMEOUT, async {
        loop {
            let page = list_page(&server, &person, &agents_path(), &[]).await;
            if page["items"][0]["sign_ins"][0]["ending"].is_object() {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let refused = assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_eq!(
        refused["detail"],
        format!(
            "This tool went unused for {disconnect_days} days, so Lorebay disconnected it. \
             Ask {TEST_USERNAME} to reconnect it; nothing you do is recorded in Lorebay until then."
        )
    );
    assert_invalid_refresh(&server, &agent).await;
    let replacement = authorize_for_client(&server, &agent.client_id, &person).await;
    assert_ne!(
        replacement.tokens["access_token"],
        agent.tokens["access_token"]
    );
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    assert_contract_person_required(
        list_response(&agents_path(), &server, &replacement.tokens, &[]).await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn call_web_api_fails_when_agent_sign_in_has_expired() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let agent = server.authorize_agent("Build agent").await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    server
        .expire_oauth_credential("agent_sign_in", "refresh_expires_at")
        .await;
    assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    server.stop().await;
}

#[tokio::test]
async fn call_web_api_fails_when_agent_access_token_is_invalid() {
    let server =
        Server::start_with_settings(Settings::builder().access_seconds(2_u64).build()).await;
    let agent = server.authorize_agent("Build agent").await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    let access = agent.tokens["access_token"].as_str().unwrap();
    let (claims, signature) = access.rsplit_once('.').unwrap();
    let first = if signature.starts_with('A') { "B" } else { "A" };
    let forged = format!("{claims}.{first}{}", &signature[1..]);
    assert_problem(
        server
            .json(Method::GET, &agents_path(), Value::Null, Some(&forged))
            .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    // Refreshed tokens need the default lifetime to stay valid for the final call on slow runners.
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    sleep(Duration::from_secs(3)).await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    let response = server
        .refresh_oauth(
            &agent.client_id,
            agent.tokens["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let refreshed = response.json::<Value>().await.unwrap();
    assert_contract_person_required(list_response(&agents_path(), &server, &refreshed, &[]).await)
        .await;
    server.stop().await;
}

#[tokio::test]
async fn call_web_api_fails_when_agent_account_was_removed() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    let removed = assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_eq!(
        removed["detail"],
        "alice was removed from Team. Build agent can't work there now; a Server admin can add alice back."
    );
    assert_invalid_refresh(&server, &agent).await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let person = server.tokens().await;
    assert_eq!(
        names(&list_page(&server, &person, &agents_path(), &[]).await),
        json!(["Build agent"])
    );
    assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    server.stop().await;
}

const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

async fn seed_agents(server: &Server, person: &Value) {
    for i in (0..101).rev() {
        let client = server.register_client(&format!("Agent-{i:03}")).await;
        authorize_for_client(server, &client, person).await;
    }
}

async fn revoke(server: &Server, name: &str, token: Option<&str>) -> Response {
    let owner = server.tokens().await;
    let page = list_page(server, &owner, &agents_path(), &[]).await;
    let id = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .and_then(|row| row["id"].as_str())
        .unwrap_or(name);
    let mut url = Url::parse(&format!("{}{}", server.api_base(), agents_path())).unwrap();
    url.path_segments_mut().unwrap().push(id).push("disconnect");
    let mut request = server.client.post(url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    request.json(&json!({"confirm":true})).send().await.unwrap()
}

fn names(page: &Value) -> Value {
    json!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|agent| agent["name"].clone())
            .collect::<Vec<_>>()
    )
}

async fn assert_agent_not_found(response: Response) -> Value {
    let body = assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "Not found",
            "status": 404,
            "code": "not_found.generic",
            "detail": "It doesn't exist or you don't have access.",
            "exit_code": 4
        })
    );
    body
}

async fn assert_contract_person_required(response: Response) {
    let body = assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    assert_eq!(
        body,
        json!({
            "type": "about:blank",
            "title": "People only",
            "status": 403,
            "code": "caller.person_only",
            "detail": "A person is required",
            "exit_code": 1
        })
    );
}

async fn assert_invalid_page(server: &Server, tokens: &Value, query: &[(&str, &str)], field: &str) {
    let body = assert_problem(
        list_response(&agents_path(), server, tokens, query).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let (code, detail) = if field == "limit" {
        ("out_of_range", "Send a limit from 1 to 100.")
    } else {
        ("invalid", "Send a cursor this list returned.")
    };
    assert_eq!(
        body["errors"],
        json!([{"field": field, "code": code, "detail": detail}])
    );
}

async fn assert_invalid_refresh(server: &Server, agent: &AuthorizedAgent) {
    let response = server
        .refresh_oauth(
            &agent.client_id,
            agent.tokens["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"],
        "invalid_grant"
    );
}

async fn assert_reauthorized_agent(
    server: &Server,
    person: &Value,
    revoked: &AuthorizedAgent,
    name: &str,
) {
    let replacement = authorize_for_client(server, &revoked.client_id, person).await;
    assert_ne!(
        replacement.tokens["access_token"],
        revoked.tokens["access_token"]
    );
    assert_ne!(
        replacement.tokens["refresh_token"],
        revoked.tokens["refresh_token"]
    );
    assert_eq!(
        names(&list_page(server, person, &agents_path(), &[]).await),
        json!([name])
    );
    assert_contract_person_required(
        list_response(&agents_path(), server, &replacement.tokens, &[]).await,
    )
    .await;
    let response = server
        .refresh_oauth(
            &replacement.client_id,
            replacement.tokens["refresh_token"].as_str().unwrap(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let refreshed = response.json::<Value>().await.unwrap();
    let refreshed_token = refreshed["refresh_token"].as_str().unwrap();
    assert!(!refreshed_token.is_empty());
    assert_ne!(
        refreshed_token,
        replacement.tokens["refresh_token"].as_str().unwrap()
    );
    assert_contract_person_required(list_response(&agents_path(), server, &refreshed, &[]).await)
        .await;
    assert_problem(
        list_response(&agents_path(), server, &revoked.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_invalid_refresh(server, revoked).await;
}

async fn assert_retained_agent_order(server: &Server, person: &Value) {
    use chrono::{TimeDelta, Utc};
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    use uuid::Uuid;
    authorize_for(server, person, "Zulu live").await;
    let aged = authorize_for(server, person, "Ancient agent").await;
    let id = named_agent_id(server, &aged).await;
    for name in ["Alice only", "Ancient agent"] {
        let response = revoke(server, name, person["access_token"].as_str()).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["agent"]["state"],
            "disconnected"
        );
    }
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("agent"))
                .value(
                    Alias::new("disconnected_at"),
                    Utc::now() - TimeDelta::days(31),
                )
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(&id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    let first = list_page(server, person, &agents_path(), &[("limit", "2")]).await;
    assert_eq!(names(&first), json!(["Shared name", "Zulu live"]));
    let next = list_page(
        server,
        person,
        &agents_path(),
        &[
            ("limit", "2"),
            ("cursor", first["next_cursor"].as_str().unwrap()),
        ],
    )
    .await;
    assert_eq!(names(&next), json!(["Alice only"]));
    assert_eq!(next["next_cursor"], Value::Null);
}

async fn assert_admin_agent_control(server: &Server, alice: &Value, bob: &Value) {
    let tokens = authorize_for(server, alice, "Alice's worker").await;
    let id = named_agent_id(server, &tokens).await;
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    let refused = assert_problem(
        server
            .json(
                Method::POST,
                &path,
                json!({"confirm":true,"sponsor":"alice"}),
                bob["access_token"].as_str(),
            )
            .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        refused["detail"],
        "Only alice or a Server admin can disconnect Alice's worker."
    );
    grant_org_admin(server, alice).await;
    let tokens = authorize_for(server, bob, "Bob's worker").await;
    let id = named_agent_id(server, &tokens).await;
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    for _ in 0..2 {
        let answer = server
            .json(
                Method::POST,
                &path,
                json!({"confirm":true,"sponsor":"bob"}),
                alice["access_token"].as_str(),
            )
            .await;
        assert_eq!(answer.status(), StatusCode::OK);
        let answer = answer.json::<Value>().await.unwrap();
        assert_eq!(answer["outcome"], "done");
        assert_eq!(answer["agent"]["state"], "disconnected");
        assert_eq!(answer["agent"]["id"], id);
    }
}

async fn grant_org_admin(server: &Server, person: &Value) {
    use sea_orm::ConnectionTrait;
    use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
    use uuid::Uuid;
    let people = list_page(server, person, &namespace_path("/people"), &[]).await;
    let id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    // The Users file fixture provisions no org admin, so this role cannot be granted through its API.
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("account_person"))
                .value(Alias::new("role"), "admin")
                .and_where(Expr::col(Alias::new("person_id")).eq(Uuid::parse_str(id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

#[tokio::test]
async fn sign_in_retention_hides_expires_replays_disconnect_and_sweeps_via_restart() {
    let server = Server::configured(|config| {
        config["timers"]["sign_in_retention"] = json!("1h");
        config["identity"]["access_token_lifetime_seconds"] = json!(7_200);
    })
    .await;
    let person = server.tokens().await;
    let (alpha_id, s_exp, s_yng, replay_key) =
        seed_daemon_retention_sign_ins(&server, &person).await;
    assert_pre_sweep_retention_api(
        &server,
        &person,
        (&alpha_id, &s_exp.0, &s_yng),
        &replay_key,
        &s_exp.1,
    )
    .await;
    let dir = server.stop().await;
    let mut server = Server::restart_configured(dir, |config| {
        config["timers"]["sign_in_retention"] = json!("1h");
        config["identity"]["access_token_lifetime_seconds"] = json!(7_200);
    })
    .await;
    server
        .wait_for_worker_event("retention sweep finished")
        .await;
    let dir = server.stop().await;
    let server = Server::restart_configured(dir, |config| {
        config["timers"]["sign_in_retention"] = json!("3650d");
    })
    .await;
    assert_post_sweep_retention_api(&server, &person, (&alpha_id, &s_exp.0, &s_yng), &replay_key)
        .await;
    server.stop().await;
}

async fn seed_daemon_retention_sign_ins(
    server: &Server,
    person: &Value,
) -> (String, (String, Value), String, String) {
    let shared = server.register_client("RetShared").await;
    let s_exp_tok = authorize_for_client(server, &shared, person).await.tokens;
    let alpha_id = named_agent_id(server, &s_exp_tok).await;
    let _live_tok = authorize_for_client(server, &shared, person).await.tokens;
    let younger_tok = authorize_for(server, person, "RetYounger").await;
    let sid_exp = decode_claims(s_exp_tok["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let sid_yng = decode_claims(younger_tok["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let replay_key = Uuid::now_v7().to_string();
    let dc_exp = disconnect_with_key(server, person, &sid_exp, &replay_key).await;
    assert_eq!(dc_exp.status(), StatusCode::OK);
    let dc_yng = revoke(server, "RetYounger", person["access_token"].as_str()).await;
    assert_eq!(dc_yng.status(), StatusCode::OK);
    server
        .set_timestamp_by_id(
            ("agent_sign_in", "ended_at"),
            Uuid::parse_str(&sid_exp).unwrap(),
            (Utc::now() - TimeDelta::hours(2)).fixed_offset(),
        )
        .await;
    server
        .set_timestamp_by_id(
            ("agent_sign_in", "ended_at"),
            Uuid::parse_str(&sid_yng).unwrap(),
            (Utc::now() - TimeDelta::minutes(10)).fixed_offset(),
        )
        .await;
    (alpha_id, (sid_exp, s_exp_tok), sid_yng, replay_key)
}

async fn disconnect_with_key(server: &Server, person: &Value, sid: &str, key: &str) -> Response {
    server
        .client
        .post(format!(
            "{}{}",
            server.api_base(),
            namespace_path(&format!("/sign-ins/{sid}/disconnect"))
        ))
        .bearer_auth(person["access_token"].as_str().unwrap())
        .header("idempotency-key", key)
        .json(&json!({"confirm": true}))
        .send()
        .await
        .unwrap()
}

async fn assert_pre_sweep_retention_api(
    server: &Server,
    person: &Value,
    (alpha_id, sid_exp, sid_yng): (&str, &str, &str),
    replay_key: &str,
    exp_tok: &Value,
) {
    let all = walk(server, person, &namespace_path("/sign-ins"), "1", 50).await;
    let ids: Vec<_> = all.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert!(!ids.contains(&sid_exp));
    assert!(ids.contains(&sid_yng));
    assert_problem(
        server
            .json(
                Method::GET,
                &namespace_path(&format!("/sign-ins/{sid_exp}")),
                Value::Null,
                person["access_token"].as_str(),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        server
            .json(
                Method::GET,
                &namespace_path("/session-start"),
                Value::Null,
                exp_tok["access_token"].as_str(),
            )
            .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    assert_problem(
        disconnect_with_key(server, person, sid_exp, &Uuid::now_v7().to_string()).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let replayed = disconnect_with_key(server, person, sid_exp, replay_key).await;
    assert_eq!(replayed.status(), StatusCode::OK);
    let agent = server
        .json(
            Method::GET,
            &namespace_path(&format!("/agents/{alpha_id}")),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        !agent["sign_ins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == sid_exp)
    );
}

async fn assert_post_sweep_retention_api(
    server: &Server,
    person: &Value,
    (alpha_id, sid_exp, sid_yng): (&str, &str, &str),
    replay_key: &str,
) {
    assert_problem(
        server
            .json(
                Method::GET,
                &namespace_path(&format!("/sign-ins/{sid_exp}")),
                Value::Null,
                person["access_token"].as_str(),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        server
            .json(
                Method::GET,
                &namespace_path(&format!("/sign-ins/{sid_yng}")),
                Value::Null,
                person["access_token"].as_str()
            )
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        server
            .json(
                Method::GET,
                &namespace_path(&format!("/agents/{alpha_id}")),
                Value::Null,
                person["access_token"].as_str()
            )
            .await
            .status(),
        StatusCode::OK
    );
    let replayed = disconnect_with_key(server, person, sid_exp, replay_key).await;
    assert_eq!(replayed.status(), StatusCode::OK);
}
