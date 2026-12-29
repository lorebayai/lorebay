use super::arrivals::{assert_request_notice, shared_sign_in_of};
use super::helpers::*;

use crate::helpers::{Server, assert_problem, call, login, namespace_space_path, request};
use crate::idempotency::send;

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
