use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;
use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, call,
    call_error, create_space, list_page, login, namespace_path, namespace_space_path, request,
    two_people,
};
use crate::tasks::helpers as tasks;
use crate::tasks::{assert_outline_reset_after_write, read_settled_outline};
use chrono::DateTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::{iter::once, time::Duration};
use tokio::time::{sleep, timeout};

const WORDS: &str = "Please decline this change; we no longer need it.";

async fn historical_decline_subject(server: &Server, sam: &Value) -> (Value, Value) {
    create_space(server, sam, "Team").await;
    let harbor = authorize_for(server, sam, "Harbor").await;
    let juno = authorize_claude_agent(server, sam, "Juno").await;
    call(
        server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h"}),
    )
    .await;
    let mut input = creation("Historical guide");
    input["rationale"] = json!("Improve the guide");
    let pending = submit(server, &harbor, input).await;
    let declined = relay(server, sam, &juno, &pending).await;
    body(
        take_back(server, sam, &declined, None).await,
        StatusCode::OK,
    )
    .await;
    (harbor, pending)
}

#[tokio::test]
async fn asking_agent_hears_original_decline_after_not_me() {
    let server = two_people().await;
    let sam = server.tokens().await;
    let (harbor, pending) = historical_decline_subject(&server, &sam).await;
    let first = call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h"}),
    )
    .await;
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    let item = &first["items"][0];
    let hhmm = DateTime::parse_from_rfc3339(item["at"].as_str().unwrap())
        .unwrap()
        .format("%H:%M");
    assert_eq!(item["kind"], "answer");
    assert_eq!(item["key"], pending["key"]);
    assert_eq!(
        item["words"],
        format!(
            "{} declined by alice at {hhmm}",
            pending["key"].as_str().unwrap()
        )
    );
    reject(&server, &sam, pending["key"].as_str().unwrap()).await;
    let second = call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h","seen":item["id"]}),
    )
    .await;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    let next = &second["items"][0];
    let hhmm = DateTime::parse_from_rfc3339(next["at"].as_str().unwrap())
        .unwrap()
        .format("%H:%M");
    assert_ne!(next["id"], item["id"]);
    assert_eq!(
        next["words"],
        format!(
            "{} declined by alice at {hhmm}: 'Superseded'",
            pending["key"].as_str().unwrap()
        )
    );
}

