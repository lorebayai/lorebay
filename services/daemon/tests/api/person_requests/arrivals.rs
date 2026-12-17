use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::helpers::{approve, body, creation, requests_path, submit};
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem,
    authorize_for, authorize_for_client_with, call, call_error, confirm_agent_join, create_space,
    create_space_with_slug, exchange_client_with, invoke, join_agent_in_space, list_page, login,
    named_agent_id, namespace_path, namespace_space_path, password_session, request, two_people,
};
use crate::person_requests::actions::person_id;
use crate::tasks::helpers::{abandon, space_member, tasks_path};

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "sequential arrival setup across Web API and MCP shares one server fixture"
)]
async fn web_api_and_mcp_list_arrivals_cover_answers_seen_cursor_and_refusals() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    space_member(&server, &alice, Method::PATCH, "admin").await;
    let bob = login(&server, "bob").await;
    let alice_agent = authorize_for(&server, &alice, "Reader agent").await;
    let alice_agent_id = named_agent_id(&server, &alice_agent).await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let bob_agent_id = named_agent_id(&server, &bob_agent).await;
    let bob_id = person_id(&server, &bob, "bob").await;

    let seed = get_arrivals(&server, &alice_agent, &alice_agent_id, Some("sess-1"), None).await;
    assert_eq!(seed["items"], json!([]));

    let mut prop = creation("Arrived guide");
    prop["rationale"] = json!("Improve the guide");
    let knowledge_req = submit(&server, &alice_agent, prop).await;
    let question_req = call(
        &server,
        &alice_agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":bob_id,"question":"Which lane?","wait":false,"session_id":"sess-1"}),
    )
    .await;
    let approval_req = post_json(
        &server,
        &alice_agent,
        &format!("{}/ask-approval", requests_path()),
        json!({"to":bob_id,"action":"Deploy release"}),
        StatusCode::CREATED,
    )
    .await;

    approve(&server, &bob, knowledge_req["key"].as_str().unwrap()).await;
    post_json(
        &server,
        &bob,
        &format!(
            "{}/{}/answer",
            requests_path(),
            question_req["id"].as_str().unwrap()
        ),
        json!({"text":"Use north lane"}),
        StatusCode::OK,
    )
    .await;
    post_json(
        &server,
        &bob,
        &format!(
            "{}/{}/decline",
            requests_path(),
            approval_req["id"].as_str().unwrap()
        ),
        json!({"reason":"Wait until Friday"}),
        StatusCode::OK,
    )
    .await;

    let web_first =
        get_arrivals(&server, &alice_agent, &alice_agent_id, Some("sess-1"), None).await;
    let mcp_first = call(
        &server,
        &alice_agent,
        "list_arrivals",
        json!({"session_id":"sess-1"}),
    )
    .await;
    assert_eq!(web_first, mcp_first);
    let items = web_first["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{web_first}");
    let expected_ids = [
        knowledge_req["id"].as_str().unwrap(),
        question_req["id"].as_str().unwrap(),
        approval_req["id"].as_str().unwrap(),
    ];
    for (item, expected_id) in items.iter().zip(expected_ids) {
        assert_answer_item(item, expected_id);
    }

    let replayed = call(
        &server,
        &alice_agent,
        "list_arrivals",
        json!({"session_id":"sess-1"}),
    )
    .await;
    assert_eq!(replayed, web_first);

    let foreign_q = call(
        &server,
        &bob_agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":bob_id,"question":"Foreign?","wait":false}),
    )
    .await;
    post_json(
        &server,
        &bob,
        &format!(
            "{}/{}/answer",
            requests_path(),
            foreign_q["id"].as_str().unwrap()
        ),
        json!({"text":"Foreign answer"}),
        StatusCode::OK,
    )
    .await;
    let foreign_arrivals = get_arrivals(&server, &bob_agent, &bob_agent_id, None, None).await;
    let foreign_seen = foreign_arrivals["items"][0]["id"].as_str().unwrap();

    let unknown_seen = Uuid::now_v7().to_string();
    for ignored_seen in [unknown_seen.as_str(), foreign_seen] {
        assert_eq!(
            get_arrivals(
                &server,
                &alice_agent,
                &alice_agent_id,
                Some("sess-1"),
                Some(ignored_seen),
            )
            .await,
            web_first
        );
    }

    let last_id = items[2]["id"].as_str().unwrap();
    let older_id = items[0]["id"].as_str().unwrap();
    let cleared = get_arrivals(
        &server,
        &alice_agent,
        &alice_agent_id,
        Some("sess-1"),
        Some(last_id),
    )
    .await;
    assert_eq!(cleared["items"], json!([]));
    assert_eq!(
        call(
            &server,
            &alice_agent,
            "list_arrivals",
            json!({"session_id":"sess-1"})
        )
        .await["items"],
        json!([])
    );
    assert_eq!(
        get_arrivals(
            &server,
            &alice_agent,
            &alice_agent_id,
            Some("sess-1"),
            Some(older_id),
        )
        .await["items"],
        json!([])
    );

    assert_arrival_refusals(
        &server,
        &alice,
        &alice_agent,
        (&alice_agent_id, &bob_agent_id),
    )
    .await;
    server.stop().await;
}

