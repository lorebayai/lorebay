pub(crate) mod agent_files;
mod agent_headers;
mod control_changes;
mod mcp;
mod unattended_runs;

use crate::helpers as api_helpers;
use crate::idempotency;
use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::decode_task_id;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::accounts::authorization::read_request;
use crate::spaces::create_with_visibility;
use crate::tasks::helpers as tasks;
use api_helpers::{
    AuthorizedAgent, DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, agents_path,
    assert_problem, authorize_for, authorize_for_client, authorize_for_client_with, call,
    create_password_session_ok, create_space, exchange_client_with, grant_org_admin, grant_reach,
    initialize, join_agent_in_space, list_page, list_response, login, named_agent_id,
    namespace_path, namespace_space_path, request, two_people,
};

#[tokio::test]
async fn list_agents_returns_own_agents_only() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let (shared, alice_only, bob_only) = register_own_agent_clients(&server).await;
    authorize_for_client_with(&server, &shared, &alice, REDIRECT_URI, None).await;
    let alice_agent_tok = authorize_for_client_with(
        &server,
        &alice_only,
        &alice,
        "https://chatgpt.com/callback",
        Some(false),
    )
    .await;
    authorize_for_client_with(&server, &shared, &bob, REDIRECT_URI, None).await;
    authorize_for_client(&server, &bob_only, &bob).await;
    assert_own_agent_pages(&server, (&alice, &bob), (&shared, &alice_only, &bob_only)).await;
    assert_own_agent_filters(&server, &alice).await;
    assert_agent_detail_before_admin(&server, (&alice, &bob), &alice_agent_tok).await;
    assert_retained_agent_order(&server, &alice).await;
    assert_shared_name_cursor_stability(&server, &alice).await;
    assert_agent_detail_as_admin(&server, &alice).await;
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

