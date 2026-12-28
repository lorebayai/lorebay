use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, call,
    call_error, create_password_session_for, create_password_session_ok, create_space, list_page,
    login, named_agent_id, namespace_space_path, request, two_people,
    two_people_with_personal_spaces,
};
use crate::idempotency::send;
use crate::knowledge::helpers as knowledge;

use super::helpers::*;

#[tokio::test]
async fn change_space_raises_approval_when_agent_calls_it() {
    let (server, owner, agent) = setup_member(two_people().await).await;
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
            (Method::POST, &members, json!({"person":"bob"})),
            json!({"person":"bob"}),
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
    let (server, _, agent) = setup_member(two_people().await).await;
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
        let approve = || send(&server, &session, (Method::POST, &path, &key), json!({}));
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
    let entry = knowledge::seed(&server, &owner, "Discounts").await;
    let path = knowledge::by_key(entry["key"].as_str().unwrap());
    let erase = format!("{path}/history");
    let id = raise_at(
        &server,
        &agent,
        (Method::DELETE, &erase),
        json!({"confirm":true,"name":"Discounts"}),
    )
    .await;
    assert_eq!(
        knowledge::read(&server, &owner, &path).await["content"],
        entry["content"]
    );
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        browser_request(&server, &browser, Method::POST, &approve_path(&id))
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_problem(
        request(&server, &owner, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(read(&server, &owner, &id).await["status"], "resolved");
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_refuses_agent_whose_person_is_admin() {
    let (server, owner, _) = setup_member(two_people().await).await;
    let entry = knowledge::seed(&server, &owner, "Discounts").await;
    let member = format!("{}/members/bob", namespace_space_path("team"));
    set_role(&server, &owner, &member, "admin").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Pricing agent").await;
    let args = json!({"space_id":server.space_id(),"operation":"erase_knowledge","arguments":{"entry":entry["id"],"name":"Discounts"}});
    let refused = call_error(&server, &agent, "ask_approval", args).await;
    assert_eq!(refused["code"], "access.role_not_allowed");
    assert_eq!(
        refused["detail"],
        "Only an Owner of Team can erase Knowledge."
    );
    assert_eq!(
        knowledge::read(
            &server,
            &owner,
            &knowledge::by_key(entry["key"].as_str().unwrap())
        )
        .await["content"],
        entry["content"]
    );
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_waits_for_owner_approval_in_held_space() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let entry = knowledge::seed(&server, &owner, "Discounts").await;
    let path = knowledge::by_key(entry["key"].as_str().unwrap());
    let erase = format!("{path}/history");
    let tenant_id = server.namespace_id(None, "team").await;
    let space_id = Uuid::parse_str(server.space_id()).unwrap();
    server
        .set_test_space_hold(&tenant_id, Some(space_id), Some("review_required"))
        .await
        .unwrap();
    let id = raise_at(
        &server,
        &agent,
        (Method::DELETE, &erase),
        json!({"confirm":true,"name":"Discounts"}),
    )
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        browser_request(&server, &browser, Method::POST, &approve_path(&id))
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_problem(
        request(&server, &owner, Method::GET, &path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_eq!(read(&server, &owner, &id).await["status"], "resolved");
    server.stop().await;
}

#[tokio::test]
async fn erase_knowledge_mcp_hides_removed_entry_from_agent_ask() {
    let (server, owner, agent) = setup_agent(two_people().await).await;
    let entry = knowledge::seed(&server, &owner, "Discounts").await;
    let path = knowledge::by_key(entry["key"].as_str().unwrap());
    assert_eq!(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{path}?version=1"),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    let args = json!({"space_id":server.space_id(),"operation":"erase_knowledge","arguments":{"entry":entry["id"],"name":"wrong"}});
    let refused = call_error(&server, &agent, "ask_approval", args).await;
    assert_eq!(refused["code"], "not_found.generic", "{refused}");
    server.stop().await;
}
