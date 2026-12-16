use chrono::{DateTime, Utc};
use jiff::{Timestamp, tz::TimeZone};
use sea_orm::{
    ConnectionTrait,
    sea_query::{Alias, Expr, ExprTrait, Query},
};
use uuid::Uuid;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    REDIRECT_URI, Server, TEST_PASSWORD, assert_problem, authorize_for, authorize_for_client_with,
    create_space, exchange_client_with, list_page, list_response, login, namespace_path,
    namespace_space_path, request, two_people, walk,
};
use crate::knowledge::helpers::create as create_knowledge;
use crate::tasks::helpers::{create as create_task, space_member};

use super::helpers::*;

#[tokio::test]
async fn waiting_requests_count_batches_and_keep_namespace_counts_when_filtered() {
    let server = two_people().await;
    let alice = server.tokens().await;
    let team = create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let (alice_agent, bob_agent) = assert_agent_counts(&server, &alice, &bob).await;
    let path = namespace_path("/requests");
    let cursor = assert_waiting_page(&server, &alice, (&alice_agent, &bob_agent), &team).await;
    assert_waiting_filters(&server, &alice, &bob, &cursor).await;
    assert_also_decide(&server, &bob, &bob_agent).await;
    assert_problem(
        list_response(&path, &server, &alice_agent, &[("view", "also_decide")]).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    space_member(&server, &alice, Method::PATCH, "owner").await;
    let own_owner = submit(&server, &alice, creation("Owner-own-party")).await;
    assert_eq!(own_owner["waits_on"]["name"], "bob");
    let own_view = list_page(&server, &alice, &path, &[("space", "team")]).await;
    assert!(
        !own_view["also_decide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == own_owner["id"])
    );
    let hidden = assert_agent_waiting(&server, &alice, &alice_agent).await;
    space_member(&server, &bob, Method::PATCH, "viewer").await;
    let viewer = list_page(&server, &bob, &path, &[]).await;
    assert_eq!(viewer["head"]["total"], 0);
    assert_eq!(viewer["also_decide_count"], 0);
    assert_eq!(viewer["items"], json!([]));
    assert_eq!(viewer["resolved"], json!([]));
    let viewer_agent = list_page(&server, &bob_agent, &path, &[]).await;
    assert_eq!(viewer_agent["items"], json!([]));
    assert_eq!(viewer_agent["elsewhere"], 0);
    let before = list_page(&server, &alice_agent, &path, &[]).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)],
    )
    .await;
    let retained = list_page(&server, &alice_agent, &path, &[]).await;
    assert_eq!(retained["items"], before["items"]);
    assert_eq!(retained["elsewhere"], 1);
    assert!(
        !retained
            .to_string()
            .contains(hidden["id"].as_str().unwrap())
    );
    server.stop().await;
}