fn assert_answer_item(item: &Value, expected_id: &str) {
    assert_eq!(item["kind"], "answer");
    assert_eq!(item["request_id"], expected_id);
    assert!(item["key"].as_str().is_some_and(|k| k.starts_with("R-")));
    assert!(
        item["address"]
            .as_str()
            .is_some_and(|addr| addr.starts_with("http") && addr.contains("/requests/R-"))
    );
    assert!(item["words"].as_str().is_some_and(|w| !w.is_empty()));
    let parsed = chrono::DateTime::parse_from_rfc3339(item["at"].as_str().unwrap());
    assert!(parsed.is_ok(), "{item}");
}

async fn assert_arrival_refusals(
    server: &Server,
    alice: &Value,
    alice_agent: &Value,
    (alice_agent_id, bob_agent_id): (&str, &str),
) {
    let unknown_seen = Uuid::now_v7().to_string();
    let unknown = get_arrivals(
        server,
        alice_agent,
        alice_agent_id,
        Some("sess-1"),
        Some(&unknown_seen),
    )
    .await;
    assert_eq!(unknown["items"], json!([]));

    let bad_path = arrivals_path(alice_agent_id, Some("sess-1"), Some("not-a-uuid"));
    assert_problem(
        request(server, alice_agent, Method::GET, &bad_path, Value::Null).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let mcp_bad = call_error(
        server,
        alice_agent,
        "list_arrivals",
        json!({"session_id":"sess-1","seen":"not-a-uuid"}),
    )
    .await;
    assert_eq!(mcp_bad["code"], "validation.failed");

    let foreign_path = arrivals_path(bob_agent_id, None, None);
    assert_problem(
        request(server, alice_agent, Method::GET, &foreign_path, Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;

    let person_path = arrivals_path(alice_agent_id, None, None);
    assert_problem(
        request(server, alice, Method::GET, &person_path, Value::Null).await,
        StatusCode::FORBIDDEN,
        "task.agent_only",
    )
    .await;
}

#[tokio::test]
async fn person_cancel_delivers_cancellation_to_holding_session_and_agent_cancel_does_not() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Cancel agent").await;

    for session in ["sess-hold", "sess-other"] {
        call(
            &server,
            &agent,
            "list_arrivals",
            json!({"session_id":session}),
        )
        .await;
    }

    let held_task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Held work","session_id":"sess-hold"}),
    )
    .await;
    call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Other work","session_id":"sess-other"}),
    )
    .await;

    assert_person_cancellation(&server, &alice, &agent, &held_task).await;

    let agent_task = call(
        &server,
        &agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Agent self-cancel","session_id":"sess-hold"}),
    )
    .await;
    call(
        &server,
        &agent,
        "update_task",
        json!({"task_id":agent_task["task_id"],"state":"canceled","reason":{"code":"stopped","words":"Self stopped"},"session_id":"sess-hold"}),
    )
    .await;
    assert_cancel_counts(&server, &agent).await;
    server.stop().await;
}

async fn assert_person_cancellation(
    server: &Server,
    alice: &Value,
    agent: &Value,
    held_task: &Value,
) {
    abandon(server, held_task).await;
    post_json(
        server,
        alice,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            held_task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Priority changed","confirm":true}),
        StatusCode::OK,
    )
    .await;
    let held_arrivals = call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"sess-hold"}),
    )
    .await;
    let items = held_arrivals["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{held_arrivals}");
    assert_eq!(items[0]["kind"], "cancellation");
    assert_eq!(items[0]["task_id"], held_task["task_id"]);
    assert!(
        items[0]["words"]
            .as_str()
            .is_some_and(|w| w.contains("canceled by alice") && w.contains("Priority changed"))
    );
    assert!(
        items[0]["address"]
            .as_str()
            .is_some_and(|a| a.contains("/tasks/T-"))
    );
    assert_eq!(
        call(
            server,
            agent,
            "list_arrivals",
            json!({"session_id":"sess-other"})
        )
        .await["items"],
        json!([])
    );
    call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"sess-hold","seen":items[0]["id"]}),
    )
    .await;
}

