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

use crate::authorization::read_request;
use crate::tasks::helpers as tasks;
use api_helpers::{
    AuthorizedAgent, DEVICE_A, REDIRECT_URI, Server, Settings, TEST_PASSWORD, TEST_TIMEOUT,
    TEST_USERNAME, agent_path, agents_path, assert_problem, authorize_for, authorize_for_client,
    authorize_for_client_with, call, call_error, call_version, create_password_session_ok,
    create_space, decode_claims, exchange_client_with, grant_org_admin, initialize,
    join_agent_in_space, list_page, list_response, login, named_agent_id, namespace_path,
    namespace_space_path, request, two_people, walk,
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
                    "quiet": 0,
                    "waiting_on": 0,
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
        ("status", "failed"),
        ("status", "blocked"),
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
    assert_eq!(first["total"], 101);
    assert_eq!(first["counts"]["status"]["idle"], 101);
    let cursor = first["next_cursor"].as_str().unwrap();
    assert!(!cursor.contains("Agent-024"));
    let second = list_page(&server, &person, &agents_path(), &[("cursor", cursor)]).await;
    assert_eq!(names(&second), json!(&expected[25..50]));
    assert!(second.get("counts").is_none());
    assert!(second.get("total").is_none());
    assert_cursor_filter_binding(&server, &person, cursor, &expected).await;
    let largest = list_page(&server, &person, &agents_path(), &[("limit", "100")]).await;
    assert_eq!(names(&largest), json!(&expected[..100]));
    let cursor = largest["next_cursor"].as_str().unwrap();
    let last = list_page(&server, &person, &agents_path(), &[("cursor", cursor)]).await;
    assert_eq!(names(&last), json!(&expected[100..]));
    assert_eq!(last.get("next_cursor"), Some(&Value::Null));
    assert!(last.get("counts").is_none());
    assert!(last.get("total").is_none());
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
    assert_agent_sign_in_list(&server, &person, &bob).await;
    server.stop().await;
}

