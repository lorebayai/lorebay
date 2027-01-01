use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::accounts::personal_tokens;
use crate::comments::add;
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, approval, assert_problem, authorize_for, call,
    call_error, create_password_session_for, create_password_session_ok, create_space, list_page,
    named_agent_id, namespace_path, namespace_space_path, request, two_people,
    two_people_with_personal_spaces,
};
use crate::idempotency::send;
use crate::knowledge::helpers as knowledge;

use super::helpers::*;

#[tokio::test]
async fn change_space_raises_approval_when_agent_calls_it() {
    let users = [TEST_USERNAME, "bob", "carol"].map(|name| (name, TEST_PASSWORD));
    let server = Server::restart_with_users(TempDir::new().unwrap(), &users).await;
    let (server, owner, agent) = setup_member(server).await;
    let space = namespace_space_path("team");
    let rotate = format!("{space}/rotate-join-code");
    let leave = format!("{space}/leave");
    let archive = format!("{space}/archive");
    let members = format!("{space}/members");
    let bob = format!("{members}/bob");
    set_role(&server, &owner, &bob, "owner").await;
    let before = list_page(&server, &owner, &members, &[]).await;
    for (operation, (method, path, body), arguments) in [
        (
            "change_space",
            (Method::PATCH, &space, json!({"name":"Crew"})),
            json!({"name":"Crew"}),
        ),
        (
            "rotate_join_code",
            (Method::POST, &rotate, Value::Null),
            json!({}),
        ),
        (
            "add_member",
            (Method::POST, &members, json!({"person":"carol"})),
            json!({"person":"carol"}),
        ),
        (
            "change_member",
            (Method::PATCH, &bob, json!({"role":"viewer"})),
            json!({"member":"bob", "role":"viewer"}),
        ),
        (
            "remove_member",
            (Method::DELETE, &bob, json!({})),
            json!({"member":"bob"}),
        ),
        ("leave_space", (Method::POST, &leave, json!({})), json!({})),
        (
            "archive_space",
            (Method::POST, &archive, json!({"confirm":true})),
            json!({}),
        ),
    ] {
        let key = Uuid::now_v7().to_string();
        let call_as_agent = || send(&server, &agent, (method.clone(), path, &key), body.clone());
        let first = waiting(call_as_agent().await).await;
        assert_eq!(waiting(call_as_agent().await).await, first);
        let asked = json!({"space_id":server.space_id(), "operation":operation,
            "arguments":arguments});
        let tool = call(&server, &agent, "ask_approval", asked).await;
        for answer in [&first, &tool] {
            assert_waits_on_alice(answer);
        }
    }
    assert_eq!(list_page(&server, &owner, &members, &[]).await, before);
    assert_leave_goal_ask(&server, &owner, &agent, &space).await;
    assert_refuses_delete_ask(&server, &owner, &agent).await;
    server.stop().await;
}

fn assert_waits_on_alice(answer: &Value) {
    assert_eq!(answer["outcome"], "waiting", "{answer}");
    assert_eq!(answer["waiting_on"], "alice");
    assert_eq!(answer["request"]["status"], "pending");
    let link = answer["request"]["short_link"].as_str().unwrap();
    assert!(answer.to_string().matches(link).count() > 1, "{answer}");
}

/// Leaves the agent a Viewer, so it comes after the asks that need a writer.
async fn assert_refuses_delete_ask(server: &Server, owner: &Value, agent: &Value) {
    let agents = format!(
        "{}/members/{}",
        namespace_space_path("team"),
        named_agent_id(server, agent).await
    );
    let viewer = json!({"role":"viewer", "sponsor":"alice"});
    let demoted = request(server, owner, Method::PATCH, &agents, viewer).await;
    assert_eq!(demoted.status(), StatusCode::OK);
    let ask = format!("{}/requests/ask-approval", namespace_space_path("team"));
    let restore = json!({"operation":"restore_space"});
    let refused = request(server, agent, Method::POST, &ask, restore).await;
    assert_problem(refused, StatusCode::FORBIDDEN, "caller.person_only").await;
    let delete = json!({"space_id":server.space_id(), "operation":"delete_space"});
    let refused = call_error(server, agent, "ask_approval", delete).await;
    assert_eq!(refused["code"], "caller.person_only", "{refused}");
    assert!(refused["detail"].as_str().unwrap().contains("Settings"));
}

