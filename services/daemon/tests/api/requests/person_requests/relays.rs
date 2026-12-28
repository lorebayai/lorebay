use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;
use crate::helpers::{
    DEVICE_A, Server, assert_problem, call, create_password_session_ok, create_space, list_page,
    login, namespace_space_path, request,
};
use crate::idempotency::send;

use crate::tasks::helpers as tasks;
use crate::tasks::{assert_outline_reset_after_write, read_settled_outline};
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

async fn take_back(
    server: &Server,
    person: &Value,
    declined: &Value,
    quote: Option<&str>,
) -> reqwest::Response {
    let mut input = json!({"decision":declined["resolution"]["not_me"]["decision"]});
    if let Some(quote) = quote {
        input["quote"] = json!(quote);
    }
    request(
        server,
        person,
        Method::POST,
        &format!("{}/not-me", by_key(declined["id"].as_str().unwrap())),
        input,
    )
    .await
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

#[tokio::test]
async fn not_me_request_reopens_request_waiting_on_sam() {
    let (server, sam, juno, pending) = setup_relay().await;
    let declined = relay(&server, &sam, &juno, &pending).await;
    let outline = format!(
        "{}/tasks/{}/outline",
        namespace_space_path("team"),
        pending["from_task_key"].as_str().unwrap()
    );
    let saved = read_settled_outline(&server, &sam, &outline).await;
    let records_for_request = |page: &Value| {
        page["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["id"] == pending["id"])
            .count()
    };
    assert_eq!(records_for_request(&saved), 2);
    let reopened = body(
        take_back(&server, &sam, &declined, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reopened["state"], "open");
    assert_eq!(reopened["waits_on"]["name"], "alice");
    assert_eq!(reopened["proposals"][0]["status"], "pending");
    assert_outline_reset_after_write(&server, &sam, &outline, saved["revision"].as_str().unwrap())
        .await;
    let fresh = list_page(&server, &sam, &outline, &[]).await;
    assert_eq!(records_for_request(&fresh), 0);
    assert_eq!(fresh["header"]["proposals"][0]["id"], pending["id"]);
    assert_eq!(
        entry(&server, &sam, pending["target"]["key"].as_str().unwrap()).await["state"],
        "proposed"
    );
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let path = format!(
        "{}/approve",
        proposal_path(&server, current["proposals"][0]["id"].as_str().unwrap()).await
    );
    assert_eq!(
        body(
            web_post(
                &server,
                &web,
                &path,
                json!({"hash":current["proposals"][0]["hash"]})
            )
            .await,
            StatusCode::OK,
        )
        .await["state"],
        "resolved"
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
async fn not_me_request_reopens_answered_question_and_task_waits_again() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let question = ask(
        &server,
        &harbor,
        &sponsor_id(&server, &juno).await,
        Some(&task),
    )
    .await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let key = task["key"].as_str().unwrap();
    assert_eq!(tasks::read(&server, &sam, key).await["state"], "working");
    let reopened = body(
        take_back(&server, &sam, &answered, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reopened["state"], "open");
    assert_eq!(reopened["waits_on"]["name"], "alice");
    assert!(reopened["resolution"].is_null());
    assert_eq!(tasks::read(&server, &sam, key).await["state"], "waiting");
    let path = format!("{}/answer", by_key(question["id"].as_str().unwrap()));
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let direct = body(
        send(
            &server,
            &web,
            (Method::POST, &path, &uuid::Uuid::now_v7().to_string()),
            json!({"text":"Hills"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(direct["state"], "resolved");
    assert!(direct["resolution"]["relay"].is_null());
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
async fn held_answer_can_be_undone_for_the_configured_time() {
    let server = Server::configured(|config| config["requests"]["undo"] = json!("20s")).await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let question = ask(&server, &juno, &sponsor_id(&server, &juno).await, None).await;
    let path = format!("{}/answer", by_key(question["id"].as_str().unwrap()));
    let option = &question["words"]["options"][0]["id"];

    let key = uuid::Uuid::now_v7().to_string();
    let input = json!({"option":option,"hold":true});
    let response = send(&server, &web, (Method::POST, &path, &key), input).await;
    let held = body(response, StatusCode::OK).await;
    let key = uuid::Uuid::now_v7().to_string();
    let input = json!({"undo":true});
    let response = send(&server, &web, (Method::POST, &path, &key), input).await;
    let undone = body(response, StatusCode::OK).await;

    let at =
        |field: &str| DateTime::parse_from_rfc3339(held["hold"][field].as_str().unwrap()).unwrap();
    let left = (at("deadline") - at("server_time")).num_milliseconds();
    assert!(left > 10_000 && left <= 20_000, "{held}");
    assert_eq!(undone["hold"]["state"], "taken_back", "{undone}");
}