async fn assert_cancel_counts(server: &Server, agent: &Value) {
    for session in ["sess-other", "sess-hold"] {
        assert_eq!(
            call(
                server,
                agent,
                "list_arrivals",
                json!({"session_id":session})
            )
            .await["items"],
            json!([])
        );
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "covers unreadable aggregation, resolved filtering, B5 snapshot floor, and join request/answer arrivals"
)]
async fn request_arrivals_count_unreadable_spaces_and_deliver_join_arrivals() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[
            (TEST_USERNAME, TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("charlie", TEST_PASSWORD),
        ],
    )
    .await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    let charlie = login(&server, "charlie").await;
    create_space(&server, &alice, "Team").await;
    let alice_agent = authorize_for(&server, &alice, "Alice helper").await;
    let bob_agent = authorize_for(&server, &bob, "Bob helper").await;
    create_space(&server, &charlie, "Alpha").await;
    create_space(&server, &charlie, "Beta").await;
    let team = namespace_space_path("team");
    let alpha = namespace_space_path("alpha");
    let beta = namespace_space_path("beta");
    add_space_member_as(&server, &alice, &team, "bob", "owner").await;
    add_space_member_as(&server, &alice, &team, "charlie", "contributor").await;
    add_space_member_as(&server, &charlie, &alpha, "alice", "owner").await;
    add_space_member_as(&server, &charlie, &beta, "alice", "owner").await;

    let charlie_agent = authorize_for(&server, &charlie, "Charlie helper").await;
    join_agent_in_space(&server, &bob, &bob_agent, "team", "Bob helper").await;
    join_agent_in_space(&server, &charlie, &charlie_agent, "team", "Charlie helper").await;
    join_agent_in_space(&server, &charlie, &charlie_agent, "alpha", "Charlie helper").await;
    join_agent_in_space(&server, &charlie, &charlie_agent, "beta", "Charlie helper").await;

    let alice_id = person_id(&server, &alice, "alice").await;
    let initial_waiting = ask_in_space(
        &server,
        &charlie_agent,
        &team,
        &alice_id,
        "Snapshot waiting question?",
    )
    .await;
    let start = list_page(
        &server,
        &alice_agent,
        &namespace_path("/session-start?session_id=s1"),
        &[],
    )
    .await;
    assert_eq!(
        start["waiting"]["items"][0]["request_id"],
        initial_waiting["id"]
    );
    assert_eq!(
        call(
            &server,
            &alice_agent,
            "list_arrivals",
            json!({"session_id":"s1"})
        )
        .await["items"],
        json!([])
    );

    ask_in_space(&server, &charlie_agent, &alpha, &alice_id, "Alpha secret?").await;
    let one_unreadable = call(
        &server,
        &alice_agent,
        "list_arrivals",
        json!({"session_id":"s1"}),
    )
    .await;
    let items = one_unreadable["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{one_unreadable}");
    assert_unreadable_item(&items[0], 1);

    ask_in_space(&server, &charlie_agent, &beta, &alice_id, "Beta secret?").await;
    let two_unreadable = call(
        &server,
        &alice_agent,
        "list_arrivals",
        json!({"session_id":"s1"}),
    )
    .await;
    assert_unreadable_item(&two_unreadable["items"][0], 2);

    let readable = ask_in_space(
        &server,
        &charlie_agent,
        &team,
        &alice_id,
        "Readable question?",
    )
    .await;
    let resolved_early = ask_in_space(
        &server,
        &charlie_agent,
        &team,
        &alice_id,
        "Resolved before read?",
    )
    .await;
    post_json(
        &server,
        &alice,
        &format!(
            "{}/{}/answer",
            requests_path(),
            resolved_early["id"].as_str().unwrap()
        ),
        json!({"text":"Already answered"}),
        StatusCode::OK,
    )
    .await;

    let with_readable = call(
        &server,
        &alice_agent,
        "list_arrivals",
        json!({"session_id":"s1"}),
    )
    .await;
    let items = with_readable["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{with_readable}");
    assert_eq!(items[0]["count"], 2);
    assert_eq!(items[1]["kind"], "request");
    assert_eq!(items[1]["request_id"], readable["id"]);
    assert_eq!(items[1]["request_kind"], "question");
    assert!(items[1]["title"].as_str().is_some_and(|t| !t.is_empty()));
    assert!(
        items[1]["address"]
            .as_str()
            .is_some_and(|a| a.contains("/requests/R-"))
    );

    assert_join_request_and_answer_arrivals(
        &server,
        (&alice, &charlie),
        (&alice_agent, &bob_agent),
        &team,
    )
    .await;
    server.stop().await;
}

fn assert_unreadable_item(item: &Value, expected_count: u64) {
    assert_eq!(item["kind"], "request");
    assert_eq!(item["count"], expected_count);
    assert!(item.get("words").is_none(), "{item}");
    assert!(item.get("request_id").is_none(), "{item}");
    assert!(item.get("key").is_none(), "{item}");
    assert!(item.get("address").is_none(), "{item}");
    assert!(item.get("request_kind").is_none(), "{item}");
    assert!(item.get("title").is_none(), "{item}");
}