#[tokio::test]
async fn feed_answer_lines_keep_their_own_decisions_after_not_me() {
    let server = Server::configured(|s| s["release"]["activity"] = json!(true)).await;
    let sam = server.tokens().await;
    let (_, pending) = historical_decline_subject(&server, &sam).await;
    approve(&server, &sam, pending["key"].as_str().unwrap()).await;
    let mut last_feed = Value::Null;
    let result = timeout(Duration::from_secs(10), async {
        loop {
            let feed = list_page(
                &server,
                &sam,
                &namespace_path("/feed"),
                &[("space", "team")],
            )
            .await;
            let answers: Vec<_> = feed["items"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|card| card["lines"].as_array().unwrap())
                .flat_map(|line| once(line).chain(line["folded"].as_array().into_iter().flatten()))
                .filter(|line| {
                    line["kind"] == "answer" && line["records"][0]["id"] == pending["id"]
                })
                .map(|line| line["text"].clone())
                .collect();
            last_feed = feed;
            if answers.len() == 2 {
                break answers;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "Activity did not index both answers: {last_feed}"
    );
    let lines = result.unwrap();
    assert_eq!(
        lines,
        vec![json!("answer: Approved"), json!("answer: Declined")]
    );
}

async fn setup_relay() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    tasks::space_member(&server, &sam, Method::POST, "owner").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let dana = login(&server, "bob").await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let task = tasks::create(&server, &harbor, "team", "Improve guide").await;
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
async fn decline_knowledge_records_sams_decline_when_juno_relays_his_words() {
    let (server, sam, juno, pending) = setup_relay().await;
    let answer = call(
        &server,
        &juno,
        "decline_knowledge",
        decline_arguments(&server, &pending),
    )
    .await;
    assert_eq!(answer["status"], "resolved");
    assert_eq!(answer["resolution"]["not_me"], Value::Null);
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let resolution = &current["resolution"];
    assert_eq!(resolution["by"]["name"], "alice");
    assert_eq!(resolution["channel"], "in chat, relayed by Juno (Claude)");
    let relay = &resolution["relay"];
    assert_eq!(relay["agent"]["name"], "Juno");
    assert_eq!(relay["sponsor"]["name"], "alice");
    assert_eq!(
        relay["vendor"],
        json!({"code":"claude","name":"Claude","strength":"declared"})
    );
    assert!(relay["sign_in"]["id"].is_string());
    assert_eq!(
        relay["sign_in"]["tool"],
        json!({"name":"Juno","version":null})
    );
    assert_eq!(relay["quote"], WORDS);
    assert!(relay["mapped_option"].is_null());
    assert!(relay["attribution"].is_null());
    let not_me = &resolution["not_me"];
    assert_eq!(not_me["state"], "available");
    assert_eq!(not_me["operation"], "not_me_request");
    assert_eq!(
        not_me["request"],
        json!({"id":current["id"],"key":current["key"]})
    );
    assert_eq!(not_me["mode"], "hold");
    assert!(uuid::Uuid::parse_str(not_me["decision"].as_str().unwrap()).is_ok());
    for key in ["entry", "version", "mark", "hold", "voided_by"] {
        assert!(not_me.get(key).is_none());
    }
}

#[tokio::test]
async fn decline_knowledge_records_nothing_when_relay_is_refused() {
    let (server, sam, juno, pending) = setup_relay().await;
    let mut arguments = decline_arguments(&server, &pending);
    arguments.as_object_mut().unwrap().remove("quote");
    let error = call_error(&server, &juno, "decline_knowledge", arguments).await;
    assert_eq!(error["code"], "validation.failed");
    let link = format!(
        "{}/team/team/requests/{}",
        server.public_url.trim_end_matches('/'),
        pending["key"].as_str().unwrap()
    );
    assert_eq!(
        error["errors"][0]["detail"],
        format!(
            "Harbor's change to Harbor guide isn't declined yet (R-1). A relay needs alice's own words, quoted, so alice answers in their own words or at {link}."
        )
    );
    assert_pending(&server, &sam, &pending).await;
    create_space(&server, &sam, "Other").await;
    let unjoined = body(
        request(
            &server,
            &sam,
            Method::POST,
            &format!("{}/knowledge/propose", namespace_space_path("other")),
            batch(creation("Other guide")),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let mut arguments = decline_arguments(&server, &unjoined);
    arguments["space_id"] = unjoined["space"]["id"].clone();
    assert_eq!(
        call_error(&server, &juno, "decline_knowledge", arguments).await["code"],
        "not_found.generic"
    );
    assert_pending(&server, &sam, &unjoined).await;
    assert_shared_channel_refusal(&server, &sam, &pending, &link).await;
    assert_rule_refusal(&server, &sam, &juno).await;
}

async fn assert_pending(server: &Server, sam: &Value, pending: &Value) {
    let path = format!(
        "{}/requests/{}",
        namespace_space_path(pending["space"]["id"].as_str().unwrap()),
        pending["id"].as_str().unwrap()
    );
    let current = list_page(server, sam, &path, &[]).await;
    assert_eq!(current["state"], "open");
    assert_eq!(current["proposals"][0]["status"], "pending");
}

async fn assert_shared_channel_refusal(server: &Server, sam: &Value, pending: &Value, link: &str) {
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(server, &client, sam, REDIRECT_URI, Some(true))
        .await
        .tokens;
    let error = call_error(
        server,
        &bot,
        "decline_knowledge",
        decline_arguments(server, pending),
    )
    .await;
    assert_eq!(error["code"], "request.relay_not_allowed");
    assert_eq!(
        error["detail"],
        format!(
            "Harbor's change to Harbor guide isn't declined yet (R-1). Ledger posts in a shared channel, so alice declines it at {link}."
        )
    );
    let path = format!(
        "{}/decline",
        proposal_path(server, pending["proposals"][0]["id"].as_str().unwrap()).await
    );
    let problem = assert_problem(
        request(
            server,
            &bot,
            Method::POST,
            &path,
            json!({"hash":pending["proposals"][0]["hash"],"quote":WORDS}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    assert_eq!(problem["exit_code"], 1);
    assert_pending(server, sam, pending).await;
}

async fn assert_rule_refusal(server: &Server, sam: &Value, juno: &Value) {
    let guide = seed(server, sam, "Rule guide").await;
    let pending = submit(
        server,
        sam,
        json!({"action":"change","target_key":guide["key"],"version":1,"rule":true}),
    )
    .await;
    let path = format!("{}/members/alice", namespace_space_path("team"));
    assert_eq!(
        request(
            server,
            sam,
            Method::PATCH,
            &path,
            json!({"role":"contributor"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call_error(
            server,
            juno,
            "decline_knowledge",
            decline_arguments(server, &pending)
        )
        .await["code"],
        "access.role_not_allowed"
    );
    assert_pending(server, sam, &pending).await;
}

#[tokio::test]
async fn decline_knowledge_marks_relay_when_juno_raised_request() {
    let (server, sam, juno, _) = setup_relay().await;
    let task = tasks::create(&server, &juno, "team", "Own proposal").await;
    let pending = submit_from_task(&server, &juno, &task).await;
    let path = format!(
        "{}/decline",
        proposal_path(&server, pending["proposals"][0]["id"].as_str().unwrap()).await
    );
    body(
        request(
            &server,
            &juno,
            Method::POST,
            &path,
            json!({"hash":pending["proposals"][0]["hash"],"quote":WORDS}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let current = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(current["resolution"]["channel"], "relayed by Juno (Claude)");
    assert_eq!(
        current["resolution"]["relay"]["attribution"],
        format!(
            "relayed by Juno, which raised {}",
            pending["key"].as_str().unwrap()
        )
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
    assert_eq!(
        approve(&server, &sam, pending["id"].as_str().unwrap()).await["state"],
        "resolved"
    );
}

#[tokio::test]
async fn not_me_request_answers_documented_refusals() {
    let (server, sam, juno, pending) = setup_relay().await;
    let dana = login(&server, "bob").await;
    let dana_agent = authorize_for(&server, &dana, "Dana relay").await;
    let declined = relay(&server, &dana, &dana_agent, &pending).await;
    assert_problem(
        take_back(&server, &sam, &declined, None).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    body(
        take_back(&server, &dana, &declined, None).await,
        StatusCode::OK,
    )
    .await;
    assert_problem(
        take_back(&server, &dana, &declined, None).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let reopened = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    let declined = relay(&server, &sam, &juno, &reopened).await;
    let client = server.register_client("Ledger").await;
    let bot = authorize_for_client_with(&server, &client, &sam, REDIRECT_URI, Some(true))
        .await
        .tokens;
    let problem = assert_problem(
        take_back(&server, &bot, &declined, Some("Take that back.")).await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    let detail = problem["detail"].as_str().unwrap();
    assert!(
        detail.contains("isn't taken back yet") && detail.contains("takes it back at"),
        "{detail}"
    );
    assert_problem(
        take_back(&server, &juno, &declined, None).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let result = body(
        take_back(&server, &juno, &declined, Some("That was not my decision.")).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(result["state"], "open");
}

#[tokio::test]
async fn not_me_request_refuses_roles_that_cannot_wait_on_own_request() {
    let (server, sam, juno, _) = setup_relay().await;
    let pending = submit(&server, &sam, creation("Own guide")).await;
    let declined = relay(&server, &sam, &juno, &pending).await;
    let dana = login(&server, "bob").await;
    let path = format!("{}/members/alice", namespace_space_path("team"));
    for role in ["viewer", "contributor"] {
        assert_eq!(
            request(&server, &dana, Method::PATCH, &path, json!({"role":role}))
                .await
                .status(),
            StatusCode::OK,
        );
        assert_problem(
            take_back(&server, &sam, &declined, None).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        assert_eq!(
            read(&server, &dana, pending["id"].as_str().unwrap()).await["state"],
            "resolved"
        );
    }
}

async fn relay_batch(server: &Server, sam: &Value, juno: &Value, label: &str) -> (Value, Value) {
    let task = tasks::create(server, juno, "team", label).await;
    let proposals: Vec<_> = (1..=2)
        .map(|i| {
            json!({"action":"create","path":format!("{label}-{i}"),
        "summary":"Summary","content":"Content","rationale":"Improve the guide"})
        })
        .collect();
    let response = request(
        server,
        juno,
        Method::POST,
        &submit_path(),
        json!({"task_id":task["task_id"],"proposals":proposals}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let response: Value = response.json().await.unwrap();
    let pending = &response["requests"][0];
    let declined = relay(server, sam, juno, pending).await;
    (pending.clone(), declined)
}

#[tokio::test]
async fn not_me_request_reopens_batch_closed_without_decision_id() {
    let (server, sam, juno, _) = setup_relay().await;
    let (pending, _) = relay_batch(&server, &sam, &juno, "Partial batch").await;
    call(
        &server,
        &juno,
        "withdraw_request",
        json!({"request_id":pending["id"],"proposal_id":pending["proposals"][1]["id"]}),
    )
    .await;
    let resolved = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved["resolution"]["relay"]["quote"], WORDS);
    assert_eq!(resolved["resolution"]["not_me"]["state"], "available");
    let reopened = body(
        take_back(&server, &sam, &resolved, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reopened["waits_on"]["name"], "alice");
    assert_eq!(reopened["proposals"][0]["status"], "pending");
    let (pending, _) = relay_batch(&server, &sam, &juno, "Whole batch").await;
    call(
        &server,
        &juno,
        "withdraw_request",
        json!({"request_id":pending["id"]}),
    )
    .await;
    let withdrawn = read(&server, &sam, pending["id"].as_str().unwrap()).await;
    assert_eq!(withdrawn["state"], "withdrawn");
    assert!(withdrawn["resolution"]["not_me"].is_null());
}
