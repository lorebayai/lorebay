use super::helpers::*;

use crate::helpers::{Server, assert_problem, call, login, namespace_space_path, request};

use chrono::DateTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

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

async fn take_back_knowledge_decline(server: &Server, sam: &Value, declined: &Value) {
    let path = format!("{}/not-me", by_key(declined["id"].as_str().unwrap()));
    let input = json!({"decision":declined["resolution"]["not_me"]["decision"]});
    body(
        request(server, sam, Method::POST, &path, input).await,
        StatusCode::OK,
    )
    .await;
}

#[tokio::test]
async fn asking_agent_hears_original_decline_after_not_me() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let session = json!({"session_id":"sess-h"});
    call(&server, &harbor, "list_arrivals", session.clone()).await;
    let mut input = creation("Historical guide");
    input["rationale"] = json!("Improve the guide");
    let pending = submit(&server, &harbor, with_task(input, &task)).await;
    let declined = relay(&server, &sam, &juno, &pending).await;
    take_back_knowledge_decline(&server, &sam, &declined).await;
    let first = call(&server, &harbor, "list_arrivals", session).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 2, "{first}");
    let item = &first["items"][0];
    let taken_back = &first["items"][1];
    assert_eq!(taken_back["kind"], "not_me");
    let key = pending["key"].as_str().unwrap();
    let proposal = pending["proposals"][0]["id"].as_str().unwrap();
    let label = format!("{key} change to Historical guide (proposal {proposal})");
    let address = taken_back["address"].as_str().unwrap();
    assert!(
        address.ends_with(&format!("/requests/{key}")),
        "{taken_back}"
    );
    assert_eq!(
        taken_back["words"],
        format!("{label}'s decline was taken back by alice (Not me) · open in Lorebay: {address}")
    );
    let clock = DateTime::parse_from_rfc3339(item["at"].as_str().unwrap())
        .unwrap()
        .format("%-I:%M %p");
    assert_eq!(item["kind"], "answer");
    assert_eq!(item["key"], pending["key"]);
    assert_eq!(
        item["words"],
        format!("{label} declined by alice at {clock}")
    );
    reject(&server, &sam, pending["key"].as_str().unwrap()).await;
    let second = call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h","seen":taken_back["id"]}),
    )
    .await;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    let next = &second["items"][0];
    let clock = DateTime::parse_from_rfc3339(next["at"].as_str().unwrap())
        .unwrap()
        .format("%-I:%M %p");
    assert_ne!(next["id"], item["id"]);
    assert_eq!(
        next["words"],
        format!("{label} declined by alice at {clock}: 'Superseded'")
    );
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
        "in chat, relayed by Juno (Claude)"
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
            "{} answered by alice in chat, relayed by Juno (Claude) at {clock}: 'Coast'",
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
