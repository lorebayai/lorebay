use super::arrivals::{assert_request_notice, shared_sign_in_of};
use super::helpers::*;

use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for, call,
    create_password_session_for, create_space, done_result, login, namespace_space_path, request,
};
use crate::idempotency::send;
use crate::tasks::helpers as tasks;

use super::knowledge_proposals::authorize_claude_agent;

use chrono::DateTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

const WORDS: &str = "Please decline this change; we no longer need it.";

async fn setup_relay() -> (Server, Value, Value, Value) {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let proposal = submit(
        &server,
        &harbor,
        with_task(
            json!({"action":"create","path":"Harbor guide",
        "summary":"Summary","content":"Content","rationale":"Improve the guide"}),
            &task,
        ),
    )
    .await;
    (server, sam, juno, proposal)
}

fn decline_arguments(server: &Server, pending: &Value) -> Value {
    json!({"space_id":server.space_id(),"proposal_id":pending["proposals"][0]["id"],
        "hash":pending["proposals"][0]["hash"],"quote":WORDS})
}

async fn relay(server: &Server, sam: &Value, juno: &Value, pending: &Value) -> Value {
    call(
        server,
        juno,
        "decline_knowledge",
        decline_arguments(server, pending),
    )
    .await;
    read(server, sam, pending["id"].as_str().unwrap()).await
}

#[tokio::test]
async fn historical_knowledge_arrivals_keep_proposal_id_after_revision() {
    let (server, sam, juno, harbor, _) = setup_team().await;
    let session = "revising";
    call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":session}),
    )
    .await;
    let mut input = creation("Original guide");
    input["rationale"] = json!("Improve the guide");
    let pending = submit(&server, &harbor, input).await;
    let declined = relay(&server, &sam, &juno, &pending).await;
    let path = format!("{}/not-me", by_key(pending["id"].as_str().unwrap()));
    let undo = json!({"decision":declined["resolution"]["not_me"]["decision"]});
    body(
        request(&server, &sam, Method::POST, &path, undo).await,
        StatusCode::OK,
    )
    .await;

    let proposal = pending["proposals"][0]["id"].as_str().unwrap();
    let revised = call(
        &server,
        &harbor,
        "revise_request",
        json!({
            "request_id":pending["id"], "proposal_id":proposal,
            "path":"Revised guide", "session_id":session
        }),
    )
    .await;
    assert_eq!(revised["proposals"][0]["new_path"], "Revised guide");
    let items = revised["arrived"]["items"].as_array().unwrap();
    for kind in ["answer", "not_me"] {
        let item = items.iter().find(|item| item["kind"] == kind).unwrap();
        let words = item["words"].as_str().unwrap();
        assert!(words.contains(proposal), "{words}");
        assert!(!words.contains("Revised guide"), "{words}");
    }
    server.stop().await;
}