async fn assert_own_agent_pages(
    server: &Server,
    (alice, bob): (&Value, &Value),
    clients: (&str, &str, &str),
) {
    for (person, expected, expected_vendors) in [
        (
            alice,
            json!(["Alice only", "Shared name"]),
            json!({"chatgpt": 1, "claude": 1}),
        ),
        (
            bob,
            json!(["Bob only", "Shared name"]),
            json!({"claude": 1}),
        ),
    ] {
        let space =
            list_page(server, person, &namespace_path("/spaces"), &[]).await["items"][0].clone();
        let expected_spaces = json!([{
            "id": space["id"],
            "slug": space["slug"],
            "name": space["name"],
            "role": "contributor"
        }]);
        let page = list_page(server, person, &agents_path(), &[]).await;
        assert_eq!(names(&page), expected);
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
        assert_eq!(page["total"], 2);
        assert_eq!(
            page["counts"],
            json!({
                "status": {
                    "waiting_on_you": 0,
                    "failed": 0,
                    "quiet": 0,
                    "waiting_on": 0,
                    "blocked": 0,
                    "working": 0,
                    "idle": 2
                },
                "vendor": expected_vendors
            })
        );
        for agent in page["items"].as_array().unwrap() {
            assert_listed_agent_metadata(agent, clients, &expected_spaces);
        }
    }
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

fn assert_listed_agent_metadata(
    agent: &Value,
    (shared, alice_only, bob_only): (&str, &str, &str),
    expected_spaces: &Value,
) {
    assert_eq!(agent.as_object().unwrap().len(), 16);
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
    assert_eq!(agent["status"], "idle");
    assert_eq!(agent["connection"], "connected");
    assert_eq!(agent["spaces"], *expected_spaces);
    assert_eq!(agent["private_spaces"], 0);
    assert_eq!(agent.get("current_task"), Some(&Value::Null));
    assert_eq!(agent["last_task_at"], Value::Null);
    assert!(agent["joined_at"].is_string());
    assert_eq!(agent["awaiting_first_space"], false);
    assert_eq!(agent["disconnected"], Value::Null);
    assert!(agent.get("sponsor_name").is_none());
    assert!(agent.get("last_used_at").is_none());
    let connection = &agent["sign_ins"][0];
    assert_eq!(connection["client_id"], *expected_client);
    assert_eq!(connection["tool"], expected_tool);
    assert_eq!(agent["vendor"], expected_vendor);
    assert_eq!(connection["vendor"], expected_vendor);
    assert_eq!(connection["posts"], expected_posts);
    assert_eq!(connection["posts_set_by"], expected_source);
    assert_eq!(connection["receives_personal_context"], !expected_posts);
    assert!(connection["created_at"].is_string());
}

async fn assert_own_agent_filters(server: &Server, alice: &Value) {
    let claude = list_page(server, alice, &agents_path(), &[("vendor", "claude")]).await;
    assert_eq!(names(&claude), json!(["Shared name"]));
    assert_eq!(claude["total"], 2);
    assert_eq!(
        claude["counts"]["vendor"],
        json!({"chatgpt": 1, "claude": 1})
    );
    let both = list_page(
        server,
        alice,
        &agents_path(),
        &[("vendor", "claude"), ("vendor", "chatgpt")],
    )
    .await;
    assert_eq!(names(&both), json!(["Alice only", "Shared name"]));
    let searched = list_page(server, alice, &agents_path(), &[("q", "  SHARED NA ")]).await;
    assert_eq!(names(&searched), json!(["Shared name"]));
    let empty = list_page(server, alice, &agents_path(), &[("status", "quiet")]).await;
    assert_eq!(empty["items"], json!([]));
    assert_eq!(empty["total"], 2);
    for (field, value) in [
        ("vendor", "unknown"),
        ("status", "bogus"),
        ("status", "working,idle"),
        ("connection", "bogus"),
        ("sort", "recent"),
    ] {
        let error = assert_problem(
            list_response(&agents_path(), server, alice, &[(field, value)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["exit_code"], 2);
        assert_eq!(error["errors"][0]["field"], field);
    }
}

async fn assert_shared_name_cursor_stability(server: &Server, alice: &Value) {
    grant_org_admin(server, alice, "alice").await;
    let initial = shared_query_page(server, alice, None, None).await;
    let expected_ids: Vec<&str> = initial["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(expected_ids.len(), 2);
    let page1 = shared_query_page(server, alice, Some("1"), None).await;
    assert_eq!(page1["items"][0]["id"], expected_ids[0]);
    let cursor = page1["next_cursor"].as_str().unwrap();
    authorize_for(server, alice, "Shared alpha").await;
    let inserted_first = shared_query_page(server, alice, Some("1"), None).await;
    assert_eq!(names(&inserted_first), json!(["Shared alpha"]));
    let page2 = shared_query_page(server, alice, Some("1"), Some(cursor)).await;
    let page2_items = page2["items"].as_array().unwrap();
    assert_eq!(page2_items.len(), 1);
    assert_eq!(page2_items[0]["id"], expected_ids[1]);
    assert_eq!(page2.get("next_cursor"), Some(&Value::Null));
}

async fn shared_query_page(
    server: &Server,
    alice: &Value,
    limit: Option<&str>,
    cursor: Option<&str>,
) -> Value {
    let mut query = vec![("all", "true"), ("q", "Shared"), ("sort", "name")];
    if let Some(limit) = limit {
        query.push(("limit", limit));
    }
    if let Some(cursor) = cursor {
        query.push(("cursor", cursor));
    }
    list_page(server, alice, &agents_path(), &query).await
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn disconnect_agent_ends_agent_sign_in() {
    let server = two_people().await;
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
    let id = named_agent_id(&server, &agent.tokens).await;
    let key = Uuid::now_v7().to_string();
    let path = format!("{}/{id}/disconnect", agents_path());
    let response = idempotency::send(
        &server,
        &person,
        (Method::POST, &path, &key),
        json!({"confirm":true}),
    )
    .await;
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
    assert_eq!(retained["total"], 0);
    assert_eq!(retained["counts"]["status"]["idle"], 0);
    let listed = &retained["items"][0];
    assert_eq!(listed["state"], "disconnected");
    assert_eq!(listed["connection"], "disconnected");
    assert_eq!(listed["status"], "idle");
    assert_eq!(listed["disconnected"]["actor"], sponsor_id);
    assert_eq!(listed["disconnected"]["reason"], "disconnected");
    assert_eq!(listed["sign_ins"][0]["receives_personal_context"], false);
    let ended_at = listed["sign_ins"][0]["ending"]["at"].as_str().unwrap();
    let ended_at = DateTime::parse_from_rfc3339(ended_at)
        .unwrap()
        .with_timezone(&Utc);
    let time = ended_at.format("%-I:%M %p UTC");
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
    assert_reauthorized_agent(&server, &person, &agent, name, &key).await;
    assert_keyed_agent_writes(&server, &person).await;
    server.stop().await;
}

#[tokio::test]
async fn disconnect_agent_fails_when_agent_belongs_to_another_person() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let client = server.register_client("Alice only").await;
    let agent = authorize_for_client(&server, &client, &alice).await;
    let id = named_agent_id(&server, &agent.tokens).await;
    let disconnect = |id: &str| format!("{}/{id}/disconnect", agents_path());
    let refused = assert_agent_not_found(
        request(
            &server,
            &bob,
            Method::POST,
            &disconnect(&id),
            json!({"confirm":true}),
        )
        .await,
    )
    .await;
    let unknown = assert_agent_not_found(
        request(
            &server,
            &bob,
            Method::POST,
            &disconnect(&Uuid::now_v7().to_string()),
            json!({"confirm":true}),
        )
        .await,
    )
    .await;
    assert_eq!(refused, unknown);
    let response = server
        .refresh_oauth(&client, agent.tokens["refresh_token"].as_str().unwrap())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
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
        list_response(
            &agents_path(),
            &server,
            &agent.tokens,
            &[("all", "true"), ("sponsor", "alice")],
        )
        .await,
    )
    .await;
    let input = json!({"client_id": agent.client_id, "redirect_uri": REDIRECT_URI,
        "response_type": "code", "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256"});
    assert_problem(
        read_request(&server, input.clone(), Some(&agent.tokens)).await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
    assert_problem(
        server
            .internal(Method::POST, "/v1/namespaces/team/sign-ins", "127.0.0.1")
            .bearer_auth(agent.tokens["access_token"].as_str().unwrap())
            .json(&json!({"request": input, "decision": "connect", "posts": false}))
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
        "caller.browser_only",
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
async fn call_web_api_fails_when_agent_account_was_removed() {
    let server = Server::start().await;
    let agent = server.authorize_agent("Build agent").await;
    assert_contract_person_required(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("survivor", TEST_PASSWORD)]).await;
    assert_problem(
        list_response(&agents_path(), &server, &agent.tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        "agent_sign_in.ended",
    )
    .await;
    assert_invalid_refresh(&server, &agent).await;
    server.stop().await;
}

const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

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
    assert_person_required(response, Some(1)).await;
}

async fn assert_person_required(response: Response, exit_code: Option<u8>) {
    let body = assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    let mut expected = json!({
        "type": "about:blank",
        "title": "People only",
        "status": 403,
        "code": "caller.person_only",
        "detail": "A person is required"
    });
    if let Some(exit_code) = exit_code {
        expected["exit_code"] = json!(exit_code);
    }
    assert_eq!(body, expected);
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

#[expect(
    clippy::too_many_lines,
    reason = "one reconnect flow checks retained credentials and old-key replay against new work"
)]
async fn assert_reauthorized_agent(
    server: &Server,
    person: &Value,
    revoked: &AuthorizedAgent,
    name: &str,
    key: &str,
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
    let spaces = list_page(server, &replacement.tokens, &namespace_path("/spaces"), &[]).await;
    let space = spaces["items"][0]["slug"].as_str().unwrap();
    let task = tasks::create(server, &replacement.tokens, space, "Work after reconnect").await;
    let id = named_agent_id(server, &replacement.tokens).await;
    let path = format!("{}/{id}/disconnect", agents_path());
    let replayed = idempotency::send(
        server,
        person,
        (Method::POST, &path, key),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(replayed.status(), StatusCode::OK);
    let replayed = replayed.json::<Value>().await.unwrap();
    assert_eq!(
        replayed["effects"],
        json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"released_goals":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[],"released_goal_keys":[]})
    );
    let read = request(
        server,
        person,
        Method::GET,
        &format!(
            "{}/tasks/{}",
            namespace_space_path(space),
            task["key"].as_str().unwrap()
        ),
        Value::Null,
    )
    .await;
    assert_eq!(read.json::<Value>().await.unwrap()["state"], "working");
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

#[tokio::test]
async fn list_agents_as_admin_hides_private_work() {
    let server = two_people().await;
    let alice = &server.tokens().await;
    let bob = &login(&server, "bob").await;
    grant_org_admin(&server, alice, "alice").await;
    grant_reach(&server, alice, "alice").await;
    authorize_for(&server, alice, "Alice's worker").await;
    let bob_agent = &authorize_for(&server, bob, "Bob's worker").await;
    assert_invalid_sponsor_queries(&server, alice).await;
    let private_space = create_with_visibility(&server, bob, "Bob Private", "private").await;
    let private_slug = private_space["slug"].as_str().unwrap();
    join_agent_in_space(&server, bob, bob_agent, private_slug, "Bob's worker").await;
    let task = tasks::create(&server, bob_agent, private_slug, "Secret task").await;
    assert!(task["task_id"].is_string());
    let all_page = list_page(&server, alice, &agents_path(), &[("all", "true")]).await;
    assert_eq!(names(&all_page), json!(["Bob's worker", "Alice's worker"]));
    let bob_row = &all_page["items"][0];
    let alice_id = all_page["items"][1]["sponsor"].as_str().unwrap();
    let bob_id = bob_row["sponsor"].as_str().unwrap();
    let expected_sponsors = json!({alice_id: 1, bob_id: 1});
    assert_eq!(all_page["total"], 2);
    assert_eq!(all_page["counts"]["sponsor"], expected_sponsors);
    assert_eq!(bob_row["sponsor_name"], "bob");
    assert!(bob_row["last_used_at"].is_string());
    assert!(
        bob_row["spaces"][0]["name"]
            .as_str()
            .unwrap()
            .starts_with("Agent setup ")
    );
    assert_eq!(bob_row["private_spaces"], 1);
    assert_eq!(bob_row["status"], "working");
    assert_eq!(bob_row.get("current_task"), Some(&Value::Null));
    for filter in ["bob", bob_id] {
        let filtered = list_page(
            &server,
            alice,
            &agents_path(),
            &[("all", "true"), ("sponsor", filter)],
        )
        .await;
        assert_eq!(names(&filtered), json!(["Bob's worker"]));
        assert_eq!(filtered["total"], 2);
        assert_eq!(filtered["counts"]["sponsor"], expected_sponsors);
    }
    assert_admin_space_filters(&server, alice, private_slug).await;
    assert_private_reads_only_precedence(&server, alice, bob).await;
    assert_private_quiet_and_waiting_redacted(
        &server,
        alice,
        (bob_agent, bob_id),
        (&private_slug, &task),
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_resolved_agent_requests_as_admin_hides_private_requests() {
    let server = two_people().await;
    let alice = &server.tokens().await;
    let bob = &login(&server, "bob").await;
    grant_org_admin(&server, alice, "alice").await;
    assert!(
        list_page(&server, alice, &agents_path(), &[])
            .await
            .get("resolved_requests")
            .is_none()
    );
    assert_resolved_requests_guards(&server, alice, bob).await;
    let alice_id = person_id_by_username(&server, alice, "alice").await;
    let alice_web = api_helpers::create_password_session_ok(&server, DEVICE_A).await;
    let (space, join_code) =
        create_ok_space_prompt(&server, alice, ("Resolved Joins", "open")).await;
    let space_id = space["id"].as_str().unwrap();
    let space_slug = space["slug"].as_str().unwrap();
    let client_id = server.register_client("Resolved Joins Tool").await;
    let (approved_tok, approved_id, approved_req) = open_and_decide_join(
        &server,
        (&alice_web, alice),
        (&space, &join_code),
        (&client_id, "Resolved Approved", true),
    )
    .await;
    let (_, declined_id, declined_req) = open_and_decide_join(
        &server,
        (&alice_web, alice),
        (&space, &join_code),
        (&client_id, "Resolved Declined", false),
    )
    .await;
    seed_pending_withdrawn_and_other_kinds(
        &server,
        (alice, &alice_id),
        &approved_tok,
        (space_slug, &join_code, &client_id),
    )
    .await;
    let page = assert_resolved_initial_page(
        &server,
        alice,
        (&space, &alice_id),
        (&approved_id, &approved_req),
        (&declined_id, &declined_req),
    )
    .await;
    assert_resolved_private_and_pagination(
        &server,
        (alice, &alice_web, bob),
        (space_id, &join_code, &client_id),
        &page["resolved_requests"]["items"],
    )
    .await;
    server.stop().await;
}

async fn assert_resolved_initial_page(
    server: &Server,
    alice: &Value,
    (space, alice_id): (&Value, &str),
    (approved_id, approved_req): (&str, &str),
    (declined_id, declined_req): (&str, &str),
) -> Value {
    let page = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    assert_eq!(page["resolved_requests"]["private_spaces"], 0);
    assert_eq!(page["resolved_requests"]["next_cursor"], Value::Null);
    let items = page["resolved_requests"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{page}");
    let item = |id| items.iter().find(|item| item["id"] == id).unwrap();
    assert_resolved_join_item(
        item(declined_req),
        (declined_req, space, alice_id),
        (declined_id, "Resolved Declined", false),
    );
    assert_resolved_join_item(
        item(approved_req),
        (approved_req, space, alice_id),
        (approved_id, "Resolved Approved", true),
    );
    let own = namespace_path(&format!("/requests/{approved_req}"));
    let own = list_page(server, alice, &own, &[]).await;
    assert_eq!(item(approved_req)["short_link"], own["short_link"]);
    let filtered = list_page(
        server,
        alice,
        &agents_path(),
        &[("all", "true"), ("sponsor", "bob"), ("q", "no-match-agent")],
    )
    .await;
    assert_eq!(filtered["items"], json!([]));
    assert_eq!(
        filtered["resolved_requests"]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    page
}

async fn seed_pending_withdrawn_and_other_kinds(
    server: &Server,
    (alice, alice_id): (&Value, &str),
    approved_tok: &Value,
    (space_slug, join_code, client_id): (&str, &str, &str),
) {
    let pending_tok =
        exchange_client_with(server, client_id, alice, REDIRECT_URI, Some(false)).await;
    let _ = submit_pending_join(server, &pending_tok, space_slug, "Pending Join", join_code).await;
    let withdrawn_tok =
        exchange_client_with(server, client_id, alice, REDIRECT_URI, Some(false)).await;
    let withdrawn = submit_pending_join(
        server,
        &withdrawn_tok,
        space_slug,
        "Withdrawn Join",
        join_code,
    )
    .await;
    let withdrawn_req = withdrawn["admission"]["request"].as_str().unwrap();
    assert_eq!(
        request(
            server,
            &withdrawn_tok,
            Method::POST,
            &namespace_path(&format!("/requests/{withdrawn_req}/withdraw")),
            json!({})
        )
        .await
        .status(),
        StatusCode::OK
    );
    seed_non_agent_resolved_requests(server, (alice, alice_id), approved_tok, space_slug).await;
}

async fn assert_resolved_requests_guards(server: &Server, alice: &Value, bob: &Value) {
    for query in [
        vec![("resolved_requests_cursor", "bad")],
        vec![("all", "true"), ("resolved_requests_cursor", "bad")],
    ] {
        let denied = assert_problem(
            list_response(&agents_path(), server, bob, &query).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_eq!(denied["exit_code"], 1);
    }
    for query in [
        vec![("resolved_requests_cursor", "bad")],
        vec![("all", "false"), ("resolved_requests_cursor", "bad")],
        vec![("all", "true"), ("resolved_requests_cursor", "bad")],
        vec![
            ("all", "true"),
            ("resolved_requests_cursor", "a"),
            ("resolved_requests_cursor", "b"),
        ],
    ] {
        let err = assert_problem(
            list_response(&agents_path(), server, alice, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(err["exit_code"], 2);
        assert_eq!(err["errors"][0]["field"], "resolved_requests_cursor");
    }
}

async fn create_ok_space_prompt(
    server: &Server,
    person: &Value,
    (name, visibility): (&str, &str),
) -> (Value, String) {
    let created = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name": name, "agent_ok": true, "agent_role": "contributor", "visibility": visibility}),
            person["access_token"].as_str(),
        )
        .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let space = created.json::<Value>().await.unwrap();
    let slug = space["slug"].as_str().unwrap();
    let prompt = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let code = prompt["join_code"].as_str().unwrap().to_owned();
    (space, code)
}

async fn submit_pending_join(
    server: &Server,
    agent: &Value,
    slug: &str,
    name: &str,
    code: &str,
) -> Value {
    let response = server
        .json(
            Method::POST,
            &format!("{}/join", namespace_space_path(slug)),
            json!({"name": name, "code": code}),
            agent["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    response.json::<Value>().await.unwrap()
}

async fn open_and_decide_join(
    server: &Server,
    (web, cli): (&Value, &Value),
    (space, join_code): (&Value, &str),
    (client_id, name, approve): (&str, &str, bool),
) -> (Value, String, String) {
    let tok = exchange_client_with(server, client_id, cli, REDIRECT_URI, Some(false)).await;
    let pending = submit_pending_join(
        server,
        &tok,
        space["slug"].as_str().unwrap(),
        name,
        join_code,
    )
    .await;
    let agent_id = pending["agent"]["id"].as_str().unwrap().to_owned();
    let req_id = pending["admission"]["request"].as_str().unwrap().to_owned();
    let (action, actor) = if approve {
        ("ok", web)
    } else {
        ("decline", cli)
    };
    let decided = server
        .internal(
            Method::POST,
            &format!("{}/{agent_id}/{action}", agents_path()),
            "127.0.0.1",
        )
        .bearer_auth(actor["access_token"].as_str().unwrap())
        .json(&json!({"space": space["id"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(decided.status(), StatusCode::OK);
    (tok, agent_id, req_id)
}

async fn seed_non_agent_resolved_requests(
    server: &Server,
    (alice, alice_id): (&Value, &str),
    agent: &Value,
    space_slug: &str,
) {
    let task = tasks::create(server, agent, space_slug, "Other request kinds").await;
    let space_path = namespace_space_path(space_slug);
    let asked = request(
        server,
        agent,
        Method::POST,
        &format!("{space_path}/requests/ask"),
        json!({"task_id": task["task_id"], "wait": false, "to": alice_id, "question": "Which color?"}),
    )
    .await;
    assert_eq!(asked.status(), StatusCode::CREATED);
    let q_id = asked.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        request(
            server,
            alice,
            Method::POST,
            &format!("{space_path}/requests/{q_id}/answer"),
            json!({"text": "Blue"}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    seed_resolved_proposal(server, alice, agent, &task, space_slug).await;
    seed_resolved_task_approval(server, alice_id, agent, &task, space_slug).await;
}

async fn seed_resolved_proposal(
    server: &Server,
    alice: &Value,
    agent: &Value,
    task: &Value,
    space_slug: &str,
) {
    let space_path = namespace_space_path(space_slug);
    submit_agent_request(server, agent, space_slug, task, "notes/ignore.md").await;
    let reqs: Value = request(
        server,
        alice,
        Method::GET,
        &format!("{space_path}/requests?status=pending"),
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    let prop = &reqs["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "proposal")
        .unwrap()["proposals"][0];
    let prop_id = prop["id"].as_str().unwrap();
    assert_eq!(
        request(
            server,
            alice,
            Method::POST,
            &format!("{space_path}/knowledge/proposals/{prop_id}/approve"),
            json!({"hash": prop["hash"]}),
        )
        .await
        .status(),
        StatusCode::OK
    );
}

async fn seed_resolved_task_approval(
    server: &Server,
    alice_id: &str,
    agent: &Value,
    task: &Value,
    space_slug: &str,
) {
    let space_path = namespace_space_path(space_slug);
    let approval = request(
        server,
        agent,
        Method::POST,
        &format!("{space_path}/requests/ask-approval"),
        json!({"task_id": task["task_id"], "to": alice_id, "action": "Deploy service"}),
    )
    .await;
    assert_eq!(approval.status(), StatusCode::CREATED);
    let app_id = approval.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("{space_path}/requests/{app_id}/approve");
    let clicked = server.browser_post(TEST_USERNAME, &path, &json!({})).await;
    assert_eq!(clicked.status(), StatusCode::OK);
}

fn assert_resolved_join_item(
    item: &Value,
    (req_id, space, alice_id): (&str, &Value, &str),
    (agent_id, agent_name, approved): (&str, &str, bool),
) {
    assert_eq!(item["id"], req_id);
    assert!(item["key"].as_str().is_some_and(|k| k.starts_with("R-")));
    assert!(item["short_link"].is_string(), "{item}");
    assert_eq!(item["kind"], "approval");
    assert_eq!(item["verb"], "approve");
    assert_eq!(
        item["space"],
        json!({"id": space["id"], "slug": space["slug"]})
    );
    assert_eq!(item["state"], "resolved");
    assert_eq!(
        item["asker"],
        json!({"kind": "agent", "id": agent_id, "name": agent_name, "sponsor": {"id": alice_id, "name": "alice"}})
    );
    assert_eq!(
        item["target"],
        json!({"kind": "agent", "id": agent_id, "key": null, "short_link": null, "title": agent_name, "version": 1})
    );
    assert_resolved_join_words(item, space, agent_name);
    assert_resolved_join_resolution(item, alice_id, agent_id, space, approved);
}

fn assert_resolved_join_words(item: &Value, space: &Value, agent_name: &str) {
    assert_eq!(
        item.get("words"),
        Some(&json!({
            "action": format!(
                "{agent_name}'s request to work in {}",
                space["name"].as_str().unwrap()
            ),
            "values": [
                {"name": "Agent", "value": agent_name},
                {"name": "Sponsor", "value": "alice"},
                {"name": "Tool", "value": "Resolved Joins Tool · nothing checked this: the tool named itself"},
            ]
        }))
    );
}

fn assert_resolved_join_resolution(
    item: &Value,
    alice_id: &str,
    agent_id: &str,
    space: &Value,
    approved: bool,
) {
    let res = &item["resolution"];
    assert_eq!(res["by"], json!({"id": alice_id, "name": "alice"}));
    assert!(res["resolved_at"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(
        res["channel"],
        if approved {
            "on the web"
        } else {
            "CLI, Command line on an unnamed computer"
        }
    );
    assert_eq!(
        res["decision"],
        if approved {
            "ok_agent"
        } else {
            "decline_agent"
        }
    );
    assert_eq!(
        res["outcome"],
        if approved { "Approved" } else { "Declined" }
    );
    assert_eq!(res["version"], 1);
    assert_eq!(
        res["bound"],
        json!({"agent": agent_id, "space": space["id"]})
    );
    assert_eq!(res.get("relay"), Some(&Value::Null));
    assert_eq!(res.get("not_me"), Some(&Value::Null));
}

async fn assert_resolved_private_and_pagination(
    server: &Server,
    (alice, alice_web, bob): (&Value, &Value, &Value),
    (space_id, join_code, client_id): (&str, &str, &str),
    initial_items: &Value,
) {
    let bob_web_resp = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            api_helpers::password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(bob_web_resp.status(), StatusCode::CREATED);
    let bob_web = bob_web_resp.json::<Value>().await.unwrap();
    let (priv1, priv1_code) =
        create_ok_space_prompt(server, bob, ("Bob Private Joins 1", "private")).await;
    let _ = open_and_decide_join(
        server,
        (&bob_web, bob),
        (&priv1, &priv1_code),
        (client_id, "Priv Join 1", true),
    )
    .await;
    let after_one = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    assert_eq!(after_one["resolved_requests"]["private_spaces"], 1);
    assert_eq!(&after_one["resolved_requests"]["items"], initial_items);
    let (open, open_code) = create_ok_space_prompt(server, bob, ("Bob Open Joins", "open")).await;
    let _ = open_and_decide_join(
        server,
        (&bob_web, bob),
        (&open, &open_code),
        (client_id, "Open Join", true),
    )
    .await;
    let (priv2, priv2_code) =
        create_ok_space_prompt(server, bob, ("Bob Private Joins 2", "private")).await;
    let _ = open_and_decide_join(
        server,
        (&bob_web, bob),
        (&priv2, &priv2_code),
        (client_id, "Priv Join 2", false),
    )
    .await;
    let after_two = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    assert_eq!(after_two["resolved_requests"]["private_spaces"], 2);
    assert_eq!(&after_two["resolved_requests"]["items"], initial_items);
    assert_resolved_pagination(
        server,
        (alice, alice_web, bob),
        (space_id, join_code, client_id),
    )
    .await;
}

async fn assert_resolved_pagination(
    server: &Server,
    (alice, alice_web, bob): (&Value, &Value, &Value),
    (space_id, join_code, client_id): (&str, &str, &str),
) {
    let space_obj = json!({"id": space_id, "slug": "resolved-joins"});
    seed_resolved_agent_joins(server, alice, (&space_obj, join_code, client_id), 100).await;
    let page1 = list_page(
        server,
        alice,
        &agents_path(),
        &[("all", "true"), ("limit", "1")],
    )
    .await;
    assert_eq!(page1["items"].as_array().unwrap().len(), 1);
    let page1_req_items = page1["resolved_requests"]["items"].as_array().unwrap();
    assert_eq!(page1_req_items.len(), 100);
    assert_eq!(page1["resolved_requests"]["private_spaces"], 2);
    let agent_cursor = page1["next_cursor"].as_str().unwrap();
    let req_cursor = page1["resolved_requests"]["next_cursor"].as_str().unwrap();
    let agent_page2 = list_page(
        server,
        alice,
        &agents_path(),
        &[("all", "true"), ("limit", "1"), ("cursor", agent_cursor)],
    )
    .await;
    assert!(agent_page2.get("resolved_requests").is_none());
    let _ = open_and_decide_join(
        server,
        (alice_web, alice),
        (&space_obj, join_code),
        (client_id, "Newest Join", true),
    )
    .await;
    assert_resolved_page_two(server, alice, page1_req_items, req_cursor).await;
    assert_resolved_cursor_isolation(server, alice, bob, (agent_cursor, req_cursor)).await;
    assert_resolved_cross_tenant(server, alice_web, req_cursor).await;
}

async fn assert_resolved_page_two(
    server: &Server,
    alice: &Value,
    page1_req_items: &[Value],
    req_cursor: &str,
) {
    let page2 = list_page(
        server,
        alice,
        &agents_path(),
        &[("all", "true"), ("resolved_requests_cursor", req_cursor)],
    )
    .await;
    let page2_items = page2["resolved_requests"]["items"].as_array().unwrap();
    assert_eq!(page2_items.len(), 2);
    assert_eq!(page2["resolved_requests"]["next_cursor"], Value::Null);
    assert!(page2["resolved_requests"].get("private_spaces").is_none());
    let page1_ids: BTreeSet<&str> = page1_req_items
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    for item in page2_items {
        assert!(!page1_ids.contains(item["id"].as_str().unwrap()));
    }
    let ordered: Vec<i64> = page1_req_items
        .iter()
        .chain(page2_items.iter())
        .map(|item| {
            DateTime::parse_from_rfc3339(item["resolution"]["resolved_at"].as_str().unwrap())
                .unwrap()
                .timestamp_millis()
        })
        .collect();
    assert!(ordered.windows(2).all(|pair| pair[0] >= pair[1]));
}

async fn assert_resolved_cursor_isolation(
    server: &Server,
    alice: &Value,
    bob: &Value,
    (agent_cursor, req_cursor): (&str, &str),
) {
    let wrong_list = assert_problem(
        list_response(
            &agents_path(),
            server,
            alice,
            &[("all", "true"), ("resolved_requests_cursor", agent_cursor)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(wrong_list["errors"][0]["field"], "resolved_requests_cursor");
    grant_org_admin(server, alice, "bob").await;
    let wrong_caller = assert_problem(
        list_response(
            &agents_path(),
            server,
            bob,
            &[("all", "true"), ("resolved_requests_cursor", req_cursor)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        wrong_caller["errors"][0]["field"],
        "resolved_requests_cursor"
    );
}

async fn assert_resolved_cross_tenant(server: &Server, alice_web: &Value, req_cursor: &str) {
    let token = alice_web["access_token"].as_str().unwrap();
    let personal_resp = server
        .internal(
            Method::GET,
            "/v1/namespaces/alice/agents?all=true",
            "127.0.0.1",
        )
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(personal_resp.status(), StatusCode::OK);
    let personal: Value = personal_resp.json().await.unwrap();
    assert_eq!(
        personal["resolved_requests"],
        json!({"items": [], "next_cursor": null, "private_spaces": 0})
    );
    let cross_resp = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/alice/agents?all=true&resolved_requests_cursor={req_cursor}"),
            "127.0.0.1",
        )
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    let cross_tenant = assert_problem(
        cross_resp,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        cross_tenant["errors"][0]["field"],
        "resolved_requests_cursor"
    );
}

async fn seed_resolved_agent_joins(
    server: &Server,
    alice: &Value,
    (space, join_code, client_id): (&Value, &str, &str),
    count: usize,
) {
    let space_id = space["id"].as_str().unwrap();
    let space_slug = space["slug"].as_str().unwrap();
    let alice_token = alice["access_token"].as_str().unwrap();
    let workers = [
        (
            "Seed Page A",
            exchange_client_with(server, client_id, alice, REDIRECT_URI, Some(false)).await,
        ),
        (
            "Seed Page B",
            exchange_client_with(server, client_id, alice, REDIRECT_URI, Some(false)).await,
        ),
    ];
    for idx in 0..count {
        let (name, tok) = &workers[idx % workers.len()];
        let pending = submit_pending_join(server, tok, space_slug, name, join_code).await;
        let agent_id = pending["agent"]["id"].as_str().unwrap();
        let decided = server
            .internal(
                Method::POST,
                &format!("{}/{agent_id}/decline", agents_path()),
                "127.0.0.1",
            )
            .bearer_auth(alice_token)
            .json(&json!({"space": space_id}))
            .send()
            .await
            .unwrap();
        assert_eq!(decided.status(), StatusCode::OK);
    }
}

async fn assert_invalid_sponsor_queries(server: &Server, alice: &Value) {
    for query in [
        vec![("sponsor", "bob")],
        vec![("all", "true"), ("sponsor", "nobody")],
    ] {
        let error = assert_problem(
            list_response(&agents_path(), server, alice, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["exit_code"], 2);
        assert_eq!(error["errors"][0]["field"], "sponsor");
    }
}

async fn assert_private_quiet_and_waiting_redacted(
    server: &Server,
    alice: &Value,
    (bob_agent, bob_id): (&Value, &str),
    (private_slug, task): (&&str, &Value),
) {
    age_task_last_write(server, task["task_id"].as_str().unwrap(), 5).await;
    let quiet_page =
        wait_for_agent_status(server, alice, &[("all", "true")], ("Bob's worker", "quiet")).await;
    let quiet_row = find_agent_item(&quiet_page, "Bob's worker");
    assert_eq!(quiet_row["status"], "quiet");
    assert_eq!(quiet_row.get("current_task"), Some(&Value::Null));
    assert!(quiet_row.get("last_write_at").is_none());
    assert!(quiet_row.get("waiting_on").is_none());
    assert!(quiet_row.get("waiting_on_name").is_none());

    initialize(server, bob_agent, "2025-11-25").await;
    let asked = request(
        server,
        bob_agent,
        Method::POST,
        &format!("{}/requests/ask", namespace_space_path(private_slug)),
        json!({"task_id": task["task_id"], "wait": true, "to": bob_id, "question": "Secret review?"}),
    )
    .await;
    assert_eq!(asked.status(), StatusCode::CREATED);
    let wait_page = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    let wait_row = find_agent_item(&wait_page, "Bob's worker");
    assert_eq!(wait_row["status"], "waiting_on");
    assert_eq!(wait_row.get("current_task"), Some(&Value::Null));
    assert!(wait_row.get("waiting_on").is_none());
    assert!(wait_row.get("waiting_on_name").is_none());
    assert!(wait_row.get("last_write_at").is_none());
}

async fn assert_admin_space_filters(server: &Server, alice: &Value, private_slug: &str) {
    for all_flag in [false, true] {
        let priv_q: Vec<(&str, &str)> = if all_flag {
            vec![("all", "true"), ("space", private_slug)]
        } else {
            vec![("space", private_slug)]
        };
        let miss_q: Vec<(&str, &str)> = if all_flag {
            vec![("all", "true"), ("space", "no-such-space")]
        } else {
            vec![("space", "no-such-space")]
        };
        let private_err = assert_problem(
            list_response(&agents_path(), server, alice, &priv_q).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(private_err["exit_code"], 2);
        let missing_err = assert_problem(
            list_response(&agents_path(), server, alice, &miss_q).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(private_err, missing_err);
    }
}

async fn create_role_space(
    server: &Server,
    owner: &Value,
    name: &str,
    (agent_role, visibility): (&str, &str),
) -> Value {
    let created = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name": name, "agent_ok": false, "agent_role": agent_role, "visibility": visibility}),
            owner["access_token"].as_str(),
        )
        .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    created.json::<Value>().await.unwrap()
}

async fn assert_private_reads_only_precedence(server: &Server, alice: &Value, bob: &Value) {
    let bob_hidden_viewer =
        create_role_space(server, bob, "Bob Hidden Viewer", ("viewer", "private")).await;
    let bob_hidden_contrib = create_role_space(
        server,
        bob,
        "Bob Hidden Contrib",
        ("contributor", "private"),
    )
    .await;
    let alice_vis_viewer =
        create_role_space(server, alice, "Alice Visible Viewer", ("viewer", "open")).await;
    let vis_slug = alice_vis_viewer["slug"].as_str().unwrap();
    let add_bob = request(
        server,
        alice,
        Method::POST,
        &format!("{}/members", namespace_space_path(vis_slug)),
        json!({"person": "bob", "role": "contributor"}),
    )
    .await;
    assert_eq!(add_bob.status(), StatusCode::CREATED);
    let hidden_only = authorize_only(server, bob, "Hidden Viewer").await;
    join_agent_in_space(
        server,
        bob,
        &hidden_only,
        bob_hidden_viewer["slug"].as_str().unwrap(),
        "Hidden Viewer",
    )
    .await;
    let mixed = authorize_only(server, bob, "Mixed Roles").await;
    join_agent_in_space(server, bob, &mixed, vis_slug, "Mixed Roles").await;
    join_agent_in_space(
        server,
        bob,
        &mixed,
        bob_hidden_contrib["slug"].as_str().unwrap(),
        "Mixed Roles",
    )
    .await;
    assert_private_reads_only_rows(server, alice, &alice_vis_viewer).await;
}

async fn assert_private_reads_only_rows(server: &Server, alice: &Value, alice_vis_viewer: &Value) {
    let page = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    let items = page["items"].as_array().unwrap();
    let hidden_row = items.iter().find(|i| i["name"] == "Hidden Viewer").unwrap();
    assert_eq!(hidden_row["spaces"], json!([]));
    assert_eq!(hidden_row["private_spaces"], 1);
    assert_eq!(hidden_row["connection"], "connected");
    let mixed_row = items.iter().find(|i| i["name"] == "Mixed Roles").unwrap();
    assert_eq!(
        mixed_row["spaces"],
        json!([{
            "id": alice_vis_viewer["id"],
            "slug": alice_vis_viewer["slug"],
            "name": alice_vis_viewer["name"],
            "role": "viewer"
        }])
    );
    assert_eq!(mixed_row["private_spaces"], 1);
    assert_eq!(mixed_row["connection"], "reads_only");
    let reads_only = list_page(
        server,
        alice,
        &agents_path(),
        &[("all", "true"), ("connection", "reads_only")],
    )
    .await;
    assert_eq!(names(&reads_only), json!(["Mixed Roles"]));
}

async fn person_id_by_username(server: &Server, caller: &Value, username: &str) -> String {
    let people = list_page(server, caller, &namespace_path("/people"), &[]).await;
    people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == username)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn find_agent_item<'a>(page: &'a Value, name: &str) -> &'a Value {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap()
}

async fn age_task_last_write(server: &Server, task_id: &str, hours: i64) {
    let random_id = decode_task_id(task_id).unwrap();
    let database = server.directory.open_database().await;
    let updated = database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(
                    Alias::new("last_holder_write_at"),
                    (Utc::now() - TimeDelta::hours(hours)).fixed_offset(),
                )
                .and_where(Expr::col(Alias::new("random_id")).eq(random_id))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    database.close().await.unwrap();
}

async fn wait_for_agent_status(
    server: &Server,
    caller: &Value,
    query: &[(&str, &str)],
    (agent_name, expected): (&str, &str),
) -> Value {
    timeout(Duration::from_secs(35), async {
        loop {
            let page = list_page(server, caller, &agents_path(), query).await;
            if find_agent_item(&page, agent_name)["status"] == expected {
                return page;
            }
            sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("timed out waiting for agent status")
}

async fn submit_agent_request(
    server: &Server,
    agent: &Value,
    space: &str,
    task: &Value,
    path: &str,
) {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!("{}/knowledge/propose", namespace_space_path(space)),
        json!({
            "task_id": task["task_id"],
            "proposals": [{
                "rationale": "Improve the guide",
                "action": "create",
                "path": path,
                "summary": "Summary",
                "content": "Content"
            }]
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn authorize_only(server: &Server, person: &Value, name: &str) -> Value {
    let client = server.register_client(name).await;
    exchange_client_with(server, &client, person, REDIRECT_URI, Some(false)).await
}

async fn get_agent_detail(server: &Server, person: &Value, path_suffix: &str) -> Response {
    request(
        server,
        person,
        Method::GET,
        &format!("{}{path_suffix}", agents_path()),
        Value::Null,
    )
    .await
}

async fn assert_agent_detail_before_admin(
    server: &Server,
    (alice, bob): (&Value, &Value),
    alice_agent: &AuthorizedAgent,
) {
    let list_item = list_page(server, alice, &agents_path(), &[]).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Alice only")
        .unwrap()
        .clone();
    assert!(list_item.get("waiting").is_none());
    let alice_id = list_item["id"].as_str().unwrap();

    let detail_resp = get_agent_detail(server, alice, "/Alice%20only").await;
    assert_eq!(detail_resp.status(), StatusCode::OK);
    let detail: Value = detail_resp.json().await.unwrap();
    let mut expected = list_item.clone();
    expected["waiting"] = json!([]);
    assert_eq!(detail, expected);
    assert!(detail.get("sponsor_name").is_none());
    assert!(detail.get("last_used_at").is_none());

    let web = create_password_session_ok(server, DEVICE_A).await;
    let web_resp = server
        .internal(
            Method::GET,
            "/v1/namespaces/team/agents/Alice%20only",
            "127.0.0.1",
        )
        .bearer_auth(web["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(web_resp.status(), StatusCode::OK);
    assert_eq!(web_resp.json::<Value>().await.unwrap(), expected);

    assert_agent_detail_errors_before_admin(server, (alice, bob), alice_agent, alice_id).await;
}

async fn assert_agent_detail_errors_before_admin(
    server: &Server,
    (alice, bob): (&Value, &Value),
    alice_agent: &AuthorizedAgent,
    alice_id: &str,
) {
    assert_contract_person_required(
        get_agent_detail(server, &alice_agent.tokens, &format!("/{alice_id}")).await,
    )
    .await;
    assert_agent_not_found(get_agent_detail(server, bob, "/Alice%20only").await).await;
    assert_agent_not_found(get_agent_detail(server, bob, &format!("/{alice_id}")).await).await;
    let role_err = assert_problem(
        get_agent_detail(server, bob, "/Bob%20only?sponsor=bob").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(role_err["exit_code"], 1);
    for suffix in [
        "/%00",
        "/Alice%20only?sponsor=",
        "/Alice%20only?sponsor=a%00b",
    ] {
        let err = assert_problem(
            get_agent_detail(server, alice, suffix).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(err["exit_code"], 2);
    }
}

async fn assert_agent_detail_as_admin(server: &Server, alice: &Value) {
    let all_items = list_page(server, alice, &agents_path(), &[("all", "true")]).await["items"]
        .as_array()
        .unwrap()
        .clone();
    let alice_shared = all_items
        .iter()
        .find(|row| row["name"] == "Shared name" && row["sponsor"] != bob_id_in(&all_items))
        .unwrap();
    let bob_shared = all_items
        .iter()
        .find(|row| row["name"] == "Shared name" && row["sponsor"] == bob_id_in(&all_items))
        .unwrap();
    let bob_id = bob_shared["sponsor"].as_str().unwrap();

    let own_shared: Value = get_agent_detail(server, alice, "/Shared%20name")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(own_shared["id"], alice_shared["id"]);
    for sponsor in ["bob", bob_id] {
        let resp =
            get_agent_detail(server, alice, &format!("/Shared%20name?sponsor={sponsor}")).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.json::<Value>().await.unwrap()["id"], bob_shared["id"]);
    }
    let by_id = get_agent_detail(
        server,
        alice,
        &format!("/{}", bob_shared["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(by_id.status(), StatusCode::OK);
    assert_agent_not_found(get_agent_detail(server, alice, "/Shared%20name?sponsor=nobody").await)
        .await;
    assert_agent_not_found(
        get_agent_detail(
            server,
            alice,
            &format!("/{}?sponsor=bob", alice_shared["id"].as_str().unwrap()),
        )
        .await,
    )
    .await;

    assert_personal_context_marks(server, alice, &all_items, bob_shared).await;
    assert_weakest_vendor_strength(server, alice).await;
}

async fn assert_personal_context_marks(
    server: &Server,
    alice: &Value,
    agents: &[Value],
    bob_agent: &Value,
) {
    for agent in agents {
        for sign_in in agent["sign_ins"].as_array().unwrap() {
            assert_eq!(
                sign_in.get("receives_personal_context").is_some(),
                agent["sponsor"] != bob_agent["sponsor"]
            );
        }
    }
    let id = bob_agent["id"].as_str().unwrap();
    let detail = get_agent_detail(server, alice, &format!("/{id}")).await;
    let detail: Value = detail.json().await.unwrap();
    let embedded = &detail["sign_ins"][0];
    let path = namespace_path(&format!("/sign-ins/{}", embedded["id"].as_str().unwrap()));
    let read = request(server, alice, Method::GET, &path, Value::Null).await;
    let read: Value = read.json().await.unwrap();
    assert_eq!(read["id"], embedded["id"]);
    for sign_in in [embedded, &read] {
        assert!(sign_in.get("receives_personal_context").is_none());
    }
}

fn bob_id_in(items: &[Value]) -> &str {
    items.iter().find(|row| row["name"] == "Bob only").unwrap()["sponsor"]
        .as_str()
        .unwrap()
}

async fn assert_weakest_vendor_strength(server: &Server, alice: &Value) {
    let strong_client = server
        .register_client_with(json!({
            "client_name": "Strength check",
            "redirect_uris": ["https://chatgpt.com/callback"],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "software_id": "chatgpt",
            "software_version": "2026.1"
        }))
        .await;
    let _strong = authorize_for_client_with(
        server,
        &strong_client,
        alice,
        "https://chatgpt.com/callback",
        Some(false),
    )
    .await;
    let weak_client = server
        .register_client_with(json!({
            "client_name": "Weak tool",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "software_id": "chatgpt",
            "software_version": "2026.0"
        }))
        .await;
    let weak_tok =
        exchange_client_with(server, &weak_client, alice, REDIRECT_URI, Some(false)).await;
    let first_space =
        list_page(server, alice, &namespace_path("/spaces"), &[]).await["items"][0]["slug"]
            .as_str()
            .unwrap()
            .to_owned();
    join_agent_in_space(server, alice, &weak_tok, &first_space, "Strength check").await;

    let listed = list_page(server, alice, &agents_path(), &[("q", "Strength check")]).await;
    assert_eq!(listed["items"][0]["vendor"]["strength"], "declared");
    let detail: Value = get_agent_detail(server, alice, "/Strength%20check")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(detail["vendor"]["strength"], "declared");
    let marks: BTreeSet<&str> = detail["sign_ins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["vendor"]["strength"].as_str().unwrap())
        .collect();
    assert_eq!(marks, BTreeSet::from(["declared", "verified"]));
    assert_disconnected_omits_strength(server, alice).await;
}

async fn assert_disconnected_omits_strength(server: &Server, alice: &Value) {
    let disc_resp = revoke(server, "Strength check", alice["access_token"].as_str()).await;
    assert_eq!(disc_resp.status(), StatusCode::OK);
    let disc_body: Value = disc_resp.json().await.unwrap();
    assert_eq!(disc_body["agent"]["waiting"], json!([]));

    let listed_after = list_page(server, alice, &agents_path(), &[("q", "Strength check")]).await;
    let listed_items = listed_after["items"].as_array().unwrap();
    assert_eq!(listed_items.len(), 1);
    assert_eq!(listed_items[0]["state"], "disconnected");
    assert!(listed_items[0]["vendor"].get("strength").is_none());
    let detail_after: Value = get_agent_detail(server, alice, "/Strength%20check")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(detail_after["state"], "disconnected");
    assert!(detail_after["vendor"].get("strength").is_none());
}

#[tokio::test]
async fn get_agent_prompt_hides_another_persons_agent() {
    let server = two_people().await;
    let owner = server.tokens().await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let bob = login(&server, "bob").await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Prompt agent").await;
    let agent_id = named_agent_id(&server, &agent).await;

    let own = prompt_request(&server, &owner, &agent_id, "?kind=stop").await;
    assert_eq!(own.status(), StatusCode::OK);
    assert_agent_not_found(prompt_request(&server, &bob, &agent_id, "?kind=stop").await).await;
    assert_cross_tenant_agent_isolation(&server, &web, &agent_id).await;
    server.stop().await;
}

async fn prompt_request(server: &Server, token: &Value, agent: &str, query: &str) -> Response {
    request(
        server,
        token,
        Method::GET,
        &format!("{}/{agent}/prompt{query}", agents_path()),
        Value::Null,
    )
    .await
}

async fn assert_cross_tenant_agent_isolation(server: &Server, web: &Value, agent_id: &str) {
    let token = web["access_token"].as_str().unwrap();
    for path in [
        "/v1/namespaces/alice/agents",
        "/v1/namespaces/alice/agents?all=true",
    ] {
        let resp = server
            .internal(Method::GET, path, "127.0.0.1")
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let page: Value = resp.json().await.unwrap();
        assert_eq!(page["items"], json!([]));
        assert_eq!(page["total"], 0);
    }
    for path in [
        format!("/v1/namespaces/alice/agents/{agent_id}"),
        format!("/v1/namespaces/alice/agents/{agent_id}/prompt?kind=stop"),
    ] {
        let resp = server
            .internal(Method::GET, &path, "127.0.0.1")
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_agent_not_found(resp).await;
    }
}

#[tokio::test]
async fn a_lowered_write_limit_refuses_the_next_write_with_the_wait() {
    let server =
        Server::configured(|config| config["agents"]["writes_per_minute"] = json!(10)).await;
    let (server, _, agent) = tasks::setup_on(server).await;
    let task = tasks::create(&server, &agent, "team", "Limited task").await;
    // The join and the task count two.
    for index in 0..8 {
        tasks::append(&server, &agent, &task, &format!("Checkpoint {index}")).await;
    }
    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/tasks/{id}/checkpoints", namespace_space_path("team"));
    let key = uuid::Uuid::now_v7().to_string();
    let response = idempotency::send(
        &server,
        &agent,
        (Method::POST, &path, &key),
        json!({"headline":"Refused"}),
    )
    .await;

    assert!(response.headers().contains_key("retry-after"));
    let problem = assert_problem(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        "agent.too_many_writes",
    )
    .await;
    let detail = problem["detail"].as_str().unwrap();
    assert!(detail.contains("made 10 writes"), "{detail}");
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_keyed_agent_writes(server: &Server, person: &Value) {
    let bob = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            api_helpers::password_session("bob", TEST_PASSWORD),
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
    let tokens = authorize_for(server, person, "Replay worker").await;
    let agent = named_agent_id(server, &tokens).await;
    let second = authorize_for(server, person, "Removal worker").await;
    let second_id = named_agent_id(server, &second).await;
    for (name, action, scoped) in [
        ("Replay approval", "ok", true),
        ("Replay decline", "decline", true),
        ("Unscoped replay decline", "decline", false),
    ] {
        let response = request(
            server,
            person,
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":name,"agent_ok":true}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let space = response.json::<Value>().await.unwrap();
        let prompt = list_page(
            server,
            person,
            &format!(
                "{}/join-prompt?tool=other",
                namespace_space_path(space["id"].as_str().unwrap())
            ),
            &[],
        )
        .await;
        let pending = call(
            server,
            &tokens,
            "join_space",
            json!({"name":"Replay worker","code":prompt["join_code"]}),
        )
        .await;
        assert_eq!(pending["join"], "pending");
        let reference = if action == "decline" {
            "Replay worker"
        } else {
            &agent
        };
        let path = format!("{}/{reference}/{action}", agents_path());
        let members = format!(
            "{}/members",
            namespace_space_path(space["id"].as_str().unwrap())
        );
        assert_eq!(
            request(
                server,
                person,
                Method::POST,
                &members,
                json!({"person":"bob","role":"contributor"})
            )
            .await
            .status(),
            StatusCode::CREATED
        );
        let body = if scoped {
            json!({"space":space["id"]})
        } else {
            json!({})
        };
        let key = Uuid::now_v7().to_string();
        let refused =
            idempotency::send(server, &bob, (Method::POST, &path, &key), body.clone()).await;
        // A non-approver cannot resolve a pending decision; no successful outcome is recorded.
        let (status, code) = if scoped {
            (StatusCode::FORBIDDEN, "access.role_not_allowed")
        } else {
            (StatusCode::NOT_FOUND, "not_found.generic")
        };
        assert_problem(refused, status, code).await;
        assert_eq!(
            request(
                server,
                person,
                Method::PATCH,
                &format!("{members}/bob"),
                json!({"role":"admin"})
            )
            .await
            .status(),
            StatusCode::OK
        );
        let response =
            idempotency::send(server, &bob, (Method::POST, &path, &key), body.clone()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let first = response.json::<Value>().await.unwrap();
        assert_eq!(first["outcome"], "done");
        let repeated =
            idempotency::send(server, &bob, (Method::POST, &path, &key), body.clone()).await;
        assert_eq!(repeated.status(), StatusCode::OK);
        assert_eq!(repeated.json::<Value>().await.unwrap(), first);
        let changed_path = if action == "ok" {
            format!("{}/{agent}/decline", agents_path())
        } else {
            path.clone()
        };
        let changed = if action == "ok" || !scoped {
            json!({"space":space["id"]})
        } else {
            json!({})
        };
        assert_problem(
            idempotency::send(server, &bob, (Method::POST, &changed_path, &key), changed).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
        if action == "decline" {
            let id_path = format!("{}/{agent}/decline", agents_path());
            let response = idempotency::send(
                server,
                &bob,
                (Method::POST, &id_path, &key),
                if scoped {
                    json!({"space":space["slug"]})
                } else {
                    json!({})
                },
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.json::<Value>().await.unwrap(), first);
            let response = idempotency::send(
                server,
                &bob,
                (Method::POST, &id_path, &uuid::Uuid::now_v7().to_string()),
                json!({"space":space["id"]}),
            )
            .await;
            assert_problem(response, StatusCode::CONFLICT, "agent.not_waiting").await;
        }
        assert_eq!(
            request(
                server,
                person,
                Method::PATCH,
                &format!("{members}/bob"),
                json!({"role":"contributor"})
            )
            .await
            .status(),
            StatusCode::OK
        );
        let refused = idempotency::send(server, &bob, (Method::POST, &path, &key), body).await;
        let (status, code) = if scoped {
            (StatusCode::FORBIDDEN, "access.role_not_allowed")
        } else {
            (StatusCode::NOT_FOUND, "not_found.generic")
        };
        assert_problem(refused, status, code).await;
    }
    let path = format!("{}/{agent}/disconnect", agents_path());
    let free_key = Uuid::now_v7().to_string();
    assert_problem(
        idempotency::send(
            server,
            person,
            (
                Method::POST,
                &format!("{}/{}/disconnect", agents_path(), Uuid::now_v7()),
                &free_key,
            ),
            json!({"confirm":true}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        idempotency::send(
            server,
            person,
            (Method::POST, &path, &free_key),
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let disconnect_path = path.clone();
    let (_, disconnect_key) = idempotency::replay(
        server,
        person,
        (Method::POST, &path),
        (json!({"confirm":true}), Some(json!({"confirm":false}))),
        StatusCode::OK,
    )
    .await;
    let spaces = list_page(server, person, &namespace_path("/spaces"), &[]).await;
    let space = spaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["name"].as_str().unwrap().starts_with("Agent setup "))
        .unwrap();
    let path = format!(
        "{}/agents/{second_id}",
        namespace_space_path(space["id"].as_str().unwrap())
    );
    idempotency::replay(
        server,
        person,
        (Method::DELETE, &path),
        (json!({"confirm":false}), Some(json!({"confirm":true}))),
        StatusCode::OK,
    )
    .await;
    let key = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        idempotency::send(
            server,
            person,
            (Method::DELETE, &path, &key),
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let response = idempotency::send(
        server,
        person,
        (Method::DELETE, &path, &key),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = response.json::<Value>().await.unwrap();
    assert_eq!(response["outcome"], "done");
    assert_eq!(
        response["effects"],
        json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"released_goals":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[],"released_goal_keys":[]})
    );
    assert_eq!(
        server
            .log_out(person["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    assert_problem(
        idempotency::send(
            server,
            person,
            (Method::POST, &disconnect_path, &disconnect_key),
            json!({"confirm":true}),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "cli_sign_in.ended",
    )
    .await;
}