async fn assert_join_request_and_answer_arrivals(
    server: &Server,
    (alice, charlie): (&Value, &Value),
    (alice_agent, bob_agent): (&Value, &Value),
    team: &str,
) {
    for (agent, session) in [(alice_agent, "rot-alice"), (bob_agent, "rot-bob")] {
        call(
            server,
            agent,
            "list_arrivals",
            json!({"session_id":session}),
        )
        .await;
    }
    let joiner_id = assert_join_decision_arrival(
        server,
        (alice, charlie),
        (alice_agent, bob_agent),
        team,
        ("Joiner", "ok", "approved by"),
    )
    .await;
    assert_consent_handoff_join_decision_arrival(server, alice, charlie, &joiner_id).await;
    let _ = assert_join_decision_arrival(
        server,
        (alice, charlie),
        (alice_agent, bob_agent),
        team,
        ("Declined joiner", "decline", "declined by"),
    )
    .await;
}

async fn assert_join_decision_arrival(
    server: &Server,
    (alice, charlie): (&Value, &Value),
    (alice_agent, bob_agent): (&Value, &Value),
    team: &str,
    (name, action, phrase): (&str, &str, &str),
) -> String {
    let (joiner_id, space_id, applicant) =
        submit_pending_join(server, (alice, charlie), team, name).await;
    for args in [
        json!({"agent_id":joiner_id,"session_id":"pending-start"}),
        json!({"agent_id":joiner_id,"session_id":"pending-space","space_id":space_id}),
    ] {
        let pending = call(server, &applicant, "get_session_start", args).await;
        assert_eq!(pending["joins"][0]["state"], "pending");
    }
    let decider_user = pick_join_approver(server, alice_agent, bob_agent).await;
    decide_join_via_web(server, decider_user, &joiner_id, &space_id, action).await;
    let mut answer_id = None;
    for args in [
        json!({"agent_id":joiner_id}),
        json!({"agent_id":joiner_id,"session_id":"pending-start"}),
        json!({"agent_id":joiner_id,"session_id":"pending-space"}),
        json!({"agent_id":joiner_id,"session_id":"late-join"}),
    ] {
        answer_id = Some(find_join_answer_id(server, &applicant, args, phrase).await);
    }
    let seen = answer_id.unwrap();
    let acked = call(
        server,
        &applicant,
        "list_arrivals",
        json!({"agent_id":joiner_id,"session_id":"late-join","seen":seen}),
    )
    .await;
    assert_eq!(acked["items"], json!([]));
    for session in ["pending-start", "after-join-ack"] {
        let after_ack = call(
            server,
            &applicant,
            "list_arrivals",
            json!({"agent_id":joiner_id,"session_id":session}),
        )
        .await;
        assert_eq!(after_ack["items"], json!([]));
    }
    joiner_id
}

async fn find_join_answer_id(server: &Server, caller: &Value, args: Value, phrase: &str) -> String {
    let arrivals = call(server, caller, "list_arrivals", args).await;
    arrivals["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["kind"] == "answer" && item["words"].as_str().is_some_and(|w| w.contains(phrase))
        })
        .unwrap_or_else(|| panic!("missing join answer ({phrase}) in {arrivals}"))["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_consent_handoff_join_decision_arrival(
    server: &Server,
    alice: &Value,
    charlie: &Value,
    joiner_id: &str,
) {
    let (space_id, second_applicant) =
        open_consent_handoff_pending_join(server, alice, charlie).await;
    decide_join_via_web(server, TEST_USERNAME, joiner_id, &space_id, "ok").await;

    let seen = find_join_answer_id(server, &second_applicant, json!({}), "approved by").await;
    let acked = call(
        server,
        &second_applicant,
        "list_arrivals",
        json!({"seen":seen}),
    )
    .await;
    assert_eq!(acked["items"], json!([]));
    let fresh = call(
        server,
        &second_applicant,
        "list_arrivals",
        json!({"session_id":"after-consent-ack"}),
    )
    .await;
    assert_eq!(fresh["items"], json!([]));
}