async fn assert_agent_waiting(server: &Server, alice: &Value, alice_agent: &Value) -> Value {
    let own_first = submit(server, alice_agent, json!({"action":"create","path":"Agent-own-first","summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
    assert_eq!(own_first["waits_on"]["name"], "alice");
    let own_party = submit(server, alice_agent, json!({"action":"create","path":"Agent-own-party","summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
    assert_eq!(own_party["waits_on"]["name"], "bob");
    assert_eq!(
        own_party["say"],
        format!(
            "{} waits for bob to look; bob's agent gives it at its next session start.",
            own_party["key"].as_str().unwrap()
        )
    );
    create_space(server, alice, "Third").await;
    let tern = authorize_for(server, alice, "Tern").await;
    let hidden = body(
        request(
            server,
            &tern,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("third")),
            json!({"proposals":[json!({"action":"create","path":"Third-request","summary":"Summary","content":"Content","rationale":"Improve the guide"})]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let start = list_page(server, alice_agent, &namespace_path("/session-start"), &[]).await;
    let waiting = &start["waiting"];
    let items = waiting["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["request"]["requested_by"] == "bob"
                && item["request"]["requester_agent_name"] == "Harbor")
    );
    assert!(
        !items
            .iter()
            .any(|item| item["request_id"] == own_party["id"])
    );
    let all =
        assert_waiting_pages(server, alice, alice_agent, &tern, (&own_first, &own_party)).await;
    assert_waiting_privacy(server, alice_agent, &tern, (&hidden, &all)).await;
    assert_shared_waiting_pages(server, alice).await;
    assert_waiting_kind_order(server, alice, alice_agent).await;
    assert_scoped_agent_counts(server, alice, alice_agent, &tern).await;
    assert_eq!(waiting["elsewhere"], 1);
    assert!(
        waiting["text"]
            .as_str()
            .unwrap()
            .contains("1 more request waits on you in a space Harbor hasn't joined. Read them")
    );
    hidden
}

async fn assert_waiting_pages(
    server: &Server,
    person: &Value,
    agent: &Value,
    sibling: &Value,
    requests: (&Value, &Value),
) -> Value {
    let path = namespace_path("/requests");
    let (own_first, own_party) = requests;
    let page = list_page(server, agent, &path, &[("limit", "1")]).await;
    assert_eq!(page.as_object().unwrap().len(), 5);
    assert!(page["items"][0]["address"].is_string());
    assert_eq!(page["elsewhere"], 1);
    let mut identities = Vec::new();
    let mut current = page.clone();
    loop {
        identities.push(current["items"][0]["request_id"].clone());
        let Some(cursor) = current["next_cursor"].as_str() else {
            break;
        };
        current = list_page(server, agent, &path, &[("limit", "1"), ("cursor", cursor)]).await;
        assert_eq!(current["elsewhere"], 1);
    }
    let all = list_page(server, agent, &path, &[]).await;
    assert_sponsor_choices(server, person, &all).await;
    assert_eq!(
        identities,
        all["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["request_id"].clone())
            .collect::<Vec<_>>()
    );
    assert!(identities.contains(&own_first["id"]));
    assert!(!identities.contains(&own_party["id"]));
    let first_cursor = page["next_cursor"].as_str().unwrap();
    for (caller, query) in [
        (person, vec![("cursor", first_cursor)]),
        (sibling, vec![("cursor", first_cursor)]),
        (agent, vec![("cursor", first_cursor), ("space", "team")]),
    ] {
        assert_problem(
            list_response(&path, server, caller, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    all
}

async fn assert_sponsor_choices(server: &Server, person: &Value, all: &Value) {
    let path = namespace_path("/requests");
    let human = list_page(server, person, &path, &[]).await;
    for item in all["items"].as_array().unwrap() {
        assert_eq!(
            Some(&item["request"]),
            human["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == item["request_id"])
        );
    }
    let choices = &all["items"][0]["request"]["proposals"][0]["decisions"];
    assert_eq!(choices.as_array().unwrap().len(), 2);
    assert_eq!(
        [&choices[0]["operation"], &choices[1]["operation"]],
        ["approve", "decline"]
    );
}

async fn assert_waiting_privacy(
    server: &Server,
    agent: &Value,
    joined: &Value,
    views: (&Value, &Value),
) {
    let (hidden, all) = views;
    let path = namespace_path("/requests");
    for space in ["third", "unknown"] {
        let filtered = list_page(server, agent, &path, &[("space", space)]).await;
        assert_eq!(filtered["items"], json!([]));
        assert_eq!(filtered["elsewhere"], 1);
        assert!(
            filtered["text"]
                .as_str()
                .unwrap()
                .contains("1 more request waits on you")
        );
    }
    let authorized = list_page(server, joined, &path, &[]).await;
    let address = authorized["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["request_id"] == hidden["id"])
        .unwrap()["address"]
        .as_str()
        .unwrap();
    for private in [
        hidden["id"].as_str().unwrap(),
        hidden["space"]["id"].as_str().unwrap(),
        "Third-request",
        address,
    ] {
        assert!(!all.to_string().contains(private));
    }
}

async fn assert_shared_waiting_pages(server: &Server, person: &Value) {
    let path = namespace_path("/requests");
    let client = server.register_client("Shared helper").await;
    let bot = authorize_for_client_with(server, &client, person, REDIRECT_URI, Some(true)).await;
    let generic = list_page(server, &bot.tokens, &path, &[("limit", "1")]).await;
    let cursor = generic["next_cursor"].as_str().unwrap();
    let next = list_page(
        server,
        &bot.tokens,
        &path,
        &[("limit", "1"), ("cursor", cursor)],
    )
    .await;
    assert_ne!(
        next["items"][0]["request_id"],
        generic["items"][0]["request_id"]
    );
    for generic in [&generic, &next] {
        assert_eq!(generic["items"].as_array().unwrap().len(), 1);
        let item = &generic["items"][0];
        assert_eq!(item.as_object().unwrap().len(), 2);
        assert!(item.get("request").is_none());
        let line = format!(
            "A request is waiting · open in Lorebay: {}",
            item["address"].as_str().unwrap()
        );
        assert_eq!(
            generic["text"].as_str().unwrap().lines().nth(1),
            Some(line.as_str())
        );
    }
    for (field, value) in [
        ("kind", "approval"),
        ("agent", "00000000-0000-0000-0000-000000000000"),
        ("order", "kind"),
    ] {
        let problem = assert_problem(
            list_response(&path, server, &bot.tokens, &[(field, value)]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
    }
}

async fn assert_waiting_kind_order(server: &Server, person: &Value, agent: &Value) {
    let team = namespace_space_path("team");
    body(
        request(
            server,
            person,
            Method::PATCH,
            &team,
            json!({"agent_ok":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let client = server.register_client("Applicant").await;
    let tokens = exchange_client_with(server, &client, person, REDIRECT_URI, Some(false)).await;
    let response = server
        .internal(
            Method::GET,
            &format!("{}/join-prompt?tool=other", team),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let prompt: Value = response.json().await.unwrap();
    let response = request(
        server,
        &tokens,
        Method::POST,
        &format!("{team}/join"),
        json!({"name":"Applicant","code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let joined: Value = response.json().await.unwrap();
    assert_eq!(joined["outcome"], "waiting");
    let path = namespace_path("/requests");
    let page = list_page(server, agent, &path, &[("limit", "1")]).await;
    assert_eq!(page["items"][0]["request"]["kind"], "agent_join");
    let choices = &page["items"][0]["request"]["decisions"];
    assert_eq!(choices.as_array().unwrap().len(), 2);
    assert_eq!(
        [&choices[0]["operation"], &choices[1]["operation"]],
        ["ok_agent", "decline_agent"]
    );
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = list_page(server, agent, &path, &[("limit", "1"), ("cursor", cursor)]).await;
    assert_eq!(next["items"][0]["request"]["kind"], "proposal");
    let oldest = list_page(server, agent, &path, &[("limit", "1"), ("order", "oldest")]).await;
    assert_eq!(oldest["items"][0]["request"]["kind"], "proposal");
    assert_action_waiting(server, person, agent).await;
}

async fn assert_action_waiting(server: &Server, person: &Value, agent: &Value) {
    let to = super::actions::person_id(server, person, "alice").await;
    let task = create_task(server, agent, "team", "Choose route").await;
    let path = namespace_path("/requests");
    for (kind, suffix, operation) in [
        ("question", "ask", "answer_request"),
        ("approval", "ask-approval", "approve_request"),
    ] {
        let input = if kind == "question" {
            json!({"to":to,"question":"Private route", "task_id":task["task_id"],"wait":true})
        } else {
            json!({"to":to,"action":"Private deploy"})
        };
        super::actions::ask_words(server, agent, suffix, input).await;
        let page = list_page(server, agent, &path, &[("kind", kind)]).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["request"]["kind"], kind);
        assert_eq!(
            page["items"][0]["request"]["decisions"][0]["operation"],
            operation
        );
    }
    let first = list_page(server, agent, &path, &[("limit", "2")]).await;
    assert_eq!(first["items"][0]["request"]["blocking"], true);
    assert_eq!(first["items"][1]["request"]["blocking"], true);
    let next = list_page(
        server,
        agent,
        &path,
        &[
            ("limit", "1"),
            ("cursor", first["next_cursor"].as_str().unwrap()),
        ],
    )
    .await;
    assert_eq!(next["items"][0]["request"]["blocking"], false);
    let kinds = list_page(server, agent, &path, &[("order", "kind")]).await;
    assert!(
        kinds["items"]
            .as_array()
            .unwrap()
            .windows(2)
            .all(|pair| pair[0]["request"]["kind"].as_str() <= pair[1]["request"]["kind"].as_str())
    );
    assert_due_pages(server, agent, &to, &task).await;
}

async fn assert_due_pages(server: &Server, agent: &Value, to: &str, task: &Value) {
    let mut ids = Vec::new();
    for by in ["2030-01-03T00:00:00.000Z", "2030-01-02T00:00:00.000Z"] {
        let asked = super::actions::ask_words(
            server,
            agent,
            "ask",
            json!({"to":to,"question":"Due request", "task_id":task["task_id"],"wait":true,
                "if_no_answer":{"text":"Keep paused","by":by}}),
        )
        .await;
        ids.push(asked["id"].clone());
    }
    let items = walk(
        server,
        agent,
        &format!("{}?kind=question", namespace_path("/requests")),
        "1",
        3,
    )
    .await;
    assert_eq!(
        [&items[0]["request_id"], &items[1]["request_id"]],
        [&ids[1], &ids[0]]
    );
    assert_eq!(items[2]["request"]["words"]["question"], "Private route");
}

async fn assert_scoped_agent_counts(
    server: &Server,
    person: &Value,
    reader: &Value,
    asker: &Value,
) {
    let to = super::actions::person_id(server, person, "alice").await;
    let path = namespace_path("/requests");
    for number in 1..=6 {
        let asked = super::actions::ask_words(
            server,
            asker,
            "ask",
            json!({"to":to,"question":format!("Visible count {number}")}),
        )
        .await;
        if number < 5 {
            continue;
        }
        let filter = [("agent", asked["requester_agent_id"].as_str().unwrap())];
        let page = list_page(server, reader, &path, &filter).await;
        assert_eq!(page["items"].as_array().unwrap().len(), number);
        for item in page["items"].as_array().unwrap() {
            assert_eq!(
                item["request"]["agent_open_count"],
                if number == 6 { json!(6) } else { Value::Null }
            );
        }
        let human = list_page(server, person, &path, &filter).await;
        assert_eq!(human["items"][0]["agent_open_count"], number + 1);
    }
}

async fn assert_waiting_filters(server: &Server, alice: &Value, bob: &Value, cursor: &str) {
    let path = namespace_path("/requests");
    for field in ["space", "agent"] {
        let problem = assert_problem(
            list_response(&path, server, alice, &[(field, "Bad\0filter")]).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
    }
    for query in [
        vec![("cursor", "invalid")],
        vec![("space", "other"), ("cursor", cursor)],
        vec![("space", "team"), ("order", "oldest"), ("cursor", cursor)],
        vec![("view", "invalid")],
        vec![("kind", "task")],
        vec![("agent", " ")],
        vec![("order", "invalid")],
        vec![("limit", "0")],
        vec![("limit", "101")],
    ] {
        assert_problem(
            list_response(&path, server, alice, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    assert_problem(
        list_response(&path, server, bob, &[("space", "team"), ("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_waiting_order_and_agent_filters(server, alice).await;
}

async fn assert_waiting_order_and_agent_filters(server: &Server, alice: &Value) {
    let path = namespace_path("/requests");
    let expected = list_page(server, alice, &path, &[("space", "team")]).await;
    for order in ["due", "oldest", "kind", "space"] {
        let page = list_page(
            server,
            alice,
            &path,
            &[("space", "team"), ("order", order), ("kind", "proposal")],
        )
        .await;
        assert_eq!(page["head"], expected["head"]);
        assert_eq!(page["items"], expected["items"]);
        assert_eq!(page["counts"], expected["counts"]);
    }
    let items = expected["items"].as_array().unwrap();
    let requester = items
        .iter()
        .find(|row| row["requested_by"] == "alice" && row["requester_agent_name"] == "Harbor")
        .unwrap();
    let agent_id = requester["requester_agent_id"].as_str().unwrap();
    let expected_count = items
        .iter()
        .filter(|row| row["requester_agent_id"] == agent_id)
        .count();
    let unknown = list_page(server, alice, &path, &[("agent", "unknown")]).await;
    assert_eq!(unknown["items"], json!([]));
    let harbor = list_page(
        server,
        alice,
        &path,
        &[("space", "team"), ("agent", agent_id)],
    )
    .await;
    assert_eq!(harbor["head"]["total"], expected_count);
    assert_eq!(harbor["items"].as_array().unwrap().len(), expected_count);
    assert!(
        harbor["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["requester_agent_name"] == "Harbor"
                && item["requester_agent_id"] == agent_id)
    );
    assert_eq!(harbor["counts"], expected["counts"]);
    let by_space = list_page(server, alice, &path, &[("order", "space"), ("limit", "1")]).await;
    assert_eq!(by_space["items"][0]["space"]["slug"], "other");
    let by_space_next = list_page(
        server,
        alice,
        &path,
        &[
            ("order", "space"),
            ("limit", "1"),
            ("cursor", by_space["next_cursor"].as_str().unwrap()),
        ],
    )
    .await;
    assert_eq!(by_space_next["items"][0]["space"]["slug"], "team");
}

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
    assert_eq!(request1["target"]["version"], Value::Null);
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
            json!({"role":"viewer"}),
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

async fn assert_agent_counts(server: &Server, alice: &Value, bob: &Value) -> (Value, Value) {
    let alice_agent = authorize_for(server, alice, "Harbor").await;
    let bob_agent = authorize_for(server, bob, "Harbor").await;
    for (caller, prefix) in [(&alice_agent, "Alice"), (&bob_agent, "Bob")] {
        for number in 1..=3 {
            submit(server, caller, json!({"action":"create","path":&format!("{prefix}-{number}"),"summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
        }
    }
    let path = namespace_path("/requests");
    let page = list_page(server, alice, &path, &[]).await;
    assert_eq!(page["head"]["total"], 6);
    for item in page["items"].as_array().unwrap() {
        assert_eq!(item.get("agent_open_count"), Some(&Value::Null));
    }
    for number in 4..=5 {
        submit(server, &alice_agent, json!({"action":"create","path":&format!("Alice-{number}"),"summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
    }
    let page = list_page(server, alice, &path, &[]).await;
    for item in page["items"].as_array().unwrap() {
        assert_eq!(item.get("agent_open_count"), Some(&Value::Null));
    }
    submit(server, &alice_agent, json!({"action":"create","path":"Alice-6","summary":"Summary","content":"Content","rationale":"Improve the guide"})).await;
    let page = list_page(server, alice, &path, &[]).await;
    assert_eq!(page["head"]["total"], 9);
    let mut alice_request_id = None;
    for item in page["items"].as_array().unwrap() {
        if item["requested_by"] == "alice" && alice_request_id.is_none() {
            alice_request_id = item["id"].as_str().map(str::to_owned);
        }
        assert_eq!(
            item["agent_open_count"],
            if item["requested_by"] == "alice" {
                json!(6)
            } else {
                Value::Null
            }
        );
        assert_eq!(item["blocking"], false);
    }
    let agent_read = list_page(
        server,
        &alice_agent,
        &format!("{path}/{}", alice_request_id.unwrap()),
        &[],
    )
    .await;
    assert_eq!(agent_read.get("agent_open_count"), Some(&Value::Null));
    (alice_agent, bob_agent)
}

async fn assert_waiting_page(
    server: &Server,
    alice: &Value,
    (alice_agent, bob_agent): (&Value, &Value),
    team: &Value,
) -> String {
    let path = namespace_path("/requests");
    let batch = request(
        server,
        bob_agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":[json!({"action":"create","path":"Batch-one","summary":"Summary","content":"Content","rationale":"Improve the guide"}),json!({"action":"create","path":"Batch-two","summary":"Summary","content":"Content","rationale":"Improve the guide"})]}),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(batch["requests"].as_array().unwrap().len(), 1);
    let human_bob = login(server, "bob").await;
    submit(server, &human_bob, creation("Human-bob")).await;
    let other = create_space(server, alice, "Other").await;
    join_agent_in_space(server, alice, alice_agent, "other", "Harbor").await;
    body(
        request(
            server,
            alice_agent,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("other")),
            json!({"proposals":[json!({"action":"create","path":"Other-request","summary":"Summary","content":"Content","rationale":"Improve the guide"})]}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let page = list_page(server, alice, &path, &[("space", "team"), ("limit", "1")]).await;
    assert_eq!(page["head"]["total"], 11);
    assert_eq!(page["head"]["blocking"], 0);
    assert_eq!(
        page["head"]["by_verb"],
        json!({"answer":0,"approve":0,"review":11,"decide":0})
    );
    assert_eq!(page["counts"][team["id"].as_str().unwrap()], 11);
    assert_eq!(page["counts"][other["id"].as_str().unwrap()], 1);
    assert_eq!(page["items"][0]["space"]["slug"], "team");
    let cursor = page["next_cursor"].as_str().unwrap();
    let next = list_page(
        server,
        alice,
        &path,
        &[("space", "team"), ("cursor", cursor)],
    )
    .await;
    for field in ["head", "counts", "also_decide_count"] {
        assert_eq!(page[field], next[field]);
    }
    for field in ["also_decide", "resolved"] {
        assert!(next.get(field).is_none());
    }
    assert_ne!(page["items"][0]["id"], next["items"][0]["id"]);
    assert_namespace_list(server, alice, &human_bob, &page["counts"]).await;
    cursor.to_owned()
}

async fn assert_namespace_list(server: &Server, alice: &Value, bob: &Value, counts: &Value) {
    let team_ns = list_page(server, alice, "/v1/namespaces/team", &[]).await;
    let first = list_page(server, alice, "/v1/namespaces", &[("limit", "1")]).await;
    let alice_items = first["items"].as_array().unwrap();
    assert_eq!(alice_items.len(), 1);
    assert_namespace_row(&alice_items[0], "alice", "alice", ("personal", None), 0);
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = list_page(
        server,
        alice,
        "/v1/namespaces",
        &[("limit", "1"), ("cursor", cursor)],
    )
    .await;
    assert_eq!(second["next_cursor"], Value::Null);
    let second_items = second["items"].as_array().unwrap();
    assert_eq!(second_items.len(), 1);
    assert_eq!(second_items[0]["id"], team_ns["id"]);
    let total: u64 = counts
        .as_object()
        .unwrap()
        .values()
        .map(|count| count.as_u64().unwrap())
        .sum();
    assert_eq!(total, 12);
    assert_namespace_row(
        &second_items[0],
        "team",
        "Team",
        ("org", Some("member")),
        total,
    );
    let bob_page = list_page(server, bob, "/v1/namespaces", &[]).await;
    assert_eq!(bob_page["next_cursor"], Value::Null);
    let bob_items = bob_page["items"].as_array().unwrap();
    assert_eq!(bob_items.len(), 2, "{bob_page}");
    assert_namespace_row(&bob_items[0], "bob", "bob", ("personal", None), 0);
    assert_eq!(bob_items[1]["id"], team_ns["id"]);
    assert_namespace_row(&bob_items[1], "team", "Team", ("org", Some("member")), 0);
}

fn assert_namespace_row(
    item: &Value,
    slug: &str,
    name: &str,
    (kind, role): (&str, Option<&str>),
    waiting: u64,
) {
    assert!(Uuid::parse_str(item["id"].as_str().unwrap()).is_ok());
    assert_eq!(item["slug"], slug);
    assert_eq!(item["name"], name);
    assert_eq!(item["kind"], kind);
    assert_eq!(item["role"], role.map_or(Value::Null, Value::from));
    assert!(DateTime::parse_from_rfc3339(item["joined_at"].as_str().unwrap()).is_ok());
    assert_eq!(item["waiting"], waiting);
}

async fn assert_also_decide(server: &Server, bob: &Value, bob_agent: &Value) {
    let path = namespace_path("/requests");
    let bob_page = list_page(server, bob, &path, &[]).await;
    assert_eq!(bob_page["head"]["total"], 0);
    assert_eq!(bob_page["also_decide_count"], 6);
    let agent = list_page(server, bob_agent, &path, &[]).await;
    assert_eq!(agent["items"], json!([]));
    assert!(
        agent["text"]
            .as_str()
            .unwrap()
            .contains("6 requests you can also decide.")
    );
    assert!(bob_page["counts"].as_object().unwrap().is_empty());
    assert!(
        bob_page["also_decide"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["requested_by"] == "alice")
    );
    let all = list_page(
        server,
        bob,
        &path,
        &[("view", "also_decide"), ("limit", "1")],
    )
    .await;
    assert_eq!(all["items"].as_array().unwrap().len(), 1);
    assert!(all.get("head").is_none());
    let next_also = list_page(
        server,
        bob,
        &path,
        &[
            ("view", "also_decide"),
            ("limit", "1"),
            ("cursor", all["next_cursor"].as_str().unwrap()),
        ],
    )
    .await;
    assert_eq!(next_also["items"].as_array().unwrap().len(), 1);
    assert_ne!(next_also["items"][0]["id"], all["items"][0]["id"]);
    assert!(next_also.get("head").is_none());
}

async fn assert_request_decisions(server: &Server, alice: &Value, bob: &Value, request1: &Value) {
    let path = namespace_path("/requests");
    let id = request1["id"].as_str().unwrap();
    let own = submit(server, bob, creation("Bob-own")).await;
    assert_eq!(
        own["proposals"][0]["decisions"],
        json!([{ "operation":"decline", "label":"Decline", "required_parts":[], "bound":{"proposal":own["proposals"][0]["id"],"hash":own["proposals"][0]["hash"]}, "requires_step_up":false, "channel_limit":"ordinary" }])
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