async fn assert_leave_goal_ask(server: &Server, owner: &Value, agent: &Value, space: &str) {
    let goal_body = json!({
        "title": "Ship",
        "outcome": "The release reaches every team",
        "checks": [{"wording": "The release is usable"}],
        "due": "2099-12-31"
    });
    let goal = request(
        server,
        owner,
        Method::POST,
        &format!("{space}/goals"),
        goal_body,
    )
    .await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let goal_key = goal.json::<Value>().await.unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let with_goal = json!({
        "space_id": server.space_id(),
        "operation": "leave_space",
        "arguments": {"goals": {goal_key: "bob"}}
    });
    let goal_ask = call(server, agent, "ask_approval", with_goal).await;
    assert_eq!(goal_ask["outcome"], "waiting", "{goal_ask}");
    assert!(
        goal_ask["request"]["words"]["leave_handoffs"]["goals"]
            .as_object()
            .is_some_and(|goals| !goals.is_empty()),
        "{goal_ask}"
    );
}

#[tokio::test]
async fn remove_member_refuses_confirm_when_agent_sends_it() {
    let (server, owner, agent) = setup_member(two_people().await).await;
    let space = namespace_space_path("team");
    let bob = format!("{space}/members/bob");
    let leave = format!("{space}/leave");
    for (method, path, body) in [
        (Method::DELETE, &bob, json!({"confirm":false})),
        (
            Method::PATCH,
            &bob,
            json!({"role":"viewer", "confirm":true}),
        ),
        (Method::POST, &leave, json!({"confirm":true})),
    ] {
        let answer = request(&server, &agent, method, path, body).await;
        assert_problem(
            answer,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    let pending = list_page(&server, &owner, &requests_path(), &[("status", "pending")]).await;
    assert!(
        !pending["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["kind"] == "approval"),
        "{pending}"
    );
    server.stop().await;
}

#[tokio::test]
async fn change_member_refuses_goals_when_agent_sends_it() {
    let (server, owner, agent) = setup_member(two_people().await).await;
    let bob = format!("{}/members/bob", namespace_space_path("team"));
    for body in [
        json!({"role":"viewer", "goals":{}}),
        json!({"role":"viewer", "goals":{"G-1":"alice"}}),
    ] {
        let answer = request(&server, &agent, Method::PATCH, &bob, body).await;
        let problem = assert_problem(
            answer,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], "goals", "{problem}");
    }
    let pending = list_page(&server, &owner, &requests_path(), &[("status", "pending")]).await;
    assert!(
        !pending["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["kind"] == "approval"),
        "{pending}"
    );
    server.stop().await;
}

#[tokio::test]
async fn approve_request_repeat_checks_access_after_its_change() {
    for (method, asked, repeat) in [
        (Method::PATCH, json!({"role":"viewer"}), StatusCode::OK),
        (Method::DELETE, json!({}), StatusCode::NOT_FOUND),
    ] {
        let (server, owner, agent) = setup_member(two_people().await).await;
        let members = format!("{}/members", namespace_space_path("team"));
        set_role(&server, &owner, &format!("{members}/bob"), "owner").await;
        let alice = format!("{members}/alice");
        let id = raise_at(&server, &agent, (method, &alice), asked).await;
        let session = create_password_session_ok(&server, DEVICE_A).await;
        let path = approve_path(&id);
        let key = Uuid::now_v7().to_string();
        step_up_approval(&server, &session, &id).await;
        let body = approval(&server, &session, &by_key(&id)).await;
        let approve = || send(&server, &session, (Method::POST, &path, &key), body.clone());
        assert_eq!(approve().await.status(), StatusCode::OK);
        assert_eq!(approve().await.status(), repeat);
        server.stop().await;
    }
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

async fn setup_agent(server: Server) -> (Server, Value, Value) {
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Scout").await;
    (server, owner, agent)
}

/// Team with bob as a Contributor, and alice's agent in it.
async fn setup_member(server: Server) -> (Server, Value, Value) {
    let (server, owner, agent) = setup_agent(server).await;
    let members = format!("{}/members", namespace_space_path("team"));
    let bob = json!({"person":"bob", "role":"contributor"});
    let added = request(&server, &owner, Method::POST, &members, bob).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    (server, owner, agent)
}

async fn set_role(server: &Server, owner: &Value, member: &str, role: &str) {
    let changed = request(server, owner, Method::PATCH, member, json!({"role":role})).await;
    assert_eq!(changed.status(), StatusCode::OK);
}

async fn raise_at(
    server: &Server,
    agent: &Value,
    (method, path): (Method, &str),
    asked: Value,
) -> String {
    let raised = waiting(request(server, agent, method, path, asked).await).await;
    raised["request"]["id"].as_str().unwrap().to_owned()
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

#[tokio::test]
async fn erase_knowledge_waits_for_owner_browser_approval() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    for (selector, suffix) in [
        ("id", "history"),
        ("key", "versions/1"),
        ("path", "history"),
    ] {
        let name = format!("Discounts-{selector}");
        let mut entry = knowledge::seed(&server, &owner, &name).await;
        let path = knowledge::by_key(entry[selector].as_str().unwrap());
        if selector == "key" {
            entry = knowledge::change(&server, &owner, &path, json!({"summary":"Current"})).await;
        }
        if selector == "path" {
            entry = knowledge::change(
                &server,
                &owner,
                &path,
                json!({"path":"Dairy/Supplies/Moved"}),
            )
            .await;
        }
        let erase = format!("{path}/{suffix}");
        let key = Uuid::now_v7().to_string();
        let body = json!({"confirm":true,"name":entry["name"]});
        let asked = waiting(
            send(
                &server,
                &agent,
                (Method::DELETE, &erase, &key),
                body.clone(),
            )
            .await,
        )
        .await;
        let id = asked["request"]["id"].as_str().unwrap();
        assert_eq!(
            knowledge::read(&server, &owner, &path).await["content"],
            entry["content"]
        );
        let approved = approve_after_reading(&server, &browser, id).await;
        assert_eq!(approved.status(), StatusCode::OK);
        assert_erasure_target(&server, &owner, &path, suffix).await;
        let replay =
            waiting(send(&server, &agent, (Method::DELETE, &erase, &key), body).await).await;
        assert_eq!(replay["request"]["id"], id);
        assert_eq!(replay["request"]["status"], "resolved");
        if selector == "path" {
            assert_erase_receipt(&server, &browser, id, &moved_erase_title(&entry)).await;
        }
    }
    assert_mcp_erase_approval(&server, &owner, &agent, &browser).await;
    server.stop().await;
}

pub(crate) async fn step_up_approval(server: &Server, browser: &Value, id: &str) {
    let response = browser_request(server, browser, Method::POST, &namespace_path("/step-ups"))
        .json(&json!({
            "request": id,
            "decision": "approve",
            "password": TEST_PASSWORD,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
}

async fn approve_after_reading(server: &Server, browser: &Value, id: &str) -> Response {
    step_up_approval(server, browser, id).await;
    browser_request(server, browser, Method::POST, &approve_path(id))
        .json(&approval(server, browser, &by_key(id)).await)
        .send()
        .await
        .unwrap()
}

fn moved_erase_title(entry: &Value) -> String {
    let name = entry["name"].as_str().unwrap();
    let key = entry["key"].as_str().unwrap();
    format!("Erase {name} ({key}, in Dairy/Supplies) for good")
}

async fn assert_erase_receipt(server: &Server, browser: &Value, id: &str, expected: &str) {
    let approved = browser_request(server, browser, Method::GET, &by_key(id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(approved["words"]["action"], expected, "{approved}");
}

async fn assert_erasure_target(server: &Server, owner: &Value, path: &str, suffix: &str) {
    if suffix == "history" {
        assert_problem(
            request(server, owner, Method::GET, path, Value::Null).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    } else {
        assert_eq!(knowledge::read(server, owner, path).await["version"], 2);
    }
}

async fn assert_mcp_erase_approval(server: &Server, owner: &Value, agent: &Value, browser: &Value) {
    let entry = knowledge::seed(server, owner, "Discounts-mcp").await;
    let key = Uuid::now_v7().to_string();
    let ask_args = json!({
        "operation": "erase_knowledge",
        "arguments": { "entry": entry["id"], "name": entry["name"] },
        "idempotency_key": key,
    });
    let asked = call(server, agent, "ask_approval", ask_args.clone()).await;
    assert_eq!(asked["outcome"], "waiting", "{asked}");
    let target = &asked["request"]["target"];
    assert_eq!(target["kind"], "entry", "{asked}");
    assert_eq!(target["id"], entry["id"]);
    assert_eq!(target["key"], entry["key"]);
    assert_eq!(target["path"], entry["path"]);
    assert_eq!(target["version"], 1);
    assert!(target["short_link"].as_str().is_some(), "{asked}");
    let id = asked["request"]["id"].as_str().unwrap();
    let approved = approve_after_reading(server, browser, id).await;
    assert_eq!(approved.status(), StatusCode::OK);
    let replay = call(server, agent, "ask_approval", ask_args).await;
    assert_eq!(replay["request"]["id"], id, "{replay}");
    assert_eq!(replay["request"]["status"], "resolved", "{replay}");
}

async fn refuse_after_comment(
    server: &Server,
    (owner, browser): (&Value, &Value),
    (id, child): (&str, &Value),
) {
    step_up_approval(server, browser, id).await;
    let read_before_comment = approval(server, browser, &by_key(id)).await;
    let comments = format!(
        "{}/knowledge/proposals/{}/comments",
        namespace_space_path("team"),
        child["id"].as_str().unwrap()
    );
    let comment = json!({"body":"Keep a copy first."});
    add(server, owner, &comments, comment).await;
    let refused = browser_request(server, browser, Method::POST, &approve_path(id))
        .json(&read_before_comment)
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let refused: Value = refused.json().await.unwrap();
    assert_eq!(refused["code"], "request.preview_changed", "{refused}");
}

#[tokio::test]
async fn erase_proposal_waits_for_owner_browser_approval() {
    let users = [TEST_USERNAME, "bob"].map(|name| (name, TEST_PASSWORD));
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["comments"] = json!(true);
    })
    .await;
    let (server, owner, agent) = setup_agent(server).await;
    let pending = submit(&server, &owner, creation("Private draft")).await;
    let request_id = pending["id"].as_str().unwrap();
    reject(&server, &owner, request_id).await;
    let child = &pending["proposals"][0];
    let path = format!(
        "{}/knowledge/proposals/{}/text",
        namespace_space_path("team"),
        child["id"].as_str().unwrap()
    );
    let asked = waiting(
        request(
            &server,
            &agent,
            Method::DELETE,
            &path,
            json!({"name":child["proposed_title"]}),
        )
        .await,
    )
    .await;
    assert_waits_on_alice(&asked);
    let asked = call(
        &server,
        &agent,
        "ask_approval",
        json!({"space_id":server.space_id(), "operation":"erase_knowledge",
            "arguments":{"proposal":child["id"], "name":child["proposed_title"]}}),
    )
    .await;
    assert_waits_on_alice(&asked);
    let title = child["proposed_title"].as_str().unwrap();
    let key = child["target"]["key"].as_str().unwrap();
    let expected = format!("Erase {title} ({key}) for good");
    assert_eq!(asked["request"]["words"]["action"], expected, "{asked}");
    assert!(
        read(&server, &owner, request_id).await["proposals"][0]
            .get("erased")
            .is_none()
    );
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let id = asked["request"]["id"].as_str().unwrap();
    refuse_after_comment(&server, (&owner, &browser), (id, child)).await;
    let approved = approve_after_reading(&server, &browser, id).await;
    assert_eq!(
        approved.status(),
        StatusCode::OK,
        "{}",
        approved.text().await.unwrap()
    );
    assert!(read(&server, &owner, request_id).await["proposals"][0]["erased"].is_object());
    assert_erase_receipt(&server, &browser, id, &expected).await;
    server.stop().await;
}

#[tokio::test]
async fn agent_create_token_ask_approves_on_step_up_page_and_shows_secret_once() {
    let (server, browser) = personal_tokens::fresh().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Ops").await;
    let agent = authorize_for(&server, &owner, "Harbor").await;
    assert_unjoined_spaces_refused(&server, &owner, &agent).await;
    let ops = json!({"name":"release-script","space":"ops","can":"read","expires":"30d"});
    let path = namespace_path("/tokens");
    let asked = waiting(request(&server, &agent, Method::POST, &path, ops).await).await;
    assert_token_absent(&server, &owner, "release-script").await;
    let id = asked["request"]["id"].as_str().unwrap();
    assert_create_token_approval_read(&server, &browser, id).await;
    let key = Uuid::now_v7().to_string();
    let approved = step_up_approve(&server, &browser, id, &key).await;
    assert_eq!(approved.status(), StatusCode::OK);
    assert!(
        approved.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    let approved_body: Value = approved.json().await.unwrap();
    assert_eq!(approved_body["token"]["name"], "release-script");
    let secret = approved_body["secret"].as_str().unwrap();
    assert!(secret.starts_with("lbt_"));
    assert_token_works(&server, secret, &namespace_space_path("ops")).await;
    let replay: Value = step_up_approve(&server, &browser, id, &key)
        .await
        .json()
        .await
        .unwrap();
    assert!(replay.get("secret").is_none_or(Value::is_null));
    assert!(replay.get("token").is_none_or(Value::is_null));
    assert_no_token_secret_leaked(&server, &agent, &owner, id).await;
    assert_approval_refused_after_leave(&server, (&browser, &owner, &agent)).await;
    server.stop().await;
}

async fn assert_unjoined_spaces_refused(server: &Server, owner: &Value, agent: &Value) {
    create_space(server, owner, "Secret").await;
    let p = namespace_space_path("secret");
    let ok = request(server, owner, Method::PATCH, &p, json!({"slug":"s-now"})).await;
    assert_eq!(ok.status(), StatusCode::OK);
    let tokens = namespace_path("/tokens");
    for can in ["read", "read-write"] {
        let mut replies = Vec::new();
        for space in ["missing", "s-now", "secret"] {
            let body = json!({"name":"scout-tok","space":space,"can":can});
            let r = request(server, agent, Method::POST, &tokens, body).await;
            assert_eq!(r.status(), StatusCode::NOT_FOUND);
            replies.push(r.json::<Value>().await.unwrap());
        }
        assert_eq!(replies[0]["code"], "not_found.generic");
        assert!(replies[1] == replies[0] && replies[2] == replies[0]);
    }
}

async fn assert_approval_refused_after_leave(
    server: &Server,
    (browser, owner, agent): (&Value, &Value, &Value),
) {
    let body = json!({"name":"later-script","space":"ops"});
    let path = namespace_path("/tokens");
    let later = waiting(request(server, agent, Method::POST, &path, body).await).await;
    let id = later["request"]["id"].as_str().unwrap();
    let aid = named_agent_id(server, agent).await;
    let out = format!("{}/agents/{aid}", namespace_space_path("ops"));
    let del = request(server, owner, Method::DELETE, &out, json!({"confirm":true})).await;
    assert_eq!(del.status(), StatusCode::OK);
    let key = Uuid::now_v7().to_string();
    let denied = step_up_approve(server, browser, id, &key).await;
    assert_problem(denied, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_token_absent(server, owner, "later-script").await;
}

async fn ask_create_token(server: &Server, agent: &Value) -> Value {
    let args = json!({
        "operation": "create_token",
        "arguments": {"name":"release-script","space":"ops","can":"read","expires":"30d"}
    });
    let asked = call(server, agent, "ask_approval", args).await;
    assert_eq!(asked["outcome"], "waiting", "{asked}");
    asked
}

async fn assert_token_absent(server: &Server, owner: &Value, name: &str) {
    assert!(
        list_page(server, owner, &namespace_path("/tokens"), &[]).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["name"] != name)
    );
}

async fn assert_create_token_approval_read(server: &Server, browser: &Value, id: &str) {
    let read_browser = read_browser_request(server, browser, id).await;
    assert_eq!(
        read_browser["words"]["action"],
        "Create token release-script"
    );
    let values = read_browser["words"]["values"].as_array().unwrap();
    assert!(
        values
            .iter()
            .any(|v| v["name"] == "Name" && v["value"] == "release-script")
    );
    assert!(
        values
            .iter()
            .any(|v| v["name"] == "Where" && v["value"] == "Team · Ops")
    );
    assert!(
        values
            .iter()
            .any(|v| v["name"] == "Can" && v["value"] == "Read")
    );
    assert!(
        values
            .iter()
            .any(|v| v["name"] == "Expires" && v["value"] == "30 days")
    );
    let step_up = read_browser["step_up"]["decisions"].as_array().unwrap();
    assert!(step_up.iter().any(|d| {
        d["operation"] == "approve_request"
            && d["channel_limit"] == "step_up_page"
            && d["fresh_sign_in"] == false
    }));
    assert!(step_up.iter().any(|d| d["operation"] == "decline_request"));
}

async fn read_browser_request(server: &Server, browser: &Value, id: &str) -> Value {
    browser_request(
        server,
        browser,
        Method::GET,
        &namespace_path(&format!("/requests/{id}")),
    )
    .send()
    .await
    .unwrap()
    .json::<Value>()
    .await
    .unwrap()
}

async fn assert_token_works(server: &Server, secret: &str, path: &str) {
    let response = request(
        server,
        &json!({"access_token":secret}),
        Method::GET,
        path,
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

async fn step_up_approve(server: &Server, browser: &Value, id: &str, key: &str) -> Response {
    let path = namespace_path(&format!("/requests/{id}"));
    let body = approval(server, browser, &path).await;
    super::web_post_with(
        server,
        browser,
        &format!("{path}/approve"),
        ("127.0.0.1", Some(key), Some("step-up")),
        body,
    )
    .await
}

async fn assert_no_token_secret_leaked(server: &Server, agent: &Value, owner: &Value, id: &str) {
    let agent_id = named_agent_id(server, agent).await;
    for (caller, path) in [
        (agent, namespace_path(&format!("/requests/{id}"))),
        (
            agent,
            namespace_path(&format!("/agents/{agent_id}/arrivals")),
        ),
        (owner, namespace_path(&format!("/requests/{id}"))),
    ] {
        let body = list_page(server, caller, &path, &[]).await;
        let text = body.to_string();
        assert!(!text.contains("\"secret\""), "{text}");
        assert!(!text.contains("lbt_"), "{text}");
    }
}

async fn unproved_browser_server() -> (Server, Value) {
    let server =
        Server::configured_with_users(&[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)], |c| {
            c["sign_in"]["fresh_for"] = json!("0s")
        })
        .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    (server, browser)
}

#[tokio::test]
async fn token_ask_waits_for_cli_or_plain_web_and_declines_without_making_token() {
    let (server, browser) = unproved_browser_server().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Ops").await;
    let agent = authorize_for(&server, &owner, "Harbor").await;
    let asked = ask_create_token(&server, &agent).await;
    let id = asked["request"]["id"].as_str().unwrap();
    let step_up = read_browser_request(&server, &browser, id).await;
    assert!(
        step_up["step_up"]["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["operation"] == "approve_request" && d["fresh_sign_in"] == true)
    );
    let approve = namespace_path(&format!("/requests/{id}/approve"));
    let cli_wait = waiting(request(&server, &owner, Method::POST, &approve, json!({})).await).await;
    assert!(
        cli_wait["detail"]
            .as_str()
            .unwrap()
            .starts_with("This request creates the token release-script, so only the step-up page takes it. Approve it there: "),
        "{cli_wait}"
    );
    assert!(cli_wait["destination"].is_string());
    let web_wait = waiting(
        super::web_post_with(
            &server,
            &browser,
            &approve,
            ("127.0.0.1", None, Some("web")),
            json!({}),
        )
        .await,
    )
    .await;
    assert_eq!(web_wait["outcome"], "waiting");
    let declined = request(
        &server,
        &owner,
        Method::POST,
        &namespace_path(&format!("/requests/{id}/decline")),
        json!({"reason":"Not now"}),
    )
    .await;
    assert_eq!(declined.status(), StatusCode::OK);
    assert_token_absent(&server, &owner, "release-script").await;
    let agent_read = list_page(
        &server,
        &agent,
        &namespace_path(&format!("/requests/{id}")),
        &[],
    )
    .await;
    assert_eq!(agent_read["status"], "resolved");
    assert_eq!(agent_read["resolution"]["decision"], "decline_request");
    server.stop().await;
}

#[tokio::test]
async fn agent_revoke_token_ask_revokes_only_after_step_up_approval() {
    let (server, browser) = personal_tokens::fresh().await;
    let owner = server.tokens().await;
    let agent = authorize_for(&server, &owner, "Harbor").await;
    let token = personal_tokens::token(&server, &browser, json!({"name":"release-script"})).await;
    let secret = token["secret"].as_str().unwrap();
    let revoke = namespace_path("/tokens/release-script/revoke");
    let asked = waiting(request(&server, &agent, Method::POST, &revoke, json!({})).await).await;
    let id = asked["request"]["id"].as_str().unwrap();
    assert_token_works(&server, secret, "/v1/me/profile").await;
    let read_browser = read_browser_request(&server, &browser, id).await;
    assert_eq!(
        read_browser["words"]["action"],
        "Revoke token release-script"
    );
    assert_eq!(read_browser["target"]["kind"], "token");
    assert_eq!(read_browser["target"]["title"], "release-script");
    let approved = step_up_approve(&server, &browser, id, &Uuid::now_v7().to_string()).await;
    assert_eq!(approved.status(), StatusCode::OK);
    assert_problem(
        request(
            &server,
            &json!({"access_token":secret}),
            Method::GET,
            "/v1/me/profile",
            Value::Null,
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "token.revoked",
    )
    .await;
    let expired = personal_tokens::token(&server, &browser, json!({"name":"old-tok"})).await;
    personal_tokens::backdate_token(&server, &expired).await;
    for name in ["release-script", "old-tok"] {
        let path = namespace_path(&format!("/tokens/{name}/revoke"));
        let refused = request(&server, &agent, Method::POST, &path, json!({})).await;
        assert_problem(refused, StatusCode::CONFLICT, "token.ended").await;
    }
    let pending = list_page(
        &server,
        &owner,
        &namespace_path("/requests"),
        &[("status", "pending")],
    )
    .await;
    assert_eq!(pending["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn change_space_control_approval_steps_up_and_same_key_applies() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let space = namespace_space_path("team");
    let patch = json!({"name": "Crew"});
    let asked = waiting(request(&server, &agent, Method::PATCH, &space, patch).await).await;
    let id = asked["request"]["id"].as_str().unwrap();
    let short_link = asked["request"]["short_link"].as_str().unwrap();
    assert_eq!(asked["destination"], short_link);
    assert!(asked["detail"].as_str().unwrap().contains(short_link));

    let read = read_browser_request(&server, &browser, id).await;
    let decisions = read["step_up"]["decisions"].as_array().unwrap();
    assert!(
        decisions
            .iter()
            .any(|d| d["operation"] == "approve_request" && d["requires_step_up"] == true)
    );
    assert!(
        decisions
            .iter()
            .any(|d| d["operation"] == "decline_request")
    );

    let key = Uuid::now_v7().to_string();
    let body = approval(&server, &browser, &by_key(id)).await;
    assert_control_step_up_wait(&server, &browser, (id, &key, short_link), &body).await;
    assert_eq!(
        list_page(&server, &owner, &space, &[]).await["name"],
        "Team"
    );

    step_up_approval(&server, &browser, id).await;
    let path = approve_path(id);
    let applied = send(&server, &browser, (Method::POST, &path, &key), body).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied_body: Value = applied.json().await.unwrap();
    assert_eq!(applied_body["status"], "resolved");
    assert_eq!(
        list_page(&server, &owner, &space, &[]).await["name"],
        "Crew"
    );
    server.stop().await;
}

async fn assert_control_step_up_wait(
    server: &Server,
    browser: &Value,
    (id, key, short_link): (&str, &str, &str),
    body: &Value,
) {
    let path = approve_path(id);
    let wait = send(server, browser, (Method::POST, &path, key), body.clone()).await;
    assert_eq!(wait.status(), StatusCode::ACCEPTED);
    let wait_body: Value = wait.json().await.unwrap();
    assert_eq!(wait_body["outcome"].as_str(), Some("waiting"));
    assert_eq!(wait_body["destination"].as_str(), Some(short_link));
    let detail = wait_body["detail"].as_str().unwrap();
    assert!(
        detail.contains("Scout asked for") && detail.contains(short_link),
        "{detail}"
    );
}

#[tokio::test]
async fn change_space_control_approval_declines_without_step_up() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let space = namespace_space_path("team");
    let id = raise(&server, &agent, json!({"name": "Crew"})).await;
    let declined = super::web_post_with(
        &server,
        &browser,
        &by_key(&format!("{id}/decline")),
        (
            "127.0.0.1",
            Some(&Uuid::now_v7().to_string()),
            Some("step-up"),
        ),
        json!({"version": 1, "reason": "Keep Team"}),
    )
    .await;
    assert_eq!(declined.status(), StatusCode::OK);
    let declined_body: Value = declined.json().await.unwrap();
    assert_eq!(declined_body["status"], "resolved");
    assert_eq!(declined_body["resolution"]["decision"], "decline_request");
    assert_eq!(
        list_page(&server, &owner, &space, &[]).await["name"],
        "Team"
    );
    server.stop().await;
}