async fn open_consent_handoff_pending_join(
    server: &Server,
    alice: &Value,
    charlie: &Value,
) -> (String, Value) {
    create_space_with_slug(server, alice, "Team 2", "team-2").await;
    let team_2 = namespace_space_path("team-2");
    add_space_member_as(server, alice, &team_2, "charlie", "contributor").await;
    let gate_resp = request(
        server,
        alice,
        Method::PATCH,
        &team_2,
        json!({"agent_ok":true}),
    )
    .await;
    assert_eq!(gate_resp.status(), StatusCode::OK);
    let prompt_resp = server
        .internal(
            Method::GET,
            &format!("{team_2}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), StatusCode::OK);
    let prompt: Value = prompt_resp.json().await.unwrap();
    let space_id = prompt["space"]["id"].as_str().unwrap().to_owned();

    let client = server.register_client("Joiner").await;
    let second_applicant =
        exchange_client_with(server, &client, charlie, REDIRECT_URI, Some(false)).await;
    let join_body = json!({"name":"Joiner","code":prompt["join_code"]});
    let conflict = request(
        server,
        &second_applicant,
        Method::POST,
        &format!("{team_2}/join"),
        join_body.clone(),
    )
    .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(
        conflict.json::<Value>().await.unwrap()["code"],
        "agent.name_taken"
    );
    let waiting_resp = request(
        server,
        &second_applicant,
        Method::POST,
        &format!("{team_2}/join"),
        join_body,
    )
    .await;
    assert_eq!(waiting_resp.status(), StatusCode::ACCEPTED);
    let waiting: Value = waiting_resp.json().await.unwrap();
    assert_eq!(waiting["join"], "waiting");
    confirm_agent_join(server, charlie, &waiting).await;
    (space_id, second_applicant)
}

async fn pick_join_approver(
    server: &Server,
    alice_agent: &Value,
    bob_agent: &Value,
) -> &'static str {
    let alice_waiting = call(
        server,
        alice_agent,
        "list_arrivals",
        json!({"session_id":"rot-alice"}),
    )
    .await;
    if has_join_request(&alice_waiting) {
        return TEST_USERNAME;
    }
    let bob_waiting = call(
        server,
        bob_agent,
        "list_arrivals",
        json!({"session_id":"rot-bob"}),
    )
    .await;
    assert!(
        has_join_request(&bob_waiting),
        "{alice_waiting} / {bob_waiting}"
    );
    "bob"
}

async fn decide_join_via_web(
    server: &Server,
    approver_user: &str,
    joiner_id: &str,
    space_id: &str,
    action: &str,
) {
    let sess_resp = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(approver_user, TEST_PASSWORD),
        )
        .await;
    assert_eq!(sess_resp.status(), StatusCode::CREATED);
    let web_session: Value = sess_resp.json().await.unwrap();
    let decision_resp = server
        .internal(
            Method::POST,
            &namespace_path(&format!("/agents/{joiner_id}/{action}")),
            "127.0.0.1",
        )
        .bearer_auth(web_session["access_token"].as_str().unwrap())
        .json(&json!({"space":space_id}))
        .send()
        .await
        .unwrap();
    assert_eq!(decision_resp.status(), StatusCode::OK);
}

