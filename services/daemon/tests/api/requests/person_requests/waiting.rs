use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{DateTime, Utc};
use jiff::{Timestamp, tz::TimeZone};
use sea_orm::{
    ConnectionTrait,
    sea_query::{Alias, Expr, ExprTrait, Query},
};
use tokio::time::sleep;
use uuid::Uuid;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    call, create_password_session_for, create_password_session_ok, create_space, done_result,
    exchange_client_with, join_agent_in_space, list, list_page, list_response, login,
    namespace_path, namespace_space_path, password_session, request, two_people, web_page,
    web_response,
};
use crate::idempotency::replay;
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
    let request1 = submit(&server, &alice, creation("team-entry")).await;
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

#[tokio::test]
async fn agent_waiting_list_gives_no_short_link() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob helper").await;
    let asking = authorize_for(&server, &alice, "Asking agent").await;
    let session = json!({"session_id":"sess-b"});
    call(&server, &agent, "list_arrivals", session.clone()).await;
    let to = person_id(&server, &alice, "bob").await;
    let question = json!({"space_id":server.space_id(),"to":to,"question":"Which lane?",
        "wait":false,"session_id":"sess-a"});
    let asked = call(&server, &asking, "ask_question", question).await;
    let arrived = call(&server, &agent, "list_arrivals", session.clone()).await;
    let start = call(&server, &agent, "get_session_start", session).await;
    let path = namespace_path("/requests");
    let listed = list_page(&server, &agent, &path, &[]).await;
    assert_eq!(arrived["items"][0]["kind"], "request");
    assert_eq!(arrived["items"][0]["request_id"], asked["id"]);
    assert_eq!(start["waiting"]["items"][0]["request_id"], asked["id"]);
    assert_eq!(listed["items"][0]["request_id"], asked["id"]);
    for waiting in [&arrived, &start["waiting"], &listed] {
        assert!(!waiting.to_string().contains("/r/"), "{waiting}");
    }
    let own = list_page(&server, &bob, &path, &[]).await;
    let arguments = json!({"space_id":server.space_id()});
    let in_space = call(&server, &agent, "list_requests", arguments).await;
    for list in [own, in_space] {
        let link = list["items"][0]["short_link"].as_str();
        assert!(link.is_some_and(|link| link.contains("/r/")), "{list}");
    }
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
    assert!(!appended["say"].as_str().unwrap().contains("bob"));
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
#[expect(
    clippy::too_many_lines,
    reason = "one inbox read journey covers paging across a resolution, ordering and refusals"
)]
async fn inbox_view_pages_across_a_resolution_for_web_sessions() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let agent = authorize_for(&server, &alice, "Asker").await;
    let to = person_id(&server, &alice, "alice").await;
    let path = requests_path();
    let inbox_path = namespace_path("/requests");
    let mut asked = Vec::new();
    for index in 0..3 {
        let question = body(
            request(
                &server,
                &agent,
                Method::POST,
                &format!("{path}/ask"),
                json!({"to":to,"question":format!("Question {index}"),"options":[{"label":"Yes"}]}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
        asked.push(question);
    }
    assert_waiting_cursor_survives_space_rename(&server, &alice, &web, &inbox_path).await;
    let path = format!("{}/requests", namespace_space_path("team-renamed"));
    sleep(Duration::from_millis(5)).await;
    let first_option = asked[1]["words"]["options"][0]["id"].clone();
    let answered = replay(
        &server,
        &alice,
        (
            Method::POST,
            &format!("{path}/{}/answer", asked[1]["id"].as_str().unwrap()),
        ),
        (json!({"option": first_option}), None),
        StatusCode::OK,
    )
    .await
    .0;
    let inbox = web_page(
        &server,
        &web,
        &inbox_path,
        &[("view", "inbox"), ("limit", "2"), ("space", "team")],
    )
    .await;
    assert!(inbox["as_of"].is_string());
    let items = inbox["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], answered["id"]);
    assert_eq!(items[0]["state"], "resolved");
    assert_eq!(items[1]["id"], asked[2]["id"]);
    assert_eq!(items[1]["state"], "open");
    for item in items {
        assert!(item["position"].is_string());
        assert_eq!(item["asker"]["kind"], "agent");
        assert!(item["asker"]["id"].is_string());
        assert_eq!(
            item["asker"]["sponsor"],
            json!({"id":to,"name":TEST_USERNAME})
        );
        assert_eq!(
            item["asker"]["vendor"],
            json!({"name":"Asker","strength":"self_described"})
        );
        assert!(item["asked_at"].is_string());
        assert!(item["receipts"].is_object());
    }
    let cursor = inbox["next_cursor"].as_str().unwrap().to_owned();
    let as_of = inbox["as_of"].as_str().unwrap().to_owned();
    sleep(Duration::from_millis(5)).await;
    let second_option = asked[0]["words"]["options"][0]["id"].clone();
    replay(
        &server,
        &alice,
        (
            Method::POST,
            &format!("{path}/{}/answer", asked[0]["id"].as_str().unwrap()),
        ),
        (json!({"option": second_option}), None),
        StatusCode::OK,
    )
    .await;
    let next = web_page(
        &server,
        &web,
        &inbox_path,
        &[
            ("view", "inbox"),
            ("limit", "2"),
            ("space", server.space_id()),
            ("after", &cursor),
            ("as_of", &as_of),
        ],
    )
    .await;
    let next_items = next["items"].as_array().unwrap();
    assert_eq!(next_items.len(), 1);
    assert_eq!(next_items[0]["id"], asked[0]["id"]);
    assert_eq!(next_items[0]["state"], "resolved");
    let mut seen = BTreeSet::new();
    for item in items.iter().chain(next_items.iter()) {
        seen.insert(item["id"].as_str().unwrap().to_owned());
    }
    assert_eq!(seen.len(), 3);
    for question in &asked {
        assert!(seen.contains(question["id"].as_str().unwrap()));
    }
    let newest = web_page(
        &server,
        &web,
        &inbox_path,
        &[("view", "inbox"), ("limit", "10")],
    )
    .await;
    let oldest = web_page(
        &server,
        &web,
        &inbox_path,
        &[("view", "inbox"), ("order", "oldest"), ("limit", "10")],
    )
    .await;
    let newest_ids: Vec<&str> = newest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    let oldest_ids: Vec<&str> = oldest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        oldest_ids,
        newest_ids.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_problem(
        web_response(
            &server,
            &web,
            &inbox_path,
            &[
                ("view", "inbox"),
                ("space", server.space_id()),
                ("after", &cursor),
                ("as_of", "2000-01-01T00:00:00.000Z"),
            ],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_problem(
        list_response(&inbox_path, &server, &alice, &[("view", "inbox")]).await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
    assert_problem(
        web_response(
            &server,
            &web,
            "/v1/namespaces/other/requests",
            &[("view", "inbox")],
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

async fn assert_waiting_cursor_survives_space_rename(
    server: &Server,
    alice: &Value,
    web: &Value,
    inbox_path: &str,
) {
    let first = web_page(
        server,
        web,
        inbox_path,
        &[("view", "waiting"), ("order", "space"), ("limit", "1")],
    )
    .await;
    let cursor = first["next_cursor"].as_str().unwrap();
    let renamed = request(
        server,
        alice,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"slug":"team-renamed"}),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    let next = web_page(
        server,
        web,
        inbox_path,
        &[
            ("view", "waiting"),
            ("order", "space"),
            ("limit", "2"),
            ("cursor", cursor),
        ],
    )
    .await;
    let rest = next["items"].as_array().unwrap();
    assert_eq!(rest.len(), 2);
    assert!(rest.iter().all(|row| row["id"] != first["items"][0]["id"]));
    assert_eq!(next["next_cursor"], Value::Null);
}

#[tokio::test]
async fn inbox_view_isolates_second_account_and_second_tenant() {
    let server = two_people().await;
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
    let visible = web_page(&server, &alice_web, &team_inbox, &[("view", "inbox")]).await;
    assert_eq!(visible["items"].as_array().unwrap().len(), 1);
    assert_eq!(visible["items"][0]["id"], asked["id"]);

    let bob_resp = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(bob_resp.status(), StatusCode::CREATED);
    let bob_web: Value = bob_resp.json().await.unwrap();
    let bob_team = web_page(&server, &bob_web, &team_inbox, &[("view", "inbox")]).await;
    assert_eq!(bob_team["items"], json!([]));
    assert_private_request_space_answers_not_found(&server, &alice, &bob_web, &team_inbox).await;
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

async fn assert_private_request_space_answers_not_found(
    server: &Server,
    owner: &Value,
    other: &Value,
    inbox: &str,
) {
    let private = body(
        request(
            server,
            owner,
            Method::POST,
            &namespace_path("/spaces"),
            json!({"name":"Private team", "visibility":"private"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let id = done_result(private)["id"].as_str().unwrap().to_owned();
    for view in ["waiting", "inbox"] {
        for space in ["private-team", "missing-space", &id] {
            assert_problem(
                web_response(server, other, inbox, &[("view", view), ("space", space)]).await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
        }
    }
}

#[tokio::test]
async fn waiting_resolved_uses_profile_day_and_keeps_passed_on_requests() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let resolved = resolve_passed_requests(&server, &alice, &bob).await;
    create_space(&server, &alice, "Other").await;
    let pending = body(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("other")),
            json!({"proposals":[creation("Pending")]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    age_resolved_requests(&server, &alice, &resolved).await;
    let path = namespace_path("/requests");
    let page = list_page(&server, &alice, &path, &[]).await;
    assert_eq!(page["head"]["total"], 1);
    assert_eq!(page["resolved"].as_array().unwrap().len(), 1);
    assert_eq!(page["resolved"][0]["id"], resolved[0]["id"]);
    assert_eq!(page["resolved"][0]["decided_by"], "bob");
    assert!(page["resolved"][0]["decided_at"].is_string());
    assert_eq!(page["resolved"][0]["proposals"][0]["status"], "approved");
    assert_empty_resolved(&server, &alice, (&pending, &resolved)).await;
    let alice_member = format!("{}/members/alice", namespace_space_path("team"));
    body(
        request(
            &server,
            &bob,
            Method::PATCH,
            &alice_member,
            json!({"role":"viewer","confirm":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let hidden = list_page(&server, &alice, &path, &[]).await;
    assert_eq!(hidden["resolved"].as_array().unwrap().len(), 1);
    assert_eq!(hidden["resolved"][0]["id"], pending["id"]);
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

async fn resolve_passed_requests(server: &Server, alice: &Value, bob: &Value) -> Vec<Value> {
    let mut resolved = Vec::new();
    for number in 1..=7 {
        resolved.push(submit(server, alice, creation(&format!("Resolved-{number}"))).await);
    }
    space_member(server, alice, Method::PATCH, "owner").await;
    let alice_member = format!("{}/members/alice", namespace_space_path("team"));
    body(
        request(
            server,
            alice,
            Method::PATCH,
            &alice_member,
            json!({"role":"contributor"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let passed = read(server, alice, "R-1").await;
    assert_eq!(passed["waits_on"]["name"], "bob");
    assert!(
        passed["assignments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|assignment| assignment["from"]["name"] == "alice"
                && assignment["to"]["name"] == "bob")
    );
    for request in &resolved {
        approve(server, bob, request["key"].as_str().unwrap()).await;
    }
    resolved
}

async fn age_resolved_requests(server: &Server, alice: &Value, resolved: &[Value]) {
    let database = set_waiting_time_zone(server, alice).await;
    let now = Utc::now().timestamp_millis();
    let midnight = Timestamp::from_millisecond(now)
        .unwrap()
        .to_zoned_datetime(TimeZone::get("America/New_York").unwrap())
        .start_of_day()
        .unwrap()
        .timestamp()
        .as_millisecond();
    let times = [
        midnight + (now - midnight) / 2,
        midnight - 1,
        now - 2 * 86_400_000,
        now - 3 * 86_400_000,
        now - 4 * 86_400_000,
        now - 5 * 86_400_000,
        now - 91 * 86_400_000,
    ];
    for (row, at) in resolved.iter().zip(times) {
        database
            .execute(
                Query::update()
                    .table(Alias::new("space_person_request"))
                    .value(
                        Alias::new("decided_at"),
                        DateTime::from_timestamp_millis(at).unwrap().fixed_offset(),
                    )
                    .value(
                        Alias::new("created_at"),
                        DateTime::from_timestamp_millis(at - 1000)
                            .unwrap()
                            .fixed_offset(),
                    )
                    .and_where(
                        Expr::col(Alias::new("id"))
                            .eq(Uuid::parse_str(row["id"].as_str().unwrap()).unwrap()),
                    ),
            )
            .await
            .unwrap();
    }
    database.close().await.unwrap();
}

async fn set_waiting_time_zone(server: &Server, alice: &Value) -> sea_orm::DatabaseConnection {
    let profile = list_page(server, alice, "/v1/me/profile", &[]).await;
    let database = server.directory.open_database().await;
    database
        .execute(
            Query::update()
                .table(Alias::new("account"))
                .value(Alias::new("time_zone"), "America/New_York")
                .and_where(
                    Expr::col(Alias::new("id"))
                        .eq(Uuid::parse_str(profile["id"].as_str().unwrap()).unwrap()),
                ),
        )
        .await
        .unwrap();
    assert_eq!(
        list_page(server, alice, "/v1/me/profile", &[]).await["time_zone"],
        "America/New_York"
    );
    database
}

async fn assert_empty_resolved(
    server: &Server,
    alice: &Value,
    (pending, resolved): (&Value, &[Value]),
) {
    let path = namespace_path("/requests");
    let child = pending["proposals"][0]["id"].as_str().unwrap();
    body(
        request(
            server,
            alice,
            Method::POST,
            &format!(
                "{}/knowledge/proposals/{child}/approve",
                namespace_space_path("other")
            ),
            json!({"hash":pending["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let empty = list_page(server, alice, &path, &[]).await;
    assert_eq!(empty["head"]["total"], 0);
    assert_eq!(empty["resolved"].as_array().unwrap().len(), 5);
    assert_eq!(empty["resolved"][0]["id"], pending["id"]);
    assert_eq!(empty["resolved"][0]["decided_by"], "alice");
    assert!(empty["resolved"][0]["decided_at"].is_string());
    assert_eq!(empty["resolved"][0]["proposals"][0]["status"], "approved");
    let filtered_other = list_page(server, alice, &path, &[("space", "other")]).await;
    assert_eq!(filtered_other["resolved"].as_array().unwrap().len(), 1);
    assert_eq!(filtered_other["resolved"][0]["id"], pending["id"]);
    assert_eq!(filtered_other["counts"], empty["counts"]);
    assert!(
        !empty["resolved"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == resolved[6]["id"])
    );
}

#[tokio::test]
async fn waiting_kind_filter_rejects_agent_join_and_request_endpoints_decide_join() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let patch = request(
        &server,
        &owner,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok": true}),
    )
    .await;
    body(patch, StatusCode::OK).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    assert_agent_join_filter_rejected(&server, &owner, &web).await;
    pending_member_join(&server, &owner, "Join one").await;
    pending_member_join(&server, &owner, "Join two").await;
    let rows = list(&server, &owner, &requests_path()).await;
    let first = rows[1]["id"].as_str().unwrap().to_owned();
    let second = rows[0]["id"].as_str().unwrap().to_owned();
    assert_join_decline_path(&server, &owner, &first).await;
    assert_join_approve_path(&server, &owner, &web, (&first, &second)).await;
    server.stop().await;
}

async fn assert_agent_join_filter_rejected(server: &Server, owner: &Value, web: &Value) {
    let ns_requests = namespace_path("/requests");
    let bad_waiting = list_response(
        &ns_requests,
        server,
        owner,
        &[("view", "waiting"), ("kind", "agent_join")],
    )
    .await;
    assert_problem(
        bad_waiting,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let bad_inbox = web_response(
        server,
        web,
        &ns_requests,
        &[("view", "inbox"), ("kind", "agent_join")],
    )
    .await;
    assert_problem(
        bad_inbox,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
}

async fn assert_join_decline_path(server: &Server, owner: &Value, first: &str) {
    let with_reason = request(
        server,
        owner,
        Method::POST,
        &by_key(&format!("{first}/decline")),
        json!({"reason": "no"}),
    )
    .await;
    assert_problem(
        with_reason,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let declined = body(
        request(
            server,
            owner,
            Method::POST,
            &by_key(&format!("{first}/decline")),
            json!({}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(declined["resolution"]["decision"], "decline_agent");
    let repeat_decline = request(
        server,
        owner,
        Method::POST,
        &by_key(&format!("{first}/decline")),
        json!({}),
    )
    .await;
    assert_problem(
        repeat_decline,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
}

async fn assert_join_approve_path(
    server: &Server,
    owner: &Value,
    web: &Value,
    (first, second): (&str, &str),
) {
    let web_post = |path: String| {
        let req = server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(web["access_token"].as_str().unwrap())
            .json(&json!({}));
        async move { req.send().await.unwrap() }
    };
    assert_problem(
        web_post(by_key(&format!("{first}/approve"))).await,
        StatusCode::CONFLICT,
        "request.already_decided",
    )
    .await;
    let waiting = request(
        server,
        owner,
        Method::POST,
        &by_key(&format!("{second}/approve")),
        json!({}),
    )
    .await;
    assert_eq!(waiting.status(), StatusCode::ACCEPTED);
    let waiting = waiting.json::<Value>().await.unwrap();
    assert_eq!(waiting["outcome"], "waiting");
    let join = read(server, owner, second).await;
    assert!(join["short_link"].as_str().unwrap().contains("/r/"));
    assert_eq!(waiting["short_link"], join["short_link"]);
    let approved = body(
        web_post(by_key(&format!("{second}/approve"))).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(approved["resolution"]["decision"], "ok_agent");
    assert_eq!(approved["agent_join"]["state"], "active");
    let repeat_approved = body(
        web_post(by_key(&format!("{second}/approve"))).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(repeat_approved["resolution"]["decision"], "ok_agent");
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

/// Bob's "Harbor" asks to join a space where agents wait for an OK, which Alice gives.
#[tokio::test]
async fn join_request_action_names_agent_person_for_another_reader() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let space = create_space(&server, &alice, "Team").await;
    let reviewer = authorize_for(&server, &alice, "Reviewer").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    // An agent's waiting list covers only the spaces it has joined.
    join_agent_in_space(&server, &alice, &reviewer, "team", "Reviewer").await;
    let settings = (
        Method::PATCH,
        namespace_space_path("team"),
        json!({"agent_ok":true}),
    );
    let changed = request(&server, &alice, settings.0, &settings.1, settings.2).await;
    assert_eq!(changed.status(), StatusCode::OK);
    let bob = login(&server, "bob").await;
    pending_member_join(&server, &bob, "Harbor").await;

    let web = create_password_session_ok(&server, DEVICE_A).await;
    let pending = web_page(&server, &web, &requests_path(), &[]).await["items"][0].clone();
    let own_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let path = format!("{}/{}", requests_path(), pending["id"].as_str().unwrap());
    let own = web_page(&server, &own_web, &path, &[]).await;
    let arguments = json!({"space_id":space["id"]});
    let listed = call(&server, &reviewer, "list_requests", arguments).await;
    let waiting = list_page(&server, &reviewer, &namespace_path("/requests"), &[]).await;

    let answers = [
        &pending,
        &own,
        &listed["items"][0],
        &waiting["items"][0]["request"],
    ];
    let actions = answers.map(|item| &item["words"]["action"]);
    let named = "bob's Harbor's request to work in Team";
    assert_eq!(
        actions,
        [named, "Harbor's request to work in Team", named, named]
    );
    server.stop().await;
}
