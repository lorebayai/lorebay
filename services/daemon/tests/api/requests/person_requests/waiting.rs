use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    create_password_session_for, create_password_session_ok, create_space, exchange_client_with,
    join_agent_in_space, list, list_page, login, namespace_path, namespace_space_path, request,
    two_people, web_page, web_response,
};

use crate::knowledge::helpers::create as create_knowledge;
use crate::space_members::helpers::pending_member_join;
use crate::tasks::helpers::{create as create_task, space_member};

use super::actions::person_id;
use super::helpers::*;

#[tokio::test]
async fn namespace_request_reads_disambiguate_only_readable_spaces_and_hide_own_party() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let mut request1 = submit(&server, &alice, creation("team-entry")).await;
    request1["interval"] = json!(1);
    let path = namespace_path("/requests");
    assert_eq!(
        list_page(&server, &alice, &format!("{path}/R-1"), &[]).await,
        request1
    );
    assert_eq!(request1["target"]["version"], 1);
    assert!(request1["target"]["id"].is_string());
    create_space(&server, &alice, "Private").await;
    body(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("private")),
            json!({"proposals":[creation("private-entry")]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let problem = assert_problem(
        request(
            &server,
            &alice,
            Method::GET,
            &format!("{path}/R-1"),
            Value::Null,
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(!problem.to_string().contains("private"));
    assert!(!problem.to_string().contains("team"));
    assert_eq!(
        list_page(&server, &bob, &format!("{path}/R-1"), &[]).await["id"],
        request1["id"]
    );
    let id = request1["id"].as_str().unwrap();
    assert_eq!(
        list_page(&server, &alice, &format!("{path}/{id}"), &[]).await,
        request1
    );
    assert_request_decisions(&server, &alice, &bob, &request1).await;
    assert_rule_waiting_and_demotion(&server, &alice, &bob).await;
    server.stop().await;
}

#[tokio::test]
async fn namespace_request_key_resolves_within_agent_spaces() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let mut ids = Vec::new();
    for (space, name) in [("team", "Team"), ("private", "Private")] {
        create_space(&server, &alice, name).await;
        let path = format!("{}/knowledge/propose", namespace_space_path(space));
        let proposals = json!({"proposals":[creation(space)]});
        let response = request(&server, &alice, Method::POST, &path, proposals).await;
        ids.push(body(response, StatusCode::CREATED).await["id"].clone());
    }
    create_space(&server, &alice, "Annex").await;
    let client = server.register_client("Scout").await;
    let agent = exchange_client_with(&server, &client, &alice, REDIRECT_URI, Some(false)).await;
    let key = namespace_path("/requests/R-1");
    join_agent_in_space(&server, &alice, &agent, "annex", "Scout").await;
    let response = request(&server, &agent, Method::GET, &key, Value::Null).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    join_agent_in_space(&server, &alice, &agent, "private", "Scout").await;
    assert_eq!(list_page(&server, &agent, &key, &[]).await["id"], ids[1]);
    join_agent_in_space(&server, &alice, &agent, "team", "Scout").await;
    let response = request(&server, &agent, Method::GET, &key, Value::Null).await;
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "request");
    assert_eq!(problem["errors"][0]["code"], "ambiguous");
    server.stop().await;
}

async fn assert_rule_waiting_and_demotion(server: &Server, alice: &Value, bob: &Value) {
    space_member(server, alice, Method::PATCH, "admin").await;
    let seed_entry = create_knowledge(server, alice, "RuleWaitEntry", "Summary", "Content").await;
    let entry_key = seed_entry["key"].as_str().unwrap();
    let mut waited_on_bob = None;
    for _ in 0..2 {
        let candidate = submit(
            server,
            alice,
            json!({"action":"change","version":1,"target_key":entry_key,"rule":true}),
        )
        .await;
        if candidate["waits_on"]["name"] == "bob" {
            waited_on_bob = Some(candidate);
            break;
        }
    }
    let rule_req = waited_on_bob.expect("rotation assigns bob");
    let req_key = rule_req["key"].as_str().unwrap();
    let proposal_id = rule_req["proposals"][0]["id"].as_str().unwrap();
    let hash = rule_req["proposals"][0]["hash"].as_str().unwrap();
    assert_demoted_rule_handoff(server, alice, bob, (req_key, proposal_id, hash)).await;
    assert_rerouted_when_turning_rule(server, alice).await;
}

async fn assert_rerouted_when_turning_rule(server: &Server, alice: &Value) {
    let alice_agent = authorize_for(server, alice, "RuleRouter").await;
    let non_rule = create_knowledge(server, alice, "NonRuleTurnRule", "Summary", "Content").await;
    let rule_target =
        create_knowledge(server, alice, "AppendRuleTarget", "Summary", "Content").await;
    let mark_target =
        create_knowledge(server, alice, "DirectMarkTurnRule", "Summary", "Content").await;
    assert_revise_and_append_reroute(server, alice, &alice_agent, (&non_rule, &rule_target)).await;
    assert_direct_mark_reroute(server, alice, &mark_target).await;
}

async fn assert_revise_and_append_reroute(
    server: &Server,
    alice: &Value,
    alice_agent: &Value,
    (non_rule, rule_target): (&Value, &Value),
) {
    let (revise_req, _) = assign_bob_non_rule(server, alice, Some(alice_agent), non_rule).await;
    space_member(server, alice, Method::PATCH, "contributor").await;
    let revise_key = revise_req["key"].as_str().unwrap();
    assert_eq!(
        read(server, alice, revise_key).await["waits_on"]["name"],
        "bob"
    );
    let revised = revise(server, alice_agent, revise_key, json!({"rule": true})).await;
    assert_eq!(revised["waits_on"]["name"], "alice");
    assert_eq!(
        read(server, alice, revise_key).await["waits_on"]["name"],
        "alice"
    );
    assert_waiting_on(server, alice, &revised["proposals"][0], "alice").await;

    let (append_req, task) = assign_bob_non_rule(server, alice, Some(alice_agent), non_rule).await;
    space_member(server, alice, Method::PATCH, "contributor").await;
    let append_key = append_req["key"].as_str().unwrap();
    assert_eq!(
        read(server, alice, append_key).await["waits_on"]["name"],
        "bob"
    );
    let appended = submit(
        server,
        alice_agent,
        json!({"action":"change","version":1,"target_key":rule_target["key"],"rule":true,"rationale":"Improve the guide","task_id":task.unwrap()["task_id"]}),
    )
    .await;
    assert_eq!(appended["waits_on"]["name"], "alice");
    assert!(appended.get("say").is_none(), "{appended}");
    assert_eq!(
        read(server, alice, append_key).await["waits_on"]["name"],
        "alice"
    );
    assert_waiting_on(server, alice, &appended["proposals"][1], "alice").await;
}

async fn assert_direct_mark_reroute(server: &Server, alice: &Value, mark_target: &Value) {
    let (mark_req, _) = assign_bob_non_rule(server, alice, None, mark_target).await;
    space_member(server, alice, Method::PATCH, "contributor").await;
    let mark_key = mark_req["key"].as_str().unwrap();
    assert_eq!(
        read(server, alice, mark_key).await["waits_on"]["name"],
        "bob"
    );
    body(
        request(
            server,
            alice,
            Method::POST,
            &format!(
                "{}/knowledge/{}/rule",
                namespace_space_path("team"),
                mark_target["key"].as_str().unwrap()
            ),
            json!({"version":1,"rule":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let rerouted = read(server, alice, mark_key).await;
    assert_eq!(rerouted["waits_on"]["name"], "alice");
    assert_waiting_on(server, alice, &rerouted["proposals"][0], "alice").await;
}

async fn assign_bob_non_rule(
    server: &Server,
    alice: &Value,
    agent: Option<&Value>,
    entry: &Value,
) -> (Value, Option<Value>) {
    space_member(server, alice, Method::PATCH, "admin").await;
    for index in 0..2 {
        let task = if let Some(agent) = agent {
            Some(create_task(server, agent, "team", &format!("Route rule {index}")).await)
        } else {
            None
        };
        let mut proposal = json!({"action":"change","version":1,"target_key":entry["key"],"summary":format!("Non-rule {index}")});
        if let Some(task) = &task {
            proposal["rationale"] = json!("Improve the guide");
            proposal["task_id"] = task["task_id"].clone();
        }
        let candidate = submit(server, agent.unwrap_or(alice), proposal).await;
        if candidate["waits_on"]["name"] == "bob" {
            return (candidate, task);
        }
    }
    panic!("rotation assigns bob");
}

async fn assert_waiting_on(server: &Server, alice: &Value, proposal: &Value, expected: &str) {
    let response = request(
        server,
        alice,
        Method::POST,
        &format!(
            "{}/knowledge/proposals/{}/approve",
            namespace_space_path("team"),
            proposal["id"].as_str().unwrap()
        ),
        json!({"hash": proposal["hash"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let waiting: Value = response.json().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    assert_eq!(waiting["waiting_on"], expected);
    assert!(waiting.get("destination").is_none());
    assert!(waiting.get("interval").is_none());
}

async fn assert_demoted_rule_handoff(
    server: &Server,
    alice: &Value,
    bob: &Value,
    (req_key, proposal_id, hash): (&str, &str, &str),
) {
    let bob_member = format!("{}/members/bob", namespace_space_path("team"));
    body(
        request(
            server,
            alice,
            Method::PATCH,
            &bob_member,
            json!({"role":"contributor"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let rerouted = read(server, alice, req_key).await;
    assert_eq!(rerouted["waits_on"]["name"], "alice");
    assert_eq!(
        read(server, bob, req_key).await["proposals"][0]["decisions"],
        json!([])
    );

    let also = list_page(
        server,
        bob,
        &namespace_path("/requests"),
        &[("space", "team"), ("view", "also_decide")],
    )
    .await;
    assert!(
        !also["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["proposals"][0]["rule_change"] == true)
    );
    for decision in ["approve", "decline"] {
        assert_problem(
            request(
                server,
                bob,
                Method::POST,
                &format!(
                    "{}/knowledge/proposals/{proposal_id}/{decision}",
                    namespace_space_path("team")
                ),
                json!({"hash": hash}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
}

#[tokio::test]
async fn inbox_view_isolates_second_account_and_second_tenant() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["texts"]["advanced"]["name"] = json!(20),
    )
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &alice, "alice").await;
    let asked = body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{}/ask", requests_path()),
            json!({"to": to, "question": "Approve?", "options": [{"label": "Yes"}]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let alice_web = create_password_session_ok(&server, DEVICE_A).await;
    let team_inbox = namespace_path("/requests");
    let agent_id = asked["requester_agent_id"].as_str().unwrap();
    for view in ["waiting", "inbox"] {
        let visible = web_page(
            &server,
            &alice_web,
            &team_inbox,
            &[("view", view), ("agent", agent_id)],
        )
        .await;
        assert_eq!(visible["items"].as_array().unwrap().len(), 1);
        assert_eq!(visible["items"][0]["id"], asked["id"]);
    }

    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_team = web_page(&server, &bob_web, &team_inbox, &[("view", "inbox")]).await;
    assert_eq!(bob_team["items"], json!([]));
    assert_problem(
        web_response(
            &server,
            &bob_web,
            &format!("/v1/namespaces/{TEST_USERNAME}/requests"),
            &[("view", "inbox")],
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn inbox_and_waiting_hide_private_space_filters() {
    let server = two_people().await;
    let owner = server.tokens().await;
    let private = body(
        request(
            &server,
            &owner,
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":"Private team", "visibility":"private"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let id = private["id"].as_str().unwrap();
    let other = create_password_session_for(&server, "bob", DEVICE_A).await;
    let inbox = namespace_path("/requests");
    for view in ["waiting", "inbox"] {
        for space in ["private-team", "missing-space", id] {
            assert_problem(
                web_response(&server, &other, &inbox, &[("view", view), ("space", space)]).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
        }
    }
    server.stop().await;
}

async fn assert_request_decisions(server: &Server, alice: &Value, bob: &Value, request1: &Value) {
    let path = namespace_path("/requests");
    let id = request1["id"].as_str().unwrap();
    let own = submit(server, bob, creation("Bob-own")).await;
    assert_eq!(
        own["proposals"][0]["decisions"],
        json!([{ "operation":"decline_knowledge", "label":"Decline", "required_parts":[], "bound":{"proposal":own["proposals"][0]["id"],"hash":own["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }])
    );
    let agent = authorize_for(server, bob, "Reader").await;
    assert_eq!(
        list_page(server, &agent, &format!("{path}/{id}"), &[]).await["proposals"][0]["decisions"],
        json!([])
    );
    space_member(server, alice, Method::PATCH, "viewer").await;
    assert_eq!(
        list_page(server, bob, &format!("{path}/{id}"), &[]).await["proposals"][0]["decisions"],
        json!([])
    );
    assert_problem(
        request(
            server,
            bob,
            Method::GET,
            &format!("{path}/R-999"),
            Value::Null,
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn non_lead_join_decline_refuses_role_before_validation() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let patch = request(
        &server,
        &alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok": true}),
    )
    .await;
    body(patch, StatusCode::OK).await;
    pending_member_join(&server, &alice, "Join gated").await;
    let rows = list(&server, &alice, &requests_path()).await;
    let join_id = rows[0]["id"].as_str().unwrap();
    let non_lead_decline = request(
        &server,
        &bob,
        Method::POST,
        &by_key(&format!("{join_id}/decline")),
        json!({"reason": "No"}),
    )
    .await;
    assert_problem(
        non_lead_decline,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}