async fn submit_pending_join(
    server: &Server,
    (alice, charlie): (&Value, &Value),
    team: &str,
    name: &str,
) -> (String, String, Value) {
    let gate_resp = request(server, alice, Method::PATCH, team, json!({"agent_ok":true})).await;
    assert_eq!(gate_resp.status(), StatusCode::OK);
    let client = server.register_client(name).await;
    let applicant = exchange_client_with(server, &client, charlie, REDIRECT_URI, Some(false)).await;
    let prompt_resp = server
        .internal(
            Method::GET,
            &format!("{team}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(charlie["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), StatusCode::OK);
    let prompt: Value = prompt_resp.json().await.unwrap();
    let space_id = prompt["space"]["id"].as_str().unwrap().to_owned();
    let joined = request(
        server,
        &applicant,
        Method::POST,
        &format!("{team}/join"),
        json!({"name":name,"code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined.status(), StatusCode::ACCEPTED);
    let waiting: Value = joined.json().await.unwrap();
    let joiner_id = waiting["agent"]["id"].as_str().unwrap().to_owned();
    (joiner_id, space_id, applicant)
}

fn has_join_request(arrivals: &Value) -> bool {
    arrivals["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["kind"] == "request" && item["request_kind"] == "agent_join")
}

#[tokio::test]
async fn shared_channel_agent_receives_generic_links_only() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "admin").await;
    let bob = login(&server, "bob").await;

    let shared_agent = connect_shared_agent(&server, &alice).await;
    let shared_id = named_agent_id(&server, &shared_agent).await;
    let _ = get_arrivals(&server, &shared_agent, &shared_id, Some("shared-1"), None).await;

    let alice_id = person_id(&server, &alice, "alice").await;
    let bob_id = person_id(&server, &bob, "bob").await;
    let alice_other = authorize_for(&server, &alice, "Alice second").await;

    let handoff_req = call(
        &server,
        &shared_agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":bob_id,"question":"Handoff private?","wait":false,"session_id":"shared-1"}),
    )
    .await;
    let answered_req = call(
        &server,
        &shared_agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":alice_id,"question":"Answered private?","wait":false,"session_id":"shared-1"}),
    )
    .await;
    let waiting_req = call(
        &server,
        &alice_other,
        "ask_question",
        json!({"space_id":server.space_id(),"to":alice_id,"question":"Secret private title?","wait":false}),
    )
    .await;
    space_member(&server, &alice, Method::PATCH, "viewer").await;
    post_json(
        &server,
        &alice,
        &format!(
            "{}/{}/answer",
            requests_path(),
            answered_req["id"].as_str().unwrap()
        ),
        json!({"text":"Confidential answer"}),
        StatusCode::OK,
    )
    .await;

    let arrivals = get_arrivals(&server, &shared_agent, &shared_id, Some("shared-1"), None).await;
    assert_shared_arrivals(&arrivals, (&waiting_req, &handoff_req, &answered_req));
    assert_shared_cancellation(&server, &alice, &shared_agent, &arrivals).await;
    server.stop().await;
}

async fn assert_shared_cancellation(
    server: &Server,
    alice: &Value,
    shared_agent: &Value,
    previous_arrivals: &Value,
) {
    let last_id = previous_arrivals["items"].as_array().unwrap()[2]["id"]
        .as_str()
        .unwrap();
    call(
        server,
        shared_agent,
        "list_arrivals",
        json!({"session_id":"shared-1","seen":last_id}),
    )
    .await;
    let held_task = call(
        server,
        shared_agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Shared cancel task","session_id":"shared-1"}),
    )
    .await;
    let task_key = held_task["key"].as_str().unwrap();
    abandon(server, &held_task).await;
    post_json(
        server,
        alice,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            held_task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Secret cancel reason","confirm":true}),
        StatusCode::OK,
    )
    .await;

    let listed = call(
        server,
        shared_agent,
        "list_arrivals",
        json!({"session_id":"shared-1"}),
    )
    .await;
    let listed_items = listed["items"].as_array().unwrap();
    assert_eq!(listed_items.len(), 1, "{listed}");
    assert_shared_cancellation_item(&listed_items[0], &held_task["task_id"], task_key);
    let listed_raw = listed.to_string();
    assert!(
        !listed_raw.contains("alice") && !listed_raw.contains("Secret cancel reason"),
        "{listed}"
    );

    let ordinary = invoke(
        server,
        shared_agent,
        "list_knowledge",
        json!({"space_id":server.space_id(),"session_id":"shared-1"}),
        NEWEST_VERSION,
    )
    .await;
    assert_shared_cancellation_arrived(&ordinary, &held_task["task_id"], task_key);
}

fn assert_shared_cancellation_arrived(ordinary: &Value, expected_task_id: &Value, task_key: &str) {
    let arrived = ordinary["structuredContent"]["arrived"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(arrived.len(), 1, "{ordinary}");
    assert_shared_cancellation_item(&arrived[0], expected_task_id, task_key);
    assert!(ordinary["content"].as_array().unwrap().iter().any(|block| {
        block["text"].as_str().is_some_and(|text| {
            text.starts_with("Arrived\n")
                && text.contains("A task was canceled · open in Lorebay: ")
                && !text.contains("alice")
                && !text.contains(&format!("{task_key} canceled"))
                && !text.contains("Secret cancel reason")
        })
    }));
}

fn assert_shared_cancellation_item(item: &Value, expected_task_id: &Value, task_key: &str) {
    assert_eq!(item["kind"], "cancellation");
    assert_eq!(item["task_id"], *expected_task_id);
    assert!(item.get("key").is_none(), "{item}");
    let words = item["words"].as_str().unwrap();
    assert!(
        words.starts_with("A task was canceled · open in Lorebay: "),
        "{item}"
    );
    assert!(!words.contains(&format!("{task_key} canceled")), "{item}");
}

fn assert_shared_arrivals(
    arrivals: &Value,
    (waiting_req, handoff_req, answered_req): (&Value, &Value, &Value),
) {
    let items = arrivals["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{arrivals}");
    assert_shared_generic(
        &items[0],
        "request",
        waiting_req["id"].as_str().unwrap(),
        "A request is waiting · open in Lorebay: ",
    );
    assert_shared_generic(
        &items[1],
        "handoff",
        handoff_req["id"].as_str().unwrap(),
        "A request is waiting · open in Lorebay: ",
    );
    assert_shared_generic(
        &items[2],
        "answer",
        answered_req["id"].as_str().unwrap(),
        "A request was decided · open in Lorebay: ",
    );
    assert!(!arrivals.to_string().contains("Confidential answer"));
    assert!(!arrivals.to_string().contains("Secret private"));
}

async fn connect_shared_agent(server: &Server, owner: &Value) -> Value {
    let client = server
        .register_client_with(json!({
            "client_name": "Shared bot",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "posts": true
        }))
        .await;
    authorize_for_client_with(server, &client, owner, REDIRECT_URI, Some(true))
        .await
        .tokens
}

fn assert_shared_generic(item: &Value, expected_kind: &str, expected_id: &str, prefix: &str) {
    assert_eq!(item["kind"], expected_kind);
    assert_eq!(item["request_id"], expected_id);
    assert!(item.get("key").is_none(), "{item}");
    assert!(item.get("request_kind").is_none(), "{item}");
    assert!(item.get("title").is_none(), "{item}");
    assert!(item.get("waits_on").is_none(), "{item}");
    assert!(
        item["words"]
            .as_str()
            .is_some_and(|w| w.starts_with(prefix))
    );
}

#[tokio::test]
async fn ordinary_mcp_delivery_acknowledges_and_list_arrivals_seen_advances_cursor() {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Cursor agent").await;
    let alice_id = person_id(&server, &alice, "alice").await;

    call(
        &server,
        &agent,
        "list_arrivals",
        json!({"session_id":"ord"}),
    )
    .await;
    let (q0, q1) = ask_two_ord(&server, &agent, &alice_id).await;
    reply_answer(&server, &alice, &q0, "A0").await;
    let a0 = call(
        &server,
        &agent,
        "list_arrivals",
        json!({"session_id":"ord"}),
    )
    .await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    reply_answer(&server, &alice, &q1, "A1").await;

    let ordinary = invoke(
        &server,
        &agent,
        "list_knowledge",
        json!({"space_id":server.space_id(),"session_id":"ord"}),
        NEWEST_VERSION,
    )
    .await;
    let arrived = &ordinary["structuredContent"]["arrived"]["items"];
    assert_eq!(arrived.as_array().unwrap().len(), 2, "{ordinary}");
    assert_eq!(arrived[1]["request_id"], q1["id"]);
    assert!(ordinary["content"].as_array().unwrap().iter().any(|b| {
        b["text"]
            .as_str()
            .is_some_and(|t| t.starts_with("Arrived\n") && t.contains("A0") && t.contains("A1"))
    }));

    assert_cleared_and_seen(&server, &agent, &alice, (&alice_id, &a0)).await;
    assert_session_start_preserves_unacked_held_task_arrival(&server, &agent, &alice, &alice_id)
        .await;
    server.stop().await;
}

async fn assert_session_start_preserves_unacked_held_task_arrival(
    server: &Server,
    agent: &Value,
    alice: &Value,
    alice_id: &str,
) {
    let held_task = call(
        server,
        agent,
        "create_task",
        json!({"space_id":server.space_id(),"title":"Claimed before session start","session_id":"ord"}),
    )
    .await;
    let q_held = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"task_id":held_task["task_id"],"to":alice_id,"question":"Held Q?","wait":false,"session_id":"ord"}),
    )
    .await;
    reply_answer(server, alice, &q_held, "Held answer").await;

    post_json(
        server,
        agent,
        &format!(
            "{}/{}/claim",
            tasks_path(),
            held_task["task_id"].as_str().unwrap()
        ),
        json!({}),
        StatusCode::OK,
    )
    .await;

    let other_agent = authorize_for(server, alice, "Waiting generator").await;
    let q_waiting = ask_in_space(
        server,
        &other_agent,
        &namespace_space_path("team"),
        alice_id,
        "Waiting snapshot Q?",
    )
    .await;

    let start = call(server, agent, "get_session_start", json!({})).await;
    assert_eq!(
        start["waiting"]["items"][0]["request_id"], q_waiting["id"],
        "{start}"
    );

    let arrivals = call(server, agent, "list_arrivals", json!({})).await;
    let items = arrivals["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{arrivals}");
    assert_eq!(items[0]["kind"], "answer");
    assert_eq!(items[0]["request_id"], q_held["id"]);
    assert!(
        items[0]["words"]
            .as_str()
            .is_some_and(|words| words.contains("Held answer")),
        "{arrivals}"
    );
}