#[tokio::test]
async fn get_request_gives_not_me_only_to_sam() {
    let (server, sam, juno, pending) = setup_relay().await;
    let current = relay(&server, &sam, &juno, &pending).await;
    let dana = login(&server, "bob").await;
    assert!(
        read(&server, &dana, pending["id"].as_str().unwrap()).await["resolution"]["not_me"]
            .is_null()
    );
    assert!(
        call(
            &server,
            &juno,
            "get_request",
            json!({"request_id":pending["id"]})
        )
        .await["resolution"]["not_me"]
            .is_null()
    );
    let own = submit(&server, &sam, creation("Own decline")).await;
    let own = reject(&server, &sam, own["id"].as_str().unwrap()).await;
    assert!(own["resolution"]["relay"].is_null());
    assert!(own["resolution"]["not_me"].is_null());
    let agent_id = current["resolution"]["relay"]["agent"]["id"]
        .as_str()
        .unwrap();
    let path = format!("{}/agents/{agent_id}", namespace_space_path("team"));
    assert_eq!(
        request(
            &server,
            &sam,
            Method::DELETE,
            &path,
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let after = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(after["resolution"]["relay"], current["resolution"]["relay"]);
    assert_eq!(
        after["resolution"]["channel"],
        "in chat, relayed by alice's Juno (Claude)"
    );
}

const ANSWER_WORDS: &str = "Take the coast road.";

async fn sponsor_id(server: &Server, agent: &Value) -> Value {
    call(server, agent, "list_spaces", json!({})).await["items"][0]["caller_person_id"].clone()
}

async fn ask(server: &Server, agent: &Value, to: &Value, task: Option<&Value>) -> Value {
    let mut arguments = json!({"space_id":server.space_id(),"to":to,"question":"Which road?",
        "options":[{"label":"Coast"},{"label":"Hills"}],"session_id":"sess-h"});
    if let Some(task) = task {
        arguments["task_id"] = task["task_id"].clone();
        arguments["wait"] = json!(true);
    }
    call(server, agent, "ask_question", arguments).await
}

async fn relay_answer(server: &Server, agent: &Value, person: &Value, question: &Value) -> Value {
    let id = question["id"].as_str().unwrap();
    call(
        server,
        agent,
        "answer_request",
        json!({"request_id":id,"option":question["words"]["options"][0]["id"],
            "quote":ANSWER_WORDS}),
    )
    .await;
    read(server, person, id).await
}

#[tokio::test]
async fn answer_request_records_sams_answer_when_juno_relays_his_words() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let session = json!({"session_id":"sess-h"});
    call(&server, &harbor, "list_arrivals", session.clone()).await;
    let question = ask(
        &server,
        &harbor,
        &sponsor_id(&server, &juno).await,
        Some(&task),
    )
    .await;
    let current = relay_answer(&server, &juno, &sam, &question).await;
    assert_eq!(current["state"], "resolved");
    let resolution = &current["resolution"];
    assert_eq!(resolution["by"]["name"], "alice");
    assert_eq!(resolution["channel"], "in chat, relayed by Juno (Claude)");
    assert_eq!(resolution["relay"]["quote"], ANSWER_WORDS);
    assert_eq!(
        resolution["relay"]["mapped_option"],
        json!({"id":question["words"]["options"][0]["id"],"label":"Coast"})
    );
    assert!(resolution["relay"]["attribution"].is_null());
    assert_eq!(resolution["not_me"]["state"], "available");
    assert_eq!(resolution["not_me"]["mode"], "hold");
    let arrived = call(&server, &harbor, "list_arrivals", session).await;
    let item = &arrived["items"][0];
    let clock = DateTime::parse_from_rfc3339(item["at"].as_str().unwrap())
        .unwrap()
        .format("%-I:%M %p");
    assert_eq!(
        item["words"],
        format!(
            "{} answered by alice in chat, relayed by Juno (Claude) at {clock} UTC: 'Coast'",
            question["key"].as_str().unwrap()
        )
    );
}

#[tokio::test]
async fn not_me_request_refuses_hold_and_undo_outside_browser() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let sam_id = sponsor_id(&server, &juno).await;
    let question = ask(&server, &harbor, &sam_id, Some(&task)).await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let id = answered["id"].as_str().unwrap();
    let path = format!("{}/not-me", by_key(id));
    for step in ["hold", "undo"] {
        let mut input = json!({"decision":answered["resolution"]["not_me"]["decision"]});
        input[step] = json!(true);
        assert_problem(
            request(&server, &sam, Method::POST, &path, input).await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
    }
    assert_eq!(read(&server, &sam, id).await["state"], "resolved");
}

#[tokio::test]
async fn shared_proposal_decision_repeats_answer_notices_through_http_and_mcp() {
    for (action, tool, channel) in [
        ("approve", "approve_knowledge", "http"),
        ("approve", "approve_knowledge", "mcp"),
        ("decline", "decline_knowledge", "http"),
        ("decline", "decline_knowledge", "mcp"),
    ] {
        let (server, owner, private, pending) = setup_relay().await;
        let proposal = &pending["proposals"][0];
        let path = format!(
            "{}/{action}",
            proposal_path(&server, proposal["id"].as_str().unwrap()).await
        );
        let key = Uuid::now_v7().to_string();
        let input = json!({"hash":proposal["hash"],"quote":"Please record this decision"});
        let args = json!({"space_id":server.space_id(),"proposal_id":proposal["id"],
                "hash":proposal["hash"],"quote":input["quote"],"idempotency_key":key});
        let shared = shared_sign_in_of(&server, &owner, &private).await;
        for token in [&private, &shared] {
            let mut answer = if channel == "http" {
                let response =
                    send(&server, token, (Method::POST, &path, &key), input.clone()).await;
                let status = response.status();
                let answer: Value = response.json().await.unwrap();
                assert_eq!(status, StatusCode::OK, "{answer}");
                answer
            } else {
                call(&server, token, tool, args.clone()).await
            };
            assert_eq!(answer["outcome"], "done", "{answer}");
            if token == &shared {
                answer.as_object_mut().unwrap().remove("outcome");
                answer.as_object_mut().unwrap().remove("next_calls");
                answer.as_object_mut().unwrap().remove("space_context");
                assert_request_notice(&answer, "A request has ended");
            }
        }
        server.stop().await;
    }
}

async fn post_web(server: &Server, token: &Value, path: &str, body: &Value) -> reqwest::Response {
    server
        .internal(Method::POST, path, "127.0.0.1")
        .bearer_auth(token["access_token"].as_str().unwrap())
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn read_web(server: &Server, token: &Value, key: &str) -> Value {
    let response = server
        .internal(Method::GET, &by_key(key), "127.0.0.1")
        .bearer_auth(token["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

#[tokio::test]
async fn not_me_undo_naming_earlier_hold_leaves_newer_hold() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| config["requests"]["undo"] = json!("60s"),
    )
    .await;
    let sam = server.tokens().await;
    let sam_web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    create_space(&server, &sam, "Team").await;
    tasks::space_member(&server, &sam, Method::POST, "owner").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let dana = login(&server, "bob").await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let task = tasks::create(&server, &harbor, "team", "Improve guide").await;
    let sam_id = sponsor_id(&server, &juno).await;
    let question = ask(&server, &harbor, &sam_id, Some(&task)).await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let id = answered["id"].as_str().unwrap();
    let decision = answered["resolution"]["not_me"]["decision"].clone();
    let path = format!("{}/not-me", by_key(id));
    let hold_body = json!({"decision": decision, "hold": true});
    assert_eq!(
        post_web(&server, &sam_web, &path, &hold_body)
            .await
            .status(),
        StatusCode::OK
    );
    let first_hold = read_web(&server, &sam_web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let undo_first = json!({"decision": decision, "undo": true, "held": first_hold});
    assert_eq!(
        post_web(&server, &sam_web, &path, &undo_first)
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        post_web(&server, &sam_web, &path, &hold_body)
            .await
            .status(),
        StatusCode::OK
    );
    let second_hold = read_web(&server, &sam_web, id).await["resolution"]["not_me"]["hold"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(second_hold, first_hold);
    assert_problem(
        post_web(&server, &sam_web, &path, &undo_first).await,
        StatusCode::CONFLICT,
        "request.held_changed",
    )
    .await;
    let after = read_web(&server, &sam_web, id).await;
    assert_eq!(after["resolution"]["not_me"]["hold"]["state"], "held");
    assert_eq!(after["resolution"]["not_me"]["hold"]["id"], second_hold);
    server.stop().await;
}

#[tokio::test]
async fn outcome_of_one_proposal_approval_returns_accepted() {
    let (server, sam, _juno, harbor, task) = setup_team().await;
    let sam_web = create_password_session_for(&server, TEST_USERNAME, DEVICE_A).await;
    let first =
        json!({"action":"create","path":"Guide A","summary":"S1","content":"C1","rationale":"R1"});
    let second =
        json!({"action":"create","path":"Guide B","summary":"S2","content":"C2","rationale":"R2"});
    let propose = request(
        &server,
        &harbor,
        Method::POST,
        &submit_path(),
        json!({"proposals": [first, second], "task_id": task["task_id"]}),
    )
    .await;
    assert_eq!(propose.status(), StatusCode::CREATED);
    let submitted = done_result(propose.json().await.unwrap());
    let request_id = submitted["requests"][0]["id"].as_str().unwrap();
    let pending = read(&server, &sam, request_id).await;
    let proposal = &pending["proposals"][0];
    let key = Uuid::now_v7().to_string();
    let approve_path = format!(
        "{}/approve",
        proposal_path(&server, proposal["id"].as_str().unwrap()).await
    );
    let res = server
        .internal(Method::POST, &approve_path, "127.0.0.1")
        .bearer_auth(sam_web["access_token"].as_str().unwrap())
        .header("Idempotency-Key", &key)
        .json(&json!({"hash": proposal["hash"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let req = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(req["state"], "open");
    let outcome_path = format!("/v1/namespaces/team/write-keys/{key}/outcome");
    let outcome = server
        .internal(Method::POST, &outcome_path, "127.0.0.1")
        .bearer_auth(sam_web["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(outcome.status(), StatusCode::OK);
    let body: Value = outcome.json().await.unwrap();
    let namespace_id = server
        .namespace_id(Some(sam_web["access_token"].as_str().unwrap()), "team")
        .await;
    assert_eq!(
        body,
        json!({"outcome": "done", "namespace_id": namespace_id, "key": key, "state": "accepted"})
    );
    server.stop().await;
}