async fn assert_cursor_filter_binding(
    server: &Server,
    person: &Value,
    cursor: &str,
    expected: &[String],
) {
    assert_invalid_page(
        server,
        person,
        &[("cursor", cursor), ("sort", "name")],
        "cursor",
    )
    .await;
    assert_invalid_page(
        server,
        person,
        &[("cursor", cursor), ("q", "Agent")],
        "cursor",
    )
    .await;
    let by_name = list_page(server, person, &agents_path(), &[("sort", "name")]).await;
    assert_eq!(names(&by_name), json!(&expected[..25]));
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

async fn assert_agent_sign_in_list(server: &Server, person: &Value, bob: &Value) {
    let client = server.register_client("Multi").await;
    let mut sign_ins = Vec::new();
    for _ in 0..3 {
        let tokens = authorize_for_client(server, &client, person).await.tokens;
        let sid = decode_claims(tokens["access_token"].as_str().unwrap())["sid"]
            .as_str()
            .unwrap()
            .to_owned();
        sign_ins.push((sid, tokens));
    }
    let agent = named_agent_id(server, &sign_ins[2].1).await;
    named_agent_id(server, &sign_ins[0].1).await;
    let disconnected =
        disconnect_with_key(server, person, &sign_ins[2].0, &Uuid::now_v7().to_string()).await;
    assert_eq!(disconnected.status(), StatusCode::OK);
    let path = namespace_path(&format!("/agents/{agent}/sign-ins"));
    let ids = |rows: &[Value]| -> Vec<String> {
        rows.iter()
            .map(|row| row["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let expected = vec![
        sign_ins[0].0.clone(),
        sign_ins[1].0.clone(),
        sign_ins[2].0.clone(),
    ];
    let all = walk(server, person, &path, "1", 3).await;
    assert_eq!(ids(&all), expected);
    assert_eq!(all[2]["state"], "disconnected");
    let whole = list_page(server, person, &path, &[]).await;
    assert_eq!(ids(whole["items"].as_array().unwrap()), expected);
    assert_eq!(whole.get("next_cursor"), Some(&Value::Null));
    let first = list_page(server, person, &path, &[("limit", "2")]).await;
    let cursor = first["next_cursor"].as_str().unwrap();
    let rest = list_page(server, person, &path, &[("cursor", cursor)]).await;
    assert_eq!(ids(rest["items"].as_array().unwrap()), &expected[2..]);
    let name_path = namespace_path("/agents/Multi/sign-ins");
    assert_eq!(
        ids(list_page(server, person, &name_path, &[]).await["items"]
            .as_array()
            .unwrap()),
        expected
    );
    for bad in ["", "not-a-cursor", cursor.trim_end_matches('=')] {
        let error = assert_problem(
            list_response(&path, server, person, &[("cursor", &format!("{bad}x"))]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(error["errors"][0]["field"], "cursor");
    }
    assert_agent_sign_in_refusals(server, person, bob, &path).await;
    assert_agent_sign_in_paging_survives_disconnect(server, person).await;
}

async fn assert_agent_sign_in_paging_survives_disconnect(server: &Server, person: &Value) {
    let client = server.register_client("Shifting").await;
    let mut sign_ins = Vec::new();
    for _ in 0..3 {
        let tokens = authorize_for_client(server, &client, person).await.tokens;
        let sid = decode_claims(tokens["access_token"].as_str().unwrap())["sid"]
            .as_str()
            .unwrap()
            .to_owned();
        sign_ins.push((sid, tokens));
    }
    let agent = named_agent_id(server, &sign_ins[0].1).await;
    let path = namespace_path(&format!("/agents/{agent}/sign-ins"));
    let first = list_page(server, person, &path, &[("limit", "1")]).await;
    let first_id = first["items"][0]["id"].as_str().unwrap().to_owned();
    let disconnected =
        disconnect_with_key(server, person, &first_id, &Uuid::now_v7().to_string()).await;
    assert_eq!(disconnected.status(), StatusCode::OK);
    let cursor = first["next_cursor"].as_str().unwrap();
    let rest = list_page(server, person, &path, &[("cursor", cursor)]).await;
    let seen: BTreeSet<_> = rest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect();
    let expected: BTreeSet<_> = sign_ins
        .iter()
        .map(|(sid, _)| sid.clone())
        .filter(|sid| *sid != first_id)
        .collect();
    assert!(expected.is_subset(&seen));
}

async fn assert_agent_sign_in_refusals(server: &Server, person: &Value, bob: &Value, path: &str) {
    for (caller, target) in [
        (bob, path),
        (person, &namespace_path("/agents/Unknown/sign-ins")),
    ] {
        assert_agent_not_found(list_response(target, server, caller, &[]).await).await;
    }
    assert_problem(
        list_response(path, server, bob, &[("sponsor", TEST_USERNAME)]).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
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
    assert_reauthorized_agent(&server, &person, &agent, name, &key).await;
    assert_keyed_agent_writes(&server, &person).await;
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API flow includes malformed identities and caller-kind refusal"
)]
async fn disconnect_agent_fails_when_name_is_not_utf8() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let agent = server.authorize_agent("Build agent").await;
    let response = server
        .json(
            Method::POST,
            &format!("{}/disconnect", agent_path("%FF")),
            json!({"confirm":true}),
            person["access_token"].as_str(),
        )
        .await;
    assert_agent_not_found(response).await;
    let sp = create_space(&server, &person, "S").await;
    let sid = sp["id"].as_str().unwrap();
    api_helpers::join_agent_in_space(&server, &person, &agent.tokens, sid, "Build agent").await;
    let (_, person_key) = idempotency::replay(
        &server,
        &person,
        (Method::POST, &namespace_path("/spaces")),
        (json!({"name":"Person key"}), None),
        StatusCode::CREATED,
    )
    .await;
    let mut observed = Vec::new();
    for id in ["not-a-uuid", "01900000-0000-7000-8000-000000000000"] {
        let path = format!("{}/disconnect", agent_path(id));
        let response = idempotency::send(
            &server,
            &agent.tokens,
            (Method::POST, &path, &person_key),
            json!({"confirm":true}),
        )
        .await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((id, status, problem["code"].clone()));
    }
    assert_eq!(
        observed,
        [
            (
                "not-a-uuid",
                StatusCode::FORBIDDEN,
                json!("caller.person_only")
            ),
            (
                "01900000-0000-7000-8000-000000000000",
                StatusCode::FORBIDDEN,
                json!("caller.person_only")
            ),
        ]
    );
    let removal = namespace_path(&format!("/spaces/{sid}/agents/not-a-uuid"));
    assert_contract_person_required(
        idempotency::send(
            &server,
            &agent.tokens,
            (Method::DELETE, &removal, &Uuid::now_v7().to_string()),
            json!({"confirm":true}),
        )
        .await,
    )
    .await;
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
            assert_agent_not_found(server.json(Method::DELETE, &rm, sb.clone(), tok).await).await;
            for body in [json!({"confirm":c}), sb] {
                assert_agent_not_found(
                    idempotency::send(
                        &server,
                        &person,
                        (Method::DELETE, &rm, &Uuid::now_v7().to_string()),
                        body,
                    )
                    .await,
                )
                .await;
            }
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
        list_response(
            &agents_path(),
            &server,
            &agent.tokens,
            &[("all", "true"), ("sponsor", "alice")],
        )
        .await,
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
        json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[]})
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

#[expect(
    clippy::too_many_lines,
    reason = "one API flow includes replay and required refusal boundaries"
)]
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
    assert_eq!(refused["exit_code"], 1);
    assert_eq!(
        refused["detail"],
        "Only alice or a Server admin can disconnect Alice's worker."
    );
    for query in [vec![("all", "true")], vec![("sponsor", "alice")]] {
        let denied = assert_problem(
            list_response(&agents_path(), server, bob, &query).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_eq!(denied["exit_code"], 1);
    }
    let private = create_space(server, alice, "Secret space").await;
    let (_, key) = idempotency::replay(
        server,
        bob,
        (Method::POST, &namespace_path("/spaces")),
        (json!({"name":"Bob's space"}), None),
        StatusCode::CREATED,
    )
    .await;
    for body in [
        json!({"confirm":true,"sponsor":"alice"}),
        json!({"confirm":true}),
    ] {
        for space in ["missing-private-space", private["slug"].as_str().unwrap()] {
            let path = namespace_path(&format!(
                "/spaces/{space}/agents/01900000-0000-7000-8000-000000000000"
            ));
            assert_problem(
                idempotency::send(server, bob, (Method::DELETE, &path, &key), body.clone()).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
        }
    }
    grant_org_admin(server, alice, "alice").await;
    let tokens = authorize_for(server, bob, "Bob's worker").await;
    assert_admin_all_and_privacy(server, alice, bob, &tokens).await;
    let id = named_agent_id(server, &tokens).await;
    let private = create_space(server, bob, "Sponsored private").await;
    api_helpers::join_agent_in_space(
        server,
        bob,
        &tokens,
        private["id"].as_str().unwrap(),
        "Bob's worker",
    )
    .await;
    tasks::create(
        server,
        &tokens,
        private["id"].as_str().unwrap(),
        "Hidden removal work",
    )
    .await;
    let (_, admin_key) = idempotency::replay(
        server,
        alice,
        (Method::POST, &namespace_path("/spaces")),
        (json!({"name":"Admin key"}), None),
        StatusCode::CREATED,
    )
    .await;
    for space in ["missing-private-space", private["slug"].as_str().unwrap()] {
        let path = namespace_path(&format!(
            "/spaces/{space}/agents/01900000-0000-7000-8000-000000000000"
        ));
        assert_problem(
            idempotency::send(
                server,
                alice,
                (Method::DELETE, &path, &admin_key),
                json!({"confirm":true,"sponsor":"bob"}),
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    let removal = format!(
        "{}/agents/{id}",
        namespace_space_path(private["id"].as_str().unwrap())
    );
    assert_hidden_departure(server, alice, &removal, Method::DELETE).await;
    let (removed, _) = idempotency::replay(
        server,
        alice,
        (Method::DELETE, &removal),
        (json!({"confirm":true,"sponsor":"bob"}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(removed["effects"]["working_tasks"], 1);
    assert_eq!(removed["effects"]["canceled_task_keys"], json!([]));
    let path = namespace_path(&format!("/agents/{id}/disconnect"));
    assert_hidden_departure(server, alice, &path, Method::POST).await;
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
        assert_eq!(answer["effects"]["canceled_task_keys"], json!([]));
    }
}

async fn assert_hidden_departure(server: &Server, person: &Value, path: &str, method: Method) {
    let response = server
        .json(
            method,
            path,
            json!({"confirm":false,"sponsor":"bob"}),
            person["access_token"].as_str(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let preview = response.json::<Value>().await.unwrap();
    assert_eq!(preview["outcome"], "preview");
    assert_eq!(preview["effects"]["working_tasks"], 1);
    for field in [
        "canceled_task_keys",
        "returned_task_keys",
        "withdrawn_request_keys",
    ] {
        assert_eq!(preview["effects"][field], json!([]));
    }
}

async fn assert_admin_all_and_privacy(
    server: &Server,
    alice: &Value,
    bob: &Value,
    bob_agent: &Value,
) {
    assert_invalid_sponsor_queries(server, alice).await;
    let private_space = create_space(server, bob, "Bob Private").await;
    let private_slug = private_space["slug"].as_str().unwrap();
    join_agent_in_space(server, bob, bob_agent, private_slug, "Bob's worker").await;
    let task = tasks::create(server, bob_agent, private_slug, "Secret task").await;
    assert!(task["task_id"].is_string());
    let all_page = list_page(server, alice, &agents_path(), &[("all", "true")]).await;
    assert_eq!(
        names(&all_page),
        json!(["Bob's worker", "Alice's worker", "Alice only"])
    );
    let bob_row = &all_page["items"][0];
    let alice_id = all_page["items"][1]["sponsor"].as_str().unwrap();
    let bob_id = bob_row["sponsor"].as_str().unwrap();
    let expected_sponsors = json!({alice_id: 1, bob_id: 1});
    assert_eq!(all_page["total"], 2);
    assert_eq!(all_page["counts"]["sponsor"], expected_sponsors);
    assert_eq!(bob_row["sponsor_name"], "bob");
    assert!(bob_row["last_used_at"].is_string());
    assert_eq!(bob_row["spaces"], json!([]));
    assert_eq!(bob_row["private_spaces"], 2);
    assert_eq!(bob_row["status"], "working");
    assert_eq!(bob_row.get("current_task"), Some(&Value::Null));
    for filter in ["bob", bob_id] {
        let filtered = list_page(
            server,
            alice,
            &agents_path(),
            &[("all", "true"), ("sponsor", filter)],
        )
        .await;
        assert_eq!(names(&filtered), json!(["Bob's worker"]));
        assert_eq!(filtered["total"], 2);
        assert_eq!(filtered["counts"]["sponsor"], expected_sponsors);
    }
    assert_admin_space_filters(server, alice, private_slug).await;
    assert_private_reads_only_precedence(server, alice, bob).await;
    assert_private_quiet_and_waiting_redacted(
        server,
        alice,
        (bob_agent, bob_id),
        (&private_slug, &task),
    )
    .await;
    assert_admin_resolved_requests(server, alice, bob).await;
}

async fn assert_admin_resolved_requests(server: &Server, alice: &Value, bob: &Value) {
    assert!(
        list_page(server, alice, &agents_path(), &[])
            .await
            .get("resolved_requests")
            .is_none()
    );
    assert_resolved_requests_guards(server, alice, bob).await;
    let alice_id = person_id_by_username(server, alice, "alice").await;
    let alice_web = api_helpers::create_password_session_ok(server, DEVICE_A).await;
    let (space, join_code) = create_ok_space_prompt(server, alice, "Resolved Joins").await;
    let space_id = space["id"].as_str().unwrap();
    let space_slug = space["slug"].as_str().unwrap();
    let client_id = server.register_client("Resolved Joins Tool").await;
    let (approved_tok, approved_id, approved_req) = open_and_decide_join(
        server,
        (&alice_web, alice),
        (&space, &join_code),
        (&client_id, "Resolved Approved", true),
    )
    .await;
    sleep(Duration::from_millis(15)).await;
    let (_, declined_id, declined_req) = open_and_decide_join(
        server,
        (&alice_web, alice),
        (&space, &join_code),
        (&client_id, "Resolved Declined", false),
    )
    .await;
    seed_pending_withdrawn_and_other_kinds(
        server,
        (alice, &alice_id),
        &approved_tok,
        (space_slug, &join_code, &client_id),
    )
    .await;
    let page = assert_resolved_initial_page(
        server,
        alice,
        (&space, &alice_id),
        (&approved_id, &approved_req),
        (&declined_id, &declined_req),
    )
    .await;
    assert_resolved_private_and_pagination(
        server,
        (alice, &alice_web, bob),
        (space_id, &join_code, &client_id),
        &page["resolved_requests"]["items"],
    )
    .await;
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
    assert_resolved_join_item(
        &items[0],
        (declined_req, space, alice_id),
        (declined_id, "Resolved Declined", false),
    );
    assert_resolved_join_item(
        &items[1],
        (approved_req, space, alice_id),
        (approved_id, "Resolved Approved", true),
    );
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

async fn create_ok_space_prompt(server: &Server, person: &Value, name: &str) -> (Value, String) {
    let created = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name": name, "agent_ok": true, "agent_role": "contributor"}),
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
    seed_resolved_task_approval(server, (alice, alice_id), agent, &task, space_slug).await;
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
    (alice, alice_id): (&Value, &str),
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
    assert_eq!(
        request(
            server,
            alice,
            Method::POST,
            &format!("{space_path}/requests/{app_id}/approve"),
            json!({}),
        )
        .await
        .status(),
        StatusCode::OK
    );
}

fn assert_resolved_join_item(
    item: &Value,
    (req_id, space, alice_id): (&str, &Value, &str),
    (agent_id, agent_name, approved): (&str, &str, bool),
) {
    assert_eq!(item["id"], req_id);
    assert!(item["key"].as_str().is_some_and(|k| k.starts_with("R-")));
    assert_eq!(item.get("short_link"), Some(&Value::Null));
    assert_eq!(item["kind"], "approval");
    assert_eq!(item["verb"], "approve");
    assert_eq!(
        item["space"],
        json!({"id": space["id"], "slug": space["slug"]})
    );
    assert_eq!(item["state"], "resolved");
    assert_eq!(
        item["asker"],
        json!({"kind": "agent", "id": agent_id, "name": agent_name, "sponsor": alice_id})
    );
    assert_eq!(
        item["target"],
        json!({"kind": "agent", "id": agent_id, "key": null, "title": agent_name, "version": 1})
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
                {"name": "Mark", "value": "self-described"},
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
            "CLI, Lorebay CLI"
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
    let (priv1, priv1_code) = create_ok_space_prompt(server, bob, "Bob Private Joins 1").await;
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
    let (priv2, priv2_code) = create_ok_space_prompt(server, bob, "Bob Private Joins 2").await;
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
    sleep(Duration::from_millis(15)).await;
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

async fn create_role_space(server: &Server, owner: &Value, name: &str, agent_role: &str) -> Value {
    let created = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name": name, "agent_ok": false, "agent_role": agent_role}),
            owner["access_token"].as_str(),
        )
        .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    created.json::<Value>().await.unwrap()
}

async fn assert_private_reads_only_precedence(server: &Server, alice: &Value, bob: &Value) {
    let bob_hidden_viewer = create_role_space(server, bob, "Bob Hidden Viewer", "viewer").await;
    let bob_hidden_contrib =
        create_role_space(server, bob, "Bob Hidden Contrib", "contributor").await;
    let alice_vis_viewer = create_role_space(server, alice, "Alice Visible Viewer", "viewer").await;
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
    assert_problem(
        disconnect_with_key(server, person, &Uuid::now_v7().to_string(), &replay_key).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let dc_exp = disconnect_with_key(server, person, &sid_exp, &replay_key).await;
    assert_eq!(dc_exp.status(), StatusCode::OK);
    assert_problem(
        idempotency::send(
            server,
            person,
            (
                Method::POST,
                &namespace_path(&format!("/sign-ins/{sid_exp}/disconnect")),
                &replay_key,
            ),
            json!({"confirm":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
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
    assert_eq!(
        server
            .log_out(person["access_token"].as_str())
            .await
            .status(),
        StatusCode::OK
    );
    assert_problem(
        disconnect_with_key(server, person, sid_exp, replay_key).await,
        StatusCode::UNAUTHORIZED,
        "cli_sign_in.ended",
    )
    .await;
}

#[tokio::test]
async fn list_agents_derives_status_and_sorts_by_attention() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let team = create_space(&server, &alice, "Team").await;
    let bob_space = create_space(&server, &bob, "Bob Space").await;
    let bob_slug = bob_space["slug"].as_str().unwrap();
    let active_task = seed_status_agents(&server, &alice, &bob, bob_slug).await;
    let page = list_page(&server, &alice, &agents_path(), &[]).await;
    let bob_id = person_id_by_username(&server, &alice, "bob").await;
    assert_status_fields(&page, &team, &bob_space, &active_task, &bob_id);
    assert_status_waiting_details(&server, &alice).await;
    assert_status_filters(&server, &alice, &team, bob_slug, &page).await;
    assert_quiet_and_request_waiting_statuses(&server, &alice).await;
    server.stop().await;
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

async fn assert_quiet_and_request_waiting_statuses(server: &Server, alice: &Value) {
    let alice_id = person_id_by_username(server, alice, "alice").await;
    let (q_quiet, g_question, h_approval) = (
        authorize_only(server, alice, "Q-Quiet").await,
        authorize_only(server, alice, "G-QuestionYou").await,
        authorize_only(server, alice, "H-ApprovalYou").await,
    );
    for (tok, name) in [
        (&q_quiet, "Q-Quiet"),
        (&g_question, "G-QuestionYou"),
        (&h_approval, "H-ApprovalYou"),
    ] {
        join_agent_in_space(server, alice, tok, "team", name).await;
    }
    let quiet_task = tasks::create(server, &q_quiet, "team", "Quiet work").await;
    let question_task = tasks::create(server, &g_question, "team", "Question work").await;
    assert_eq!(
        request(
            server,
            &g_question,
            Method::POST,
            &format!("{}/requests/ask", namespace_space_path("team")),
            json!({"task_id": question_task["task_id"], "wait": false, "to": alice_id, "question": "Which style?"}),
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    assert_eq!(
        request(
            server,
            &h_approval,
            Method::POST,
            &format!("{}/requests/ask-approval", namespace_space_path("team")),
            json!({"to": alice_id, "action": "Publish release"}),
        )
        .await
        .status(),
        StatusCode::CREATED
    );
    age_task_last_write(server, quiet_task["task_id"].as_str().unwrap(), 5).await;
    let quiet_page = wait_for_agent_status(server, alice, &[], ("Q-Quiet", "quiet")).await;
    assert_quiet_and_waiting_you_page(server, alice, &quiet_page, &q_quiet, &quiet_task).await;
}

async fn assert_quiet_and_waiting_you_page(
    server: &Server,
    alice: &Value,
    quiet_page: &Value,
    q_quiet: &Value,
    quiet_task: &Value,
) {
    assert_eq!(
        names(quiet_page),
        json!([
            "E-WaitYou",
            "G-QuestionYou",
            "H-ApprovalYou",
            "Q-Quiet",
            "B-Working",
            "C-WaitOther",
            "A-Idle",
            "D-Failed",
            "F-Disconnected"
        ])
    );
    assert_eq!(quiet_page["counts"]["status"]["quiet"], 1);
    assert_eq!(quiet_page["counts"]["status"]["waiting_on_you"], 3);
    let q_row = find_agent_item(quiet_page, "Q-Quiet");
    assert_eq!(q_row["status"], "quiet");
    assert!(q_row["last_write_at"].is_string());
    let only_quiet = list_page(server, alice, &agents_path(), &[("status", "quiet")]).await;
    assert_eq!(names(&only_quiet), json!(["Q-Quiet"]));
    for (agent, expected_kind) in [
        ("/G-QuestionYou", "question"),
        ("/H-ApprovalYou", "approval"),
    ] {
        let detail: Value = get_agent_detail(server, alice, agent)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(detail["status"], "waiting_on_you");
        assert_eq!(detail["waiting"].as_array().unwrap().len(), 1);
        assert_eq!(detail["waiting"][0]["kind"], expected_kind);
        assert!(detail["waiting"][0]["id"].is_string());
        assert!(detail["waiting"][0]["key"].is_string());
    }
    initialize(server, q_quiet, "2025-11-25").await;
    assert_quiet_cleared_on_checkpoint(server, alice, q_quiet, quiet_task).await;
}

async fn assert_quiet_cleared_on_checkpoint(
    server: &Server,
    alice: &Value,
    q_quiet: &Value,
    quiet_task: &Value,
) {
    call_version(
        server,
        q_quiet,
        "add_checkpoint",
        json!({"task_id": quiet_task["task_id"], "headline": "Resumed quiet work"}),
        "2025-11-25",
    )
    .await;
    let cleared = list_page(server, alice, &agents_path(), &[]).await;
    let q_after = find_agent_item(&cleared, "Q-Quiet");
    assert_eq!(q_after["status"], "working");
    assert!(q_after.get("last_write_at").is_none());
    assert_eq!(
        names(&cleared),
        json!([
            "E-WaitYou",
            "G-QuestionYou",
            "H-ApprovalYou",
            "B-Working",
            "C-WaitOther",
            "Q-Quiet",
            "A-Idle",
            "D-Failed",
            "F-Disconnected"
        ])
    );
}

async fn assert_status_waiting_details(server: &Server, alice: &Value) {
    for (agent, status) in [("/A-Idle", "idle"), ("/D-Failed", "idle")] {
        let detail: Value = get_agent_detail(server, alice, agent)
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(detail["status"], status);
    }
    let team_reqs = list_page(
        server,
        alice,
        &format!("{}/requests", namespace_space_path("team")),
        &[],
    )
    .await;
    let you_req = &team_reqs["items"][0];
    let e_detail: Value = get_agent_detail(server, alice, "/E-WaitYou")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        e_detail["waiting"],
        json!([{
            "id": you_req["id"],
            "key": you_req["key"],
            "kind": "proposal",
            "short_link": Value::Null,
        }])
    );
    let c_detail: Value = get_agent_detail(server, alice, "/C-WaitOther")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(c_detail["waiting"], json!([]));
}

async fn seed_status_agents(server: &Server, alice: &Value, bob: &Value, bob_slug: &str) -> Value {
    let (a_idle, b_working, c_wait_other, d_failed, e_wait_you, f_disc) = (
        authorize_only(server, alice, "A-Idle").await,
        authorize_only(server, alice, "B-Working").await,
        authorize_only(server, alice, "C-WaitOther").await,
        authorize_only(server, alice, "D-Failed").await,
        authorize_only(server, alice, "E-WaitYou").await,
        authorize_only(server, alice, "F-Disconnected").await,
    );
    let add_alice = request(
        server,
        bob,
        Method::POST,
        &format!("{}/members", namespace_space_path(bob_slug)),
        json!({"person": "alice", "role": "contributor"}),
    )
    .await;
    assert_eq!(add_alice.status(), StatusCode::CREATED);
    for (agent, name, space) in [
        (&a_idle, "A-Idle", "team"),
        (&b_working, "B-Working", "team"),
        (&c_wait_other, "C-WaitOther", bob_slug),
        (&d_failed, "D-Failed", "team"),
        (&e_wait_you, "E-WaitYou", "team"),
        (&f_disc, "F-Disconnected", "team"),
    ] {
        join_agent_in_space(server, alice, agent, space, name).await;
    }
    revoke(server, "F-Disconnected", alice["access_token"].as_str()).await;
    let active_task = tasks::create(server, &b_working, "team", "Work task").await;
    seed_status_tasks(
        server,
        alice,
        (&a_idle, &c_wait_other, &d_failed, &e_wait_you),
        bob_slug,
    )
    .await;
    active_task
}

async fn seed_status_tasks(
    server: &Server,
    alice: &Value,
    (a_idle, c_wait_other, d_failed, e_wait_you): (&Value, &Value, &Value, &Value),
    bob_slug: &str,
) {
    seed_agent_ended_task_tie(server, a_idle).await;
    let fail_task = tasks::create(server, d_failed, "team", "Fail task").await;
    let done_task = tasks::create(server, d_failed, "team", "Earlier done").await;
    finish_task_state(server, d_failed, "team", &done_task, ("done", None)).await;
    sleep(Duration::from_millis(2)).await;
    finish_task_state(
        server,
        d_failed,
        "team",
        &fail_task,
        ("failed", Some("boom")),
    )
    .await;
    let e_prior_fail = tasks::create(server, e_wait_you, "team", "Prior fail").await;
    finish_task_state(
        server,
        e_wait_you,
        "team",
        &e_prior_fail,
        ("failed", Some("prior")),
    )
    .await;
    let you_task = tasks::create(server, e_wait_you, "team", "Wait you").await;
    submit_agent_request(server, e_wait_you, "team", &you_task, "you.md").await;
    let other_task = tasks::create(server, c_wait_other, bob_slug, "Wait other").await;
    submit_agent_request(server, c_wait_other, bob_slug, &other_task, "other.md").await;
    assert_ordinary_proposal_stays_working(server, alice).await;
    initialize(server, c_wait_other, "2025-11-25").await;
    let people = list_page(server, alice, &namespace_path("/people"), &[]).await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"];
    let response = request(
        server,
        c_wait_other,
        Method::POST,
        &format!("{}/requests/ask", namespace_space_path(bob_slug)),
        json!({"task_id":other_task["task_id"],"wait":true,"to":to,"question":"Review?"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn seed_agent_ended_task_tie(server: &Server, agent: &Value) {
    let old_fail = tasks::create(server, agent, "team", "Earlier fail").await;
    finish_task_state(server, agent, "team", &old_fail, ("failed", Some("old"))).await;
    let done_task = tasks::create(server, agent, "team", "Done task").await;
    finish_task_state(server, agent, "team", &done_task, ("done", None)).await;
    let task_ids = [&old_fail, &done_task]
        .map(|task| decode_task_id(task["task_id"].as_str().unwrap()).unwrap());
    // Equal completion times cannot be requested through the task API.
    let database = server.directory.open_database().await;
    let updated = database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("ended_at"), Utc::now().fixed_offset())
                .and_where(Expr::col(Alias::new("random_id")).is_in(task_ids))
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(updated.rows_affected(), 2);
    database.close().await.unwrap();
}

async fn assert_ordinary_proposal_stays_working(server: &Server, alice: &Value) {
    let page = list_page(server, alice, &agents_path(), &[]).await;
    let items = page["items"].as_array().unwrap();
    let c_item = items.iter().find(|i| i["name"] == "C-WaitOther").unwrap();
    assert_eq!(c_item["status"], "working");
    assert_eq!(
        page["counts"]["status"],
        json!({
            "waiting_on_you": 1,
            "quiet": 0,
            "waiting_on": 0,
            "working": 2,
            "idle": 2
        })
    );
    let working = list_page(server, alice, &agents_path(), &[("status", "working")]).await;
    assert_eq!(names(&working), json!(["B-Working", "C-WaitOther"]));
}

async fn finish_task_state(
    server: &Server,
    agent: &Value,
    space: &str,
    task: &Value,
    (state, reason): (&str, Option<&str>),
) {
    let id = task["task_id"].as_str().unwrap();
    let (suffix, mut body) = if state == "canceled" {
        ("cancel", json!({}))
    } else {
        ("finish", json!({"state": state}))
    };
    if state == "done" {
        body["result"] = json!({"headline": "Done"});
    }
    if let Some(reason) = reason {
        body["reason"] = if state == "canceled" {
            json!({"code": "wont_do", "words": reason})
        } else {
            json!(reason)
        };
    }
    let response = request(
        server,
        agent,
        Method::POST,
        &format!("{}/tasks/{id}/{suffix}", namespace_space_path(space)),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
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

fn assert_status_fields(
    page: &Value,
    team: &Value,
    bob_space: &Value,
    active_task: &Value,
    bob_id: &str,
) {
    assert_eq!(
        names(page),
        json!([
            "E-WaitYou",
            "B-Working",
            "C-WaitOther",
            "A-Idle",
            "D-Failed",
            "F-Disconnected"
        ])
    );
    assert_eq!(page["total"], 5);
    assert_eq!(
        page["counts"]["status"],
        json!({
            "waiting_on_you": 1,
            "quiet": 0,
            "waiting_on": 1,
            "working": 1,
            "idle": 2
        })
    );
    let team_space = json!([{"id": team["id"], "slug": team["slug"], "name": team["name"], "role": "contributor"}]);
    let other_space = json!([{"id": bob_space["id"], "slug": bob_space["slug"], "name": bob_space["name"], "role": "contributor"}]);
    let items = page["items"].as_array().unwrap();
    assert_eq!(items[0]["status"], "waiting_on_you");
    assert_eq!(items[0]["spaces"], team_space);
    assert_eq!(items[1]["status"], "working");
    assert_eq!(items[1]["spaces"], team_space);
    assert_eq!(
        items[1]["current_task"],
        json!({
            "task_id": active_task["task_id"],
            "key": active_task["key"],
            "space": {"id": team["id"], "slug": team["slug"], "name": team["name"]}
        })
    );
    assert_eq!(items[2]["status"], "waiting_on");
    assert_eq!(items[2]["waiting_on"], bob_id);
    assert_eq!(items[2]["waiting_on_name"], "bob");
    assert_eq!(items[2]["spaces"], other_space);
    assert_eq!(items[2]["current_task"]["space"]["id"], bob_space["id"]);
    assert_eq!(items[3]["status"], "idle");
    assert_eq!(items[3].get("current_task"), Some(&Value::Null));
    assert!(items[3]["last_task_at"].is_string());
    assert_eq!(items[4]["status"], "idle");
    assert_eq!(items[4].get("current_task"), Some(&Value::Null));
    assert!(items[4]["last_task_at"].is_string());
    assert_eq!(items[5]["connection"], "disconnected");
    assert_eq!(items[5].get("current_task"), Some(&Value::Null));
}

async fn assert_status_filters(
    server: &Server,
    alice: &Value,
    team: &Value,
    bob_slug: &str,
    full_page: &Value,
) {
    let filtered = list_page(
        server,
        alice,
        &agents_path(),
        &[("status", "waiting_on_you"), ("status", "idle")],
    )
    .await;
    assert_eq!(
        names(&filtered),
        json!(["E-WaitYou", "A-Idle", "D-Failed", "F-Disconnected"])
    );
    let only_working = list_page(server, alice, &agents_path(), &[("status", "working")]).await;
    assert_eq!(names(&only_working), json!(["B-Working"]));
    let only_waiting = list_page(server, alice, &agents_path(), &[("status", "waiting_on")]).await;
    assert_eq!(names(&only_waiting), json!(["C-WaitOther"]));
    let in_bob_space = list_page(server, alice, &agents_path(), &[("space", bob_slug)]).await;
    assert_eq!(names(&in_bob_space), json!(["C-WaitOther"]));
    let in_both = list_page(
        server,
        alice,
        &agents_path(),
        &[("space", bob_slug), ("space", team["id"].as_str().unwrap())],
    )
    .await;
    assert_eq!(
        names(&in_both),
        json!([
            "E-WaitYou",
            "B-Working",
            "C-WaitOther",
            "A-Idle",
            "D-Failed"
        ])
    );
    let expected_ids: Vec<&str> = full_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    let walked = walk(server, alice, &agents_path(), "1", 6).await;
    let walked_ids: Vec<&str> = walked
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(walked_ids, expected_ids);
    let by_name = list_page(server, alice, &agents_path(), &[("sort", "name")]).await;
    assert_eq!(
        names(&by_name),
        json!([
            "A-Idle",
            "B-Working",
            "C-WaitOther",
            "D-Failed",
            "E-WaitYou",
            "F-Disconnected"
        ])
    );
}

#[tokio::test]
async fn list_agents_derives_connection_states_and_filters() {
    let server = Server::configured_with_users(
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["timers"]["sign_in_unused"] = json!("2s");
        },
    )
    .await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let (viewer, contrib, capped) = seed_connection_spaces(&server, &alice, &bob).await;
    let b_needs = authorize_only(&server, &alice, "B-NeedsSignIn").await;
    join_agent_in_space(&server, &alice, &b_needs, "contrib-space", "B-NeedsSignIn").await;
    server
        .expire_oauth_credential("agent_sign_in", "refresh_expires_at")
        .await;
    let a_unused_client = server.register_client("A-Unused").await;
    let a_unused =
        exchange_client_with(&server, &a_unused_client, &alice, REDIRECT_URI, Some(false)).await;
    let c_wait_ok = authorize_only(&server, &alice, "C-WaitOk").await;
    let d_reads = authorize_only(&server, &alice, "D-ReadsOnly").await;
    let e_conn = authorize_only(&server, &alice, "E-Connected").await;
    let f_capped = authorize_only(&server, &alice, "F-SponsorCapped").await;
    let pending = join_connection_agents(
        &server,
        &alice,
        (&a_unused, &c_wait_ok, &d_reads, &e_conn, &f_capped),
    )
    .await;
    sleep(Duration::from_millis(2200)).await;
    for active in [&d_reads, &e_conn, &f_capped] {
        initialize(&server, active, "2025-11-25").await;
        call_version(&server, active, "list_spaces", json!({}), "2025-11-25").await;
    }
    assert_connection_states(&server, &alice, (&viewer, &contrib, &capped)).await;
    authorize_for_client(&server, &a_unused_client, &alice).await;
    let after_fresh = list_page(&server, &alice, &agents_path(), &[("sort", "name")]).await;
    let a_after = after_fresh["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "A-Unused")
        .unwrap();
    assert_eq!(a_after["connection"], "connected");
    join_agent_in_space(&server, &alice, &c_wait_ok, "contrib-space", "C-WaitOk").await;
    assert_join_withdrawal(&server, &c_wait_ok, &pending, (&alice, &bob)).await;
    server.stop().await;
}

async fn authorize_only(server: &Server, person: &Value, name: &str) -> Value {
    let client = server.register_client(name).await;
    exchange_client_with(server, &client, person, REDIRECT_URI, Some(false)).await
}

async fn seed_connection_spaces(
    server: &Server,
    alice: &Value,
    bob: &Value,
) -> (Value, Value, Value) {
    let approval = server
        .json(
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name": "Approval Space", "agent_ok": true, "agent_role": "contributor"}),
            alice["access_token"].as_str(),
        )
        .await;
    assert_eq!(approval.status(), StatusCode::CREATED);
    let viewer = create_role_space(server, alice, "Viewer Space", "viewer").await;
    let contrib = create_role_space(server, alice, "Contrib Space", "contributor").await;
    let capped = create_role_space(server, bob, "Capped Space", "contributor").await;
    let add_alice = request(
        server,
        bob,
        Method::POST,
        &format!("{}/members", namespace_space_path("capped-space")),
        json!({"person": "alice", "role": "viewer"}),
    )
    .await;
    assert_eq!(add_alice.status(), StatusCode::CREATED);
    (viewer, contrib, capped)
}

async fn join_connection_agents(
    server: &Server,
    alice: &Value,
    (unused, wait_ok, reads_only, connected, capped): (&Value, &Value, &Value, &Value, &Value),
) -> Value {
    join_agent_in_space(server, alice, unused, "contrib-space", "A-Unused").await;
    join_agent_in_space(server, alice, reads_only, "viewer-space", "D-ReadsOnly").await;
    join_agent_in_space(server, alice, connected, "viewer-space", "E-Connected").await;
    join_agent_in_space(server, alice, connected, "contrib-space", "E-Connected").await;
    join_agent_in_space(server, alice, capped, "capped-space", "F-SponsorCapped").await;
    let prompt = server
        .internal(
            Method::GET,
            "/v1/namespaces/team/spaces/approval-space/join-prompt?tool=other",
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let pending = server
        .json(
            Method::POST,
            &format!("{}/join", namespace_space_path("approval-space")),
            json!({"name": "C-WaitOk", "code": prompt["join_code"]}),
            wait_ok["access_token"].as_str(),
        )
        .await;
    assert_eq!(pending.status(), StatusCode::ACCEPTED);
    pending.json::<Value>().await.unwrap()
}

async fn assert_join_withdrawal(
    server: &Server,
    agent: &Value,
    pending: &Value,
    people: (&Value, &Value),
) {
    let id = pending["admission"]["request"].as_str().unwrap();
    let path = namespace_path(&format!("/requests/{id}/withdraw"));
    assert_join_reads_refused(server, agent, id).await;
    let (first, http_key) = idempotency::replay(
        server,
        agent,
        (Method::POST, &path),
        (json!({}), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(first["agent_join"]["state"], "removed");
    assert_eq!(
        request(server, agent, Method::POST, &path, json!({}))
            .await
            .json::<Value>()
            .await
            .unwrap(),
        first
    );
    let args = json!({"request_id":id,"idempotency_key":Uuid::now_v7()});
    let mut replay = call(server, agent, "withdraw_request", args.clone()).await;
    replay.as_object_mut().unwrap().remove("arrived");
    assert_eq!(replay["status"], "withdrawn");
    assert_eq!(
        call(server, agent, "withdraw_request", args.clone()).await,
        replay
    );
    assert_join_reads_refused(server, agent, id).await;
    remove_join_sponsor(server, people).await;
    assert_join_replay_revoked(server, agent, (&path, &http_key), args).await;
}

async fn assert_join_reads_refused(server: &Server, agent: &Value, id: &str) {
    for path in [
        namespace_path(&format!("/requests/{id}")),
        format!("{}/requests/{id}", namespace_space_path("approval-space")),
    ] {
        let response = request(server, agent, Method::GET, &path, Value::Null).await;
        assert!(response.status().is_client_error());
    }
    let error = call_error(server, agent, "get_request", json!({"request_id":id})).await;
    assert!(error["code"].is_string());
}

async fn remove_join_sponsor(server: &Server, (sponsor, other): (&Value, &Value)) {
    let members = format!("{}/members", namespace_space_path("approval-space"));
    for (method, path, body, expected) in [
        (
            Method::POST,
            members.clone(),
            json!({"person":"bob", "role":"contributor"}),
            StatusCode::CREATED,
        ),
        (
            Method::PATCH,
            format!("{members}/bob"),
            json!({"role":"owner"}),
            StatusCode::OK,
        ),
    ] {
        assert_eq!(
            request(server, sponsor, method, &path, body).await.status(),
            expected
        );
    }
    assert_eq!(
        request(
            server,
            other,
            Method::DELETE,
            &format!("{members}/alice"),
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
}

async fn assert_join_replay_revoked(
    server: &Server,
    agent: &Value,
    (path, key): (&str, &str),
    args: Value,
) {
    assert_problem(
        idempotency::send(server, agent, (Method::POST, path, key), json!({})).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(
        call_error(server, agent, "withdraw_request", args).await["code"],
        "not_found.generic"
    );
}

async fn assert_connection_states(
    server: &Server,
    alice: &Value,
    (viewer, contrib, capped): (&Value, &Value, &Value),
) {
    let page = list_page(server, alice, &agents_path(), &[("sort", "name")]).await;
    let items = page["items"].as_array().unwrap();
    let by_name = |name: &str| items.iter().find(|item| item["name"] == name).unwrap();
    assert_eq!(by_name("A-Unused")["connection"], "unused");
    assert_eq!(by_name("B-NeedsSignIn")["connection"], "needs_sign_in");
    assert!(by_name("B-NeedsSignIn")["vendor"].get("strength").is_none());
    let needs_detail: Value = get_agent_detail(server, alice, "/B-NeedsSignIn")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(needs_detail["connection"], "needs_sign_in");
    assert!(needs_detail["vendor"].get("strength").is_none());
    assert_eq!(by_name("C-WaitOk")["connection"], "waiting_for_ok");
    assert_eq!(by_name("C-WaitOk")["status"], "waiting_on_you");
    assert_eq!(by_name("C-WaitOk")["awaiting_first_space"], false);
    assert_wait_ok_detail(server, alice).await;
    assert_eq!(by_name("D-ReadsOnly")["connection"], "reads_only");
    assert_eq!(
        by_name("D-ReadsOnly")["spaces"],
        json!([{"id": viewer["id"], "slug": viewer["slug"], "name": viewer["name"], "role": "viewer"}])
    );
    assert_eq!(by_name("E-Connected")["connection"], "connected");
    assert_eq!(
        by_name("E-Connected")["spaces"],
        json!([
            {"id": contrib["id"], "slug": contrib["slug"], "name": contrib["name"], "role": "contributor"},
            {"id": viewer["id"], "slug": viewer["slug"], "name": viewer["name"], "role": "viewer"}
        ])
    );
    assert_eq!(by_name("F-SponsorCapped")["connection"], "reads_only");
    assert_eq!(
        by_name("F-SponsorCapped")["spaces"],
        json!([{"id": capped["id"], "slug": capped["slug"], "name": capped["name"], "role": "viewer"}])
    );
    let filtered = list_page(
        server,
        alice,
        &agents_path(),
        &[
            ("connection", "reads_only"),
            ("connection", "waiting_for_ok"),
        ],
    )
    .await;
    assert_eq!(
        names(&filtered),
        json!(["C-WaitOk", "D-ReadsOnly", "F-SponsorCapped"])
    );
}

async fn assert_wait_ok_detail(server: &Server, alice: &Value) {
    let wait_ok_detail: Value = get_agent_detail(server, alice, "/C-WaitOk")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(wait_ok_detail["status"], "waiting_on_you");
    assert_eq!(wait_ok_detail["connection"], "waiting_for_ok");
    let waiting = wait_ok_detail["waiting"].as_array().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["kind"], "approval");
    let request_id = waiting[0]["id"].as_str().unwrap();
    let request_key = waiting[0]["key"].as_str().unwrap();
    assert!(!request_id.is_empty() && !request_key.is_empty());
    let detail: Value = get_agent_detail(server, alice, &format!("/../requests/{request_key}"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(detail["kind"], "approval");
    assert_eq!(
        detail["words"]["action"],
        "C-WaitOk's request to work in Approval Space"
    );
    assert_eq!(detail["words"]["values"][2]["name"], "Mark");
    assert_eq!(detail["words"]["values"][2]["value"], "self-described");
    assert_eq!(detail["decisions"][0]["operation"], "ok_agent");
    assert_eq!(detail["decisions"][0]["channel_limit"], "step_up_or_web");
    assert_eq!(detail["decisions"][1]["operation"], "decline_agent");
    let ns = agents_path().trim_end_matches("/agents").to_owned();
    for path in [
        format!("{ns}/requests?kind=approval"),
        format!("{ns}/spaces/approval-space/requests"),
        format!("{ns}/requests?view=waiting&kind=approval"),
    ] {
        let rows: Value = request(server, alice, Method::GET, &path, Value::Null)
            .await
            .json()
            .await
            .unwrap();
        let items = rows["items"]
            .as_array()
            .or_else(|| rows.as_array())
            .unwrap();
        assert!(
            items
                .iter()
                .any(|row| row["id"] == request_id && row["kind"] == "approval"),
            "{path}: {rows}"
        );
    }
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
    let bob_uuid_tok = authorize_for(server, bob, alice_id).await;
    let bob_uuid_id = named_agent_id(server, &bob_uuid_tok).await;
    let bob_detail: Value = get_agent_detail(server, bob, &format!("/{alice_id}"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(bob_detail["id"], bob_uuid_id);
    let bob_stop: Value = prompt_request(server, bob, alice_id, "?kind=stop")
        .await
        .json()
        .await
        .unwrap();
    assert!(
        bob_stop["prompt"]
            .as_str()
            .unwrap()
            .contains(&format!("Stopping happens in {alice_id}'s own chat.")),
        "{bob_stop}"
    );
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
    assert_admin_uuid_name_precedence(server, alice, &all_items).await;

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
    assert_uuid_name_and_weakest_strength(server, alice).await;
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

async fn assert_admin_uuid_name_precedence(server: &Server, alice: &Value, all_items: &[Value]) {
    let alice_only_id = all_items
        .iter()
        .find(|row| row["name"] == "Alice only")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let bob_uuid_named = all_items
        .iter()
        .find(|row| row["name"] == alice_only_id)
        .unwrap();
    let precedence: Value = get_agent_detail(server, alice, &format!("/{alice_only_id}"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(precedence["id"], alice_only_id);
    assert_agent_not_found(
        get_agent_detail(server, alice, &format!("/{alice_only_id}?sponsor=bob")).await,
    )
    .await;
    let bob_uuid_id = bob_uuid_named["id"].as_str().unwrap();
    let bob_by_id: Value = get_agent_detail(server, alice, &format!("/{bob_uuid_id}?sponsor=bob"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(bob_by_id["id"], bob_uuid_id);
}

fn bob_id_in(items: &[Value]) -> &str {
    items.iter().find(|row| row["name"] == "Bob only").unwrap()["sponsor"]
        .as_str()
        .unwrap()
}

async fn assert_uuid_name_and_weakest_strength(server: &Server, alice: &Value) {
    assert_uuid_agent_name(server, alice).await;
    assert_weakest_vendor_strength(server, alice).await;
}

async fn assert_uuid_agent_name(server: &Server, alice: &Value) {
    let uuid_name = "019b0200-0000-7000-8000-000000000099";
    let uuid_agent = authorize_for(server, alice, uuid_name).await;
    let uuid_id = named_agent_id(server, &uuid_agent).await;
    let by_uuid_name = get_agent_detail(server, alice, &format!("/{uuid_name}")).await;
    assert_eq!(by_uuid_name.status(), StatusCode::OK);
    assert_eq!(by_uuid_name.json::<Value>().await.unwrap()["id"], uuid_id);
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
    assert!(disc_body["agent"].get("waiting").is_none());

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
async fn get_agent_prompt_renders_prompts_and_selects_latest_space() {
    let server = two_people().await;
    let cli = server.tokens().await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let bob = login(&server, "bob").await;
    let space_a = create_space(&server, &cli, "Space A").await;
    let space_b = create_space(&server, &cli, "Space B").await;
    let join_code_a = space_join_code(&server, &cli, "space-a").await;
    let zero = authorize_only(&server, &cli, "Prompt Bot").await;
    join_agent_in_space(&server, &cli, &zero, "space-a", "Prompt Bot").await;
    let zero_id = named_agent_id(&server, &zero).await;
    let rm_initial = request(
        &server,
        &cli,
        Method::DELETE,
        &format!("{}/agents/{zero_id}", namespace_space_path("space-a")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(rm_initial.status(), StatusCode::OK);
    let _other_tok = authorize_only(&server, &cli, "Taken Name").await;
    join_agent_in_space(&server, &cli, &_other_tok, "space-a", "Taken Name").await;

    assert_zero_space_prompts(&server, (&web, &cli), &zero_id).await;
    assert_b2_rejoin_rename_prompt(&server, (&web, &cli), &zero, (&zero_id, &join_code_a)).await;
    let _ = (space_a, space_b);
    assert_prompt_task_flows(&server, &cli, &zero, &zero_id).await;
    assert_prompt_boundary_checks(&server, (&web, &cli, &bob), &zero, &zero_id).await;
    server.stop().await;
}

async fn space_join_code(server: &Server, person: &Value, slug: &str) -> String {
    server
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
        .unwrap()["join_code"]
        .as_str()
        .unwrap()
        .to_owned()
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

async fn web_prompt_request(server: &Server, web: &Value, agent: &str, query: &str) -> Response {
    server
        .internal(
            Method::GET,
            &format!("{}/{agent}/prompt{query}", agents_path()),
            "127.0.0.1",
        )
        .bearer_auth(web["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
}

async fn assert_zero_space_prompts(server: &Server, (web, cli): (&Value, &Value), agent_id: &str) {
    let rename_err = assert_problem(
        web_prompt_request(server, web, agent_id, "?kind=rename&name=NewName").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(rename_err["exit_code"], 2);
    assert_eq!(
        rename_err["detail"],
        "Prompt Bot is in no space; rename it once it joins one."
    );
    assert_eq!(rename_err["errors"][0]["detail"], rename_err["detail"]);

    let follow: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        follow,
        json!({"kind": "follow_up", "prompt": "Follow up on your recent work in Lorebay."})
    );
    let stop: Value = web_prompt_request(server, web, agent_id, "?kind=stop")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        stop,
        json!({
            "kind": "stop",
            "prompt": "Finish your current work, then stop.\nStopping happens in Prompt Bot's own chat."
        })
    );
}

async fn assert_b2_rejoin_rename_prompt(
    server: &Server,
    (web, cli): (&Value, &Value),
    agent_tok: &Value,
    (agent_id, code_a): (&str, &str),
) {
    join_agent_in_space(server, cli, agent_tok, "space-a", "Prompt Bot").await;
    sleep(Duration::from_millis(20)).await;
    join_agent_in_space(server, cli, agent_tok, "space-b", "Prompt Bot").await;
    let rm = request(
        server,
        cli,
        Method::DELETE,
        &format!("{}/agents/{agent_id}", namespace_space_path("space-a")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(rm.status(), StatusCode::OK);
    sleep(Duration::from_millis(20)).await;
    join_agent_in_space(server, cli, agent_tok, "space-a", "Prompt Bot").await;

    let code_b = space_join_code(server, cli, "space-b").await;
    assert_rename_prompt_and_join(server, (web, cli), agent_tok, (agent_id, code_a, &code_b)).await;
}

async fn assert_rename_prompt_and_join(
    server: &Server,
    (web, cli): (&Value, &Value),
    agent_tok: &Value,
    (agent_id, code_a, code_b): (&str, &str, &str),
) {
    let web_resp = web_prompt_request(
        server,
        web,
        "Prompt%20Bot",
        "?kind=rename&name=Renamed%20Bot",
    )
    .await;
    assert_eq!(web_resp.status(), StatusCode::OK);
    let body: Value = web_resp.json().await.unwrap();
    assert_eq!(body["kind"], "rename");
    let prompt = body["prompt"].as_str().unwrap();
    let json_start = prompt.find('{').unwrap();
    let json_end = prompt.rfind('}').unwrap();
    let rename_args: Value = serde_json::from_str(&prompt[json_start..=json_end]).unwrap();
    assert_eq!(
        rename_args,
        json!({
            "name": "Renamed Bot",
            "code": code_a,
            "rename_of": agent_id
        })
    );
    assert!(!prompt.contains(code_b), "{prompt}");

    let cli_resp = prompt_request(
        server,
        cli,
        "Prompt%20Bot",
        "?kind=rename&name=Renamed%20Bot",
    )
    .await;
    assert_eq!(cli_resp.status(), StatusCode::OK);
    assert_eq!(cli_resp.json::<Value>().await.unwrap(), body);

    let before_detail: Value = get_agent_detail(server, cli, &format!("/{agent_id}"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(before_detail["name"], "Prompt Bot");

    let taken = assert_problem(
        web_prompt_request(server, web, agent_id, "?kind=rename&name=Taken%20Name").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(taken["errors"][0]["field"], "name");
    assert_eq!(taken["errors"][0]["code"], "taken");

    initialize(server, agent_tok, "2025-11-25").await;
    let renamed = call_version(server, agent_tok, "join_space", rename_args, "2025-11-25").await;
    assert_eq!(renamed["agent"]["name"], "Renamed Bot");
}

async fn assert_prompt_task_flows(server: &Server, cli: &Value, agent_tok: &Value, agent_id: &str) {
    assert_no_task_prompts(server, cli, agent_id).await;
    let task = tasks::create(server, agent_tok, "space-a", "Prompt work").await;
    let key = task["key"].as_str().unwrap();
    assert_live_prompts(server, cli, agent_id, key).await;

    finish_task_state(server, agent_tok, "space-a", &task, ("done", None)).await;
    let follow_done: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        follow_done["prompt"],
        format!("Follow up on {key} in Space A from its recorded result and checkpoints.")
    );
    assert_waiting_vs_ended_prompts(server, cli, agent_tok, agent_id, &task).await;
    assert_retry_and_failed_follow_up(server, cli, agent_tok, agent_id).await;
}

async fn assert_no_task_prompts(server: &Server, cli: &Value, agent_id: &str) {
    let stop_none: Value = prompt_request(server, cli, agent_id, "?kind=stop")
        .await
        .json()
        .await
        .unwrap();
    assert!(stop_none["prompt"].as_str().unwrap().starts_with(
        "Finish your current work, then stop.\nStopping happens in Renamed Bot's own chat."
    ));
    let follow_none: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        follow_none["prompt"],
        "Follow up on your recent work in Lorebay."
    );
}

async fn assert_live_prompts(server: &Server, cli: &Value, agent_id: &str, key: &str) {
    let stop_live: Value = prompt_request(server, cli, agent_id, "?kind=stop")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        stop_live["prompt"],
        format!("Finish {key}, then stop.\nStopping happens in Renamed Bot's own chat.")
    );
    let follow_live: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        follow_live["prompt"],
        format!("Continue {key} in Space A from its latest checkpoint.")
    );
}

async fn assert_non_failed_retry(server: &Server, cli: &Value, agent_id: &str, task: &Value) {
    let non_failed = assert_problem(
        prompt_request(
            server,
            cli,
            agent_id,
            &format!("?kind=retry&task={}", task["task_id"].as_str().unwrap()),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(non_failed["errors"][0]["code"], "invalid");
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario includes request-backed Waiting setup and the existing task workflow"
)]
async fn assert_waiting_vs_ended_prompts(
    server: &Server,
    cli: &Value,
    agent_tok: &Value,
    agent_id: &str,
    done_task: &Value,
) {
    assert_non_failed_retry(server, cli, agent_id, done_task).await;

    let waiting_task = tasks::create(server, agent_tok, "space-a", "Waiting work").await;
    let waiting_id = waiting_task["task_id"].as_str().unwrap();
    let waiting_key = waiting_task["key"].as_str().unwrap();
    let people = list_page(server, cli, &namespace_path("/people"), &[]).await;
    let to = &people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap()["id"];
    let response = request(
        server,
        agent_tok,
        Method::POST,
        &format!("{}/requests/ask", namespace_space_path("space-a")),
        json!({"task_id":waiting_id,"wait":true,"to":to,"question":"Review?"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    sleep(Duration::from_millis(20)).await;
    let canceled = tasks::create(server, agent_tok, "space-a", "Canceled work").await;
    let canceled_key = canceled["key"].as_str().unwrap();
    finish_task_state(
        server,
        agent_tok,
        "space-a",
        &canceled,
        ("canceled", Some("Stopped")),
    )
    .await;

    let stop_wait: Value = prompt_request(server, cli, agent_id, "?kind=stop")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        stop_wait["prompt"],
        format!("Finish {waiting_key}, then stop.\nStopping happens in Renamed Bot's own chat.")
    );
    let follow_canceled: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        follow_canceled["prompt"],
        format!(
            "Start a new task in Space A linked to {canceled_key} (`follows_up`) to continue from its recorded ending."
        )
    );
    resume_and_finish_waiting_task(
        server,
        cli,
        agent_tok,
        agent_id,
        (&waiting_task, waiting_key),
    )
    .await;
}

async fn resume_and_finish_waiting_task(
    server: &Server,
    cli: &Value,
    agent_tok: &Value,
    agent_id: &str,
    (waiting_task, waiting_key): (&Value, &str),
) {
    let waiting_id = waiting_task["task_id"].as_str().unwrap();
    sleep(Duration::from_millis(20)).await;
    let read = list_page(
        server,
        cli,
        &format!("{}/tasks/{waiting_id}", namespace_space_path("space-a")),
        &[],
    )
    .await;
    for id in read["waiting_requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|request| request["id"].as_str().unwrap())
    {
        let response = request(
            server,
            cli,
            Method::POST,
            &format!("{}/requests/{id}/answer", namespace_space_path("space-a")),
            json!({"text":"Proceed"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    call_version(
        server,
        agent_tok,
        "add_checkpoint",
        json!({"task_id": waiting_id, "headline": "Resumed waiting work"}),
        "2025-11-25",
    )
    .await;
    assert_live_prompts(server, cli, agent_id, waiting_key).await;
    finish_task_state(server, agent_tok, "space-a", waiting_task, ("done", None)).await;
}

async fn assert_retry_and_failed_follow_up(
    server: &Server,
    cli: &Value,
    agent_tok: &Value,
    agent_id: &str,
) {
    sleep(Duration::from_millis(20)).await;
    let failed = tasks::create(server, agent_tok, "space-a", "Failing work").await;
    let failed_id = failed["task_id"].as_str().unwrap();
    call_version(
        server,
        agent_tok,
        "add_checkpoint",
        json!({"task_id": failed_id, "headline":"Earlier checkpoint", "body": "**Next:** Old checkpoint step"}),
        "2025-11-25",
    )
    .await;
    sleep(Duration::from_millis(5)).await;
    call_version(
        server,
        agent_tok,
        "add_checkpoint",
        json!({"task_id": failed_id, "headline":"Retry checkpoint", "body": "**Next:** Check retry logs"}),
        "2025-11-25",
    )
    .await;
    sleep(Duration::from_millis(5)).await;
    call_version(
        server,
        agent_tok,
        "change_task",
        json!({"task_id": failed_id, "result": {"next": "Stale result step", "open": [{"kind": "note", "text": "Needs staging key"}]}}),
        "2025-11-25",
    )
    .await;
    call_version(
        server,
        agent_tok,
        "finish_task",
        json!({"task_id": failed_id, "state": "failed", "reason": "Stuck", "next": "Verify imported rows"}),
        "2025-11-25",
    )
    .await;

    assert_retry_prompts_for_failed_task(server, cli, agent_tok, agent_id, &failed).await;
    assert_reverse_retry_order(
        server,
        cli,
        agent_tok,
        agent_id,
        Some("**Next:** Newer checkpoint step"),
    )
    .await;
    assert_reverse_retry_order(server, cli, agent_tok, agent_id, None).await;
    assert_bare_retry_and_ambiguous_key(server, cli, agent_tok, agent_id).await;
}

async fn assert_reverse_retry_order(
    server: &Server,
    cli: &Value,
    agent_tok: &Value,
    agent_id: &str,
    body: Option<&str>,
) {
    let rev = tasks::create(server, agent_tok, "space-a", "Reverse failing").await;
    let rev_id = rev["task_id"].as_str().unwrap();
    let result = if body.is_some() {
        json!({"next": "Stale result step", "open": [{"kind": "note", "text": "Needs staging token"}]})
    } else {
        json!({"open": [{"kind": "note", "text": "Needs staging token"}]})
    };
    call_version(
        server,
        agent_tok,
        "change_task",
        json!({"task_id": rev_id, "result": result}),
        "2025-11-25",
    )
    .await;
    sleep(Duration::from_millis(5)).await;
    call_version(
        server,
        agent_tok,
        "add_checkpoint",
        json!({"task_id": rev_id, "headline":"Earlier reverse checkpoint", "body": "**Next:** Old reverse step"}),
        "2025-11-25",
    )
    .await;
    sleep(Duration::from_millis(5)).await;
    let mut checkpoint = json!({"task_id":rev_id,"headline":"Headline-only fallback"});
    if let Some(body) = body {
        checkpoint["body"] = json!(body);
    }
    call_version(
        server,
        agent_tok,
        "add_checkpoint",
        checkpoint,
        "2025-11-25",
    )
    .await;
    finish_task_state(
        server,
        agent_tok,
        "space-a",
        &rev,
        ("failed", Some("Reversed")),
    )
    .await;
    let prompt: Value =
        prompt_request(server, cli, agent_id, &format!("?kind=retry&task={rev_id}"))
            .await
            .json()
            .await
            .unwrap();
    let text = prompt["prompt"].as_str().unwrap();
    assert_retry_checkpoint_text(text, body);
}

fn assert_retry_checkpoint_text(text: &str, body: Option<&str>) {
    if body.is_some() {
        assert!(
            text.contains("Last next step: Newer checkpoint step"),
            "{text}"
        );
    } else {
        assert!(
            text.contains("Last next step: Headline-only fallback"),
            "{text}"
        );
    }
    assert!(!text.contains("Stale result step"), "{text}");
    assert!(!text.contains("Old reverse step"), "{text}");
    assert!(
        text.contains("What it needs: Needs staging token"),
        "{text}"
    );
}

async fn assert_retry_prompts_for_failed_task(
    server: &Server,
    cli: &Value,
    _agent_tok: &Value,
    agent_id: &str,
    failed: &Value,
) {
    let failed_key = failed["key"].as_str().unwrap();
    let failed_id = failed["task_id"].as_str().unwrap();
    let follow_failed: Value = prompt_request(server, cli, agent_id, "?kind=follow_up")
        .await
        .json()
        .await
        .unwrap();
    let follow_text = follow_failed["prompt"].as_str().unwrap();
    assert!(follow_text.contains(failed_key), "{follow_text}");
    assert!(follow_text.contains("follows_up"), "{follow_text}");
    assert!(!follow_text.contains("Pick up"), "{follow_text}");

    let retry_by_key: Value = prompt_request(
        server,
        cli,
        agent_id,
        &format!("?kind=retry&task={failed_key}"),
    )
    .await
    .json()
    .await
    .unwrap();
    let retry_by_id: Value = prompt_request(
        server,
        cli,
        agent_id,
        &format!("?kind=retry&task={failed_id}"),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(retry_by_key, retry_by_id);
    let retry_text = retry_by_key["prompt"].as_str().unwrap();
    assert!(retry_text.contains(failed_key), "{retry_text}");
    assert!(retry_text.contains("Space A"), "{retry_text}");
    assert!(
        retry_text.contains("Last next step: Verify imported rows"),
        "{retry_text}"
    );
    assert!(!retry_text.contains("Check retry logs"), "{retry_text}");
    assert!(!retry_text.contains("Old checkpoint step"), "{retry_text}");
    assert!(retry_text.contains("Needs staging key"), "{retry_text}");
    assert!(
        retry_text.contains(&format!("leave {failed_key} Failed")),
        "{retry_text}"
    );
    let stored_failed = list_page(
        server,
        cli,
        &format!("{}/tasks/{failed_key}", namespace_space_path("space-a")),
        &[],
    )
    .await;
    assert_eq!(stored_failed["state"], "failed");
}

async fn assert_bare_retry_and_ambiguous_key(
    server: &Server,
    cli: &Value,
    agent_tok: &Value,
    agent_id: &str,
) {
    let bare_fail = tasks::create(server, agent_tok, "space-b", "Bare fail").await;
    let bare_id = bare_fail["task_id"].as_str().unwrap();
    finish_task_state(
        server,
        agent_tok,
        "space-b",
        &bare_fail,
        ("failed", Some("Timeout")),
    )
    .await;
    let bare_retry: Value = prompt_request(
        server,
        cli,
        agent_id,
        &format!("?kind=retry&task={bare_id}"),
    )
    .await
    .json()
    .await
    .unwrap();
    assert!(
        bare_retry["prompt"]
            .as_str()
            .unwrap()
            .contains("Last next step: none recorded")
    );
    let ambig = assert_problem(
        prompt_request(server, cli, agent_id, "?kind=retry&task=T-1").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(ambig["errors"][0]["field"], "task");
    assert_eq!(ambig["errors"][0]["code"], "ambiguous");
}

async fn assert_prompt_boundary_checks(
    server: &Server,
    (web, cli, bob): (&Value, &Value, &Value),
    agent_tok: &Value,
    agent_id: &str,
) {
    let other_tok = authorize_only(server, cli, "Other Agent").await;
    join_agent_in_space(server, cli, &other_tok, "space-a", "Other Agent").await;
    let other_fail = tasks::create(server, &other_tok, "space-a", "Other fail").await;
    let other_fail_id = other_fail["task_id"].as_str().unwrap();
    finish_task_state(
        server,
        &other_tok,
        "space-a",
        &other_fail,
        ("failed", Some("Nope")),
    )
    .await;

    let wrong_agent = assert_problem(
        prompt_request(
            server,
            cli,
            agent_id,
            &format!("?kind=retry&task={other_fail_id}"),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(wrong_agent["errors"][0]["field"], "task");
    assert_eq!(wrong_agent["errors"][0]["code"], "invalid");

    assert_agent_not_found(prompt_request(server, bob, agent_id, "?kind=stop").await).await;
    assert_agent_not_found(prompt_request(server, cli, agent_id, "?kind=retry&task=T-999").await)
        .await;
    assert_contract_person_required(
        prompt_request(server, agent_tok, agent_id, "?kind=stop").await,
    )
    .await;
    assert_inaccessible_retry_and_bad_queries(server, (cli, bob), agent_id).await;
    assert_cross_tenant_agent_isolation(server, web, agent_id).await;
}

async fn assert_inaccessible_retry_and_bad_queries(
    server: &Server,
    (cli, bob): (&Value, &Value),
    agent_id: &str,
) {
    let bob_space = create_space(server, bob, "Bob Hidden").await;
    let bob_slug = bob_space["slug"].as_str().unwrap();
    let bob_agent = authorize_only(server, bob, "Bob Bot").await;
    join_agent_in_space(server, bob, &bob_agent, bob_slug, "Bob Bot").await;
    let bob_task = tasks::create(server, &bob_agent, bob_slug, "Bob hidden task").await;
    finish_task_state(
        server,
        &bob_agent,
        bob_slug,
        &bob_task,
        ("failed", Some("Secret")),
    )
    .await;
    assert_agent_not_found(
        prompt_request(
            server,
            cli,
            agent_id,
            &format!("?kind=retry&task={}", bob_task["task_id"].as_str().unwrap()),
        )
        .await,
    )
    .await;

    let bob_agent_id = named_agent_id(server, &bob_agent).await;
    assert_agent_not_found(prompt_request(server, cli, &bob_agent_id, "?kind=stop").await).await;
    let uuid_tok = authorize_only(server, cli, &bob_agent_id).await;
    join_agent_in_space(server, cli, &uuid_tok, "space-a", &bob_agent_id).await;
    let uuid_resp = prompt_request(
        server,
        cli,
        &bob_agent_id,
        "?kind=stop&task=ignored&name=..",
    )
    .await;
    assert_eq!(uuid_resp.status(), StatusCode::OK);
    let uuid_body: Value = uuid_resp.json().await.unwrap();
    assert!(
        uuid_body["prompt"]
            .as_str()
            .unwrap()
            .contains(&bob_agent_id),
        "{uuid_body}"
    );
    assert_prompt_query_validation(server, cli, agent_id).await;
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

async fn assert_prompt_query_validation(server: &Server, cli: &Value, agent_id: &str) {
    let bare_task = list_page(
        server,
        cli,
        &format!("{}/tasks", namespace_space_path("space-b")),
        &[],
    )
    .await["items"][0]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    for valid_unused in [
        "?kind=stop&name=A&name=B".to_owned(),
        "?kind=follow_up&task=T-1&task=T-2".to_owned(),
        format!("?kind=retry&task={bare_task}&name=A&name=B"),
        "?kind=rename&name=Fresh%20Name&task=T-1&task=T-2".to_owned(),
    ] {
        let ok = prompt_request(server, cli, agent_id, &valid_unused).await;
        assert_eq!(ok.status(), StatusCode::OK, "{valid_unused}");
    }

    let too_long = format!("?kind=rename&name={}", "a".repeat(101));
    for (bad_query, expected_field) in [
        ("", "kind"),
        ("?kind=bogus", "kind"),
        ("?kind=stop&kind=rename", "kind"),
        ("?kind=retry", "task"),
        ("?kind=retry&task=T-1&task=T-2", "task"),
        ("?kind=rename", "name"),
        ("?kind=rename&name=.", "name"),
        ("?kind=rename&name=..", "name"),
        ("?kind=rename&name=%00", "name"),
        ("?kind=rename&name=A&name=B", "name"),
        (too_long.as_str(), "name"),
    ] {
        let err = assert_problem(
            prompt_request(server, cli, agent_id, bad_query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(err["exit_code"], 2, "{bad_query}");
        assert_eq!(err["errors"][0]["field"], expected_field, "{bad_query}");
        assert_eq!(err["detail"], err["errors"][0]["detail"], "{bad_query}");
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one cross-channel budget, replay and isolation scenario"
)]
async fn agent_write_limit_shares_across_sign_ins_and_channels() {
    let (server, person, first) = tasks::setup().await;
    let second = authorize_for(&server, &person, "Research agent").await;
    assert_eq!(
        named_agent_id(&server, &first).await,
        named_agent_id(&server, &second).await
    );
    let task = tasks::create(&server, &first, "team", "Limited task").await;
    let id = task["task_id"].as_str().unwrap();
    let arguments = json!({"task_id":id,"headline":"Recorded once","idempotency_key":"0f3b1c52-7a44-4d19-9d3e-2f6a0c1b8e01"});
    let recorded = call(&server, &first, "add_checkpoint", arguments.clone()).await;
    // The initial join and task creation each count once; consent for the second sign-in does not.
    let path = format!("{}/tasks/{id}/checkpoints", namespace_space_path("team"));
    let (http_recorded, http_key) = idempotency::replay(
        &server,
        &first,
        (Method::POST, &path),
        (json!({"headline":"HTTP recorded"}), None),
        StatusCode::CREATED,
    )
    .await;
    for index in 0..56 {
        if index % 2 == 0 {
            tasks::append(&server, &second, &task, &format!("Checkpoint {index}")).await;
        } else {
            call(
                &server,
                &first,
                "add_checkpoint",
                json!({"task_id":id,"headline":format!("Checkpoint {index}")}),
            )
            .await;
        }
    }
    let refused_key = uuid::Uuid::now_v7().to_string();
    let response = idempotency::send(
        &server,
        &second,
        (Method::POST, &path, &refused_key),
        json!({"headline":"Refused"}),
    )
    .await;
    let retry: u64 = response
        .headers()
        .get("retry-after")
        .map(|v| v.to_str().unwrap().parse().unwrap())
        .unwrap_or(0);
    let refused = assert_problem(
        response,
        StatusCode::TOO_MANY_REQUESTS,
        "agent.too_many_writes",
    )
    .await;
    assert!((1..=60).contains(&retry));
    assert_eq!(refused["exit_code"], 1);
    assert!(refused.get("retry_at").is_none());
    let detail = refused["detail"].as_str().unwrap();
    let time = detail
        .strip_prefix("Research agent made 60 writes this minute; try again at ")
        .unwrap()
        .strip_suffix('.')
        .unwrap();
    let retry_at = DateTime::parse_from_rfc3339(time).unwrap();
    assert!(time.ends_with('Z'));
    assert!(
        (retry_at.timestamp_millis() - Utc::now().timestamp_millis() - (retry as i64 * 1000)).abs()
            < 2000
    );
    let error = call_error(
        &server,
        &first,
        "add_checkpoint",
        json!({"task_id":id,"headline":"Refused"}),
    )
    .await;
    assert_eq!(error["code"], "agent.too_many_writes");
    let mcp_time = error["detail"]
        .as_str()
        .unwrap()
        .strip_prefix("Research agent made 60 writes this minute; try again at ")
        .unwrap()
        .strip_suffix('.')
        .unwrap();
    let mcp_retry_at = DateTime::parse_from_rfc3339(mcp_time).unwrap();
    assert!((mcp_retry_at - retry_at).num_milliseconds().abs() < 1000);
    assert_eq!(
        call(&server, &second, "add_checkpoint", arguments).await,
        recorded
    );
    let http_repeat = idempotency::send(
        &server,
        &first,
        (Method::POST, &path, &http_key),
        json!({"headline":"HTTP recorded"}),
    )
    .await;
    assert_eq!(http_repeat.status(), StatusCode::CREATED);
    assert_eq!(http_repeat.json::<Value>().await.unwrap(), http_recorded);
    let outline = call(
        &server,
        &first,
        "get_task",
        json!({"task_id":id,"include_outline":true,"limit":100}),
    )
    .await;
    assert_eq!(outline["outline"]["items"].as_array().unwrap().len(), 58);
    call(
        &server,
        &second,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    call(&server, &first, "get_task", json!({"task_id":id})).await;
    call(
        &server,
        &first,
        "get_session_start",
        json!({"agent_id":named_agent_id(&server, &first).await,"session_id":"limited-session"}),
    )
    .await;
    let other = authorize_for(&server, &person, "Other agent").await;
    tasks::create(&server, &other, "team", "Other task").await;
    let written = request(
        &server,
        &person,
        Method::POST,
        &format!("{}/knowledge", namespace_space_path("team")),
        json!({"path":"Person note","summary":"Note","content":"Person work"}),
    )
    .await;
    assert_eq!(written.status(), StatusCode::CREATED);
    let list = list_page(
        &server,
        &first,
        &format!("{}/tasks", namespace_space_path("team")),
        &[],
    )
    .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    server
        .expire_oauth_credential("rate_limit", "expires_at")
        .await;
    server
        .expire_oauth_credential("rate_limit", "window_started_at")
        .await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let accepted = idempotency::send(
        &server,
        &second,
        (Method::POST, &path, &refused_key),
        json!({"headline":"Free after refusal"}),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn agent_write_limit_shares_across_postgres_replicas() {
    let primary = Server::start().await;
    let Some(peer) = primary.start_shared_postgres(|_| {}).await else {
        primary.stop().await;
        return;
    };
    let person = primary.tokens().await;
    create_space(&primary, &person, "Team").await;
    let agent = authorize_for(&primary, &person, "Harbor").await;
    let task = tasks::create(&primary, &agent, "team", "Shared limit").await;
    for index in 0..58 {
        let server = if index < 28 { &primary } else { &peer };
        tasks::append(server, &agent, &task, "Progress").await;
    }
    for server in [&peer, &primary] {
        let response = tasks::checkpoint_request(
            server,
            &agent,
            "team",
            task["task_id"].as_str().unwrap(),
            "Refused",
        )
        .await;
        assert!(response.headers().contains_key("retry-after"));
        assert_problem(
            response,
            StatusCode::TOO_MANY_REQUESTS,
            "agent.too_many_writes",
        )
        .await;
        tasks::read(server, &agent, task["key"].as_str().unwrap()).await;
    }
    let other = authorize_for(&primary, &person, "Other agent").await;
    tasks::create(&peer, &other, "team", "Other task").await;
    peer.stop().await;
    primary.stop().await;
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
        json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[]})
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