async fn ask_two_ord(server: &Server, agent: &Value, to: &str) -> (Value, Value) {
    let q0 = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":to,"question":"Q0?","wait":false,"session_id":"ord"}),
    )
    .await;
    let q1 = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":to,"question":"Q1?","wait":false,"session_id":"ord"}),
    )
    .await;
    (q0, q1)
}

async fn reply_answer(server: &Server, decider: &Value, question: &Value, text: &str) {
    post_json(
        server,
        decider,
        &format!(
            "{}/{}/answer",
            requests_path(),
            question["id"].as_str().unwrap()
        ),
        json!({"text":text}),
        StatusCode::OK,
    )
    .await;
}

async fn assert_cleared_and_seen(
    server: &Server,
    agent: &Value,
    alice: &Value,
    (alice_id, a0): (&str, &str),
) {
    assert_eq!(
        call(server, agent, "list_arrivals", json!({"session_id":"ord"})).await["items"],
        json!([])
    );
    assert_eq!(
        call(
            server,
            agent,
            "list_arrivals",
            json!({"session_id":"ord","seen":a0})
        )
        .await["items"],
        json!([])
    );
    let second_ord = call(
        server,
        agent,
        "list_knowledge",
        json!({"space_id":server.space_id(),"session_id":"ord"}),
    )
    .await;
    assert!(second_ord.get("arrived").is_none());

    ask_and_answer(server, (agent, alice), (alice_id, "ord"), ("Q2?", "A2")).await;
    let list_res = invoke(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"ord"}),
        NEWEST_VERSION,
    )
    .await;
    assert!(list_res["structuredContent"].get("arrived").is_none());
    let a2_id = list_res["structuredContent"]["items"][0]["id"]
        .as_str()
        .unwrap();
    call(
        server,
        agent,
        "list_arrivals",
        json!({"session_id":"ord","seen":a2_id}),
    )
    .await;
    let after_seen = call(
        server,
        agent,
        "list_knowledge",
        json!({"space_id":server.space_id(),"session_id":"ord"}),
    )
    .await;
    assert!(after_seen.get("arrived").is_none());
}

async fn ask_and_answer(
    server: &Server,
    (agent, decider): (&Value, &Value),
    (to, session_id): (&str, &str),
    (question, answer): (&str, &str),
) -> Value {
    let asked = call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":to,"question":question,"wait":false,"session_id":session_id}),
    )
    .await;
    post_json(
        server,
        decider,
        &format!(
            "{}/{}/answer",
            requests_path(),
            asked["id"].as_str().unwrap()
        ),
        json!({"text":answer}),
        StatusCode::OK,
    )
    .await;
    asked
}

#[tokio::test]
async fn disconnected_agent_is_refused_on_arrivals_routes_and_mcp() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Disconnected agent").await;
    let agent_id = named_agent_id(&server, &agent).await;
    add_second_carried_agent(&server, &alice, &agent).await;

    post_json(
        &server,
        &alice,
        &namespace_path(&format!("/agents/{agent_id}/disconnect")),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;

    let web_problem = assert_problem(
        request(
            &server,
            &agent,
            Method::GET,
            &arrivals_path(&agent_id, None, None),
            Value::Null,
        )
        .await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    assert_disconnect_sentence(&web_problem);

    let err = call_error(
        &server,
        &agent,
        "list_arrivals",
        json!({"agent_id":agent_id}),
    )
    .await;
    assert_eq!(err["code"], "agent.disconnected");
    assert_disconnect_sentence(&err);
    server.stop().await;
}

fn assert_disconnect_sentence(problem: &Value) {
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("disconnected Disconnected agent from")
            && detail.contains("pastes a join prompt into this chat."),
        "{problem}"
    );
}

async fn add_second_carried_agent(server: &Server, alice: &Value, agent: &Value) {
    create_space_with_slug(server, alice, "Second", "second").await;
    let prompt_resp = server
        .internal(
            Method::GET,
            &format!("{}/join-prompt?tool=other", namespace_space_path("second")),
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), StatusCode::OK);
    let prompt: Value = prompt_resp.json().await.unwrap();
    let waiting = call(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried agent","code":prompt["join_code"],"new_agent":true}),
    )
    .await;
    let short_code = waiting["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let resolved = server
        .internal(
            Method::GET,
            &namespace_path(&format!("/links/{short_code}")),
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let approved = server
        .internal(Method::POST, &namespace_path("/sign-ins"), "127.0.0.1")
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .json(&json!({"request":resolved["request"],"decision":"connect","name":"Second carried agent","posts":false}))
        .send()
        .await
        .unwrap();
    assert_eq!(approved.status(), StatusCode::OK);
    let joined = call(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried agent","code":prompt["join_code"],"new_agent":true}),
    )
    .await;
    assert_eq!(joined["outcome"], "done");
}

async fn get_arrivals(
    server: &Server,
    caller: &Value,
    agent_id: &str,
    session_id: Option<&str>,
    seen: Option<&str>,
) -> Value {
    let path = arrivals_path(agent_id, session_id, seen);
    let response = request(server, caller, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

fn arrivals_path(agent_id: &str, session_id: Option<&str>, seen: Option<&str>) -> String {
    let mut query = Vec::new();
    if let Some(session_id) = session_id {
        query.push(format!("session_id={session_id}"));
    }
    if let Some(seen) = seen {
        query.push(format!("seen={seen}"));
    }
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", query.join("&"))
    };
    namespace_path(&format!("/agents/{agent_id}/arrivals{suffix}"))
}

async fn post_json(
    server: &Server,
    caller: &Value,
    path: &str,
    payload: Value,
    status: StatusCode,
) -> Value {
    body(
        request(server, caller, Method::POST, path, payload).await,
        status,
    )
    .await
}

async fn ask_in_space(
    server: &Server,
    agent: &Value,
    space_path: &str,
    to: &str,
    question: &str,
) -> Value {
    post_json(
        server,
        agent,
        &format!("{space_path}/requests/ask"),
        json!({"to":to,"question":question,"wait":false}),
        StatusCode::CREATED,
    )
    .await
}

async fn add_space_member_as(
    server: &Server,
    actor: &Value,
    space_path: &str,
    person: &str,
    role: &str,
) {
    post_json(
        server,
        actor,
        &format!("{space_path}/members"),
        json!({"person":person,"role":role}),
        StatusCode::CREATED,
    )
    .await;
}
