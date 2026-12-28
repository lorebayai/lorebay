use super::helpers::*;
use super::knowledge_proposals::authorize_claude_agent;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    authorize_for_client_with, call, call_error, create_password_session_ok, create_space,
    grant_org_admin, list_page, login, namespace_path, namespace_space_path, password_session,
    request, two_people,
};
use crate::idempotency::{self, send};
use crate::knowledge::helpers as knowledge;
use crate::live::events;
use crate::space_members::helpers::pending_member_join;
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
    assert_eq!(first["items"].as_array().unwrap().len(), 2, "{first}");
    let item = &first["items"][0];
    let taken_back = &first["items"][1];
    assert_eq!(taken_back["kind"], "not_me");
    let key = pending["key"].as_str().unwrap();
    let address = taken_back["address"].as_str().unwrap();
    assert!(
        address.ends_with(&format!("/requests/{key}")),
        "{taken_back}"
    );
    assert_eq!(
        taken_back["words"],
        format!("{key}'s decline was taken back by alice (Not me) · open in Lorebay: {address}")
    );
    let clock = DateTime::parse_from_rfc3339(item["at"].as_str().unwrap())
        .unwrap()
        .format("%-I:%M %p");
    assert_eq!(item["kind"], "answer");
    assert_eq!(item["key"], pending["key"]);
    assert_eq!(
        item["words"],
        format!(
            "{} declined by alice at {clock}",
            pending["key"].as_str().unwrap()
        )
    );
    web_decline(&server, &sam, pending["key"].as_str().unwrap()).await;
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
        format!(
            "{} declined by alice at {clock}: 'Superseded'",
            pending["key"].as_str().unwrap()
        )
    );
}

async fn web_decline(server: &Server, sam: &Value, key: &str) {
    let web = create_password_session_ok(server, DEVICE_A).await;
    let current = read(server, sam, key).await;
    let path = format!(
        "{}/decline",
        proposal_path(server, current["proposals"][0]["id"].as_str().unwrap()).await
    );
    let payload = json!({"text":"Superseded","hash":current["proposals"][0]["hash"]});
    body(web_post(server, &web, &path, payload).await, StatusCode::OK).await;
}

#[tokio::test]
async fn asking_agent_hears_once_that_a_relayed_decision_was_taken_back() {
    let server = two_people().await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    tasks::space_member(&server, &sam, Method::POST, "owner").await;
    let dana = login(&server, "bob").await;
    let harbor = authorize_for(&server, &dana, "Harbor").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let sam_id = sponsor_id(&server, &juno).await;
    call(
        &server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-h"}),
    )
    .await;
    for (tool, noun) in [
        ("answer_request", "answer"),
        ("decline_request", "decline"),
        ("offer_task", "answer"),
    ] {
        let decided = relayed_decision(&server, (&harbor, &juno), &sam_id, tool).await;
        take_back_twice(&server, &sam, &decided).await;
        let arrived = next_arrivals(&server, &harbor, &decided).await;
        let expected = if tool == "offer_task" { 3 } else { 2 };
        assert_eq!(arrived.as_array().unwrap().len(), expected, "{arrived}");
        assert_eq!(arrived[0]["kind"], "answer");
        let key = decided["key"].as_str().unwrap();
        let item = &arrived[1];
        assert_eq!(item["kind"], "not_me");
        let address = item["address"].as_str().unwrap();
        assert!(address.ends_with(&format!("/requests/{key}")), "{item}");
        let words =
            format!("{key}'s {noun} was taken back by alice (Not me) · open in Lorebay: {address}");
        assert_eq!(item["words"], words);
        assert_eq!(item["request_id"], decided["id"]);
        assert_eq!(item["key"], key);
        if tool == "offer_task" {
            assert_eq!(arrived[2]["kind"], "withdrawal");
        }
        assert!(next_arrivals(&server, &harbor, &decided).await.is_null());
    }
}

/// Harbor's request, decided by Juno with Sam's words.
async fn relayed_decision(
    server: &Server,
    (harbor, juno): (&Value, &Value),
    sam_id: &Value,
    tool: &str,
) -> Value {
    let asked = if tool == "offer_task" {
        let task = tasks::create(server, harbor, "team", "Handed over").await;
        let arguments = json!({"task_id":task["task_id"],"to":sam_id,
            "session_id":"sess-h"});
        call(server, harbor, "offer_task", arguments).await
    } else if tool == "answer_request" {
        ask(server, harbor, sam_id, None).await
    } else {
        let arguments = json!({"space_id":server.space_id(),"to":sam_id,"action":"Deploy",
            "session_id":"sess-h"});
        call(server, harbor, "ask_approval", arguments).await
    };
    let mut arguments = json!({"request_id":asked["id"],"quote":ANSWER_WORDS});
    if tool != "decline_request" {
        arguments["option"] = asked["words"]["options"][0]["id"].clone();
    }
    let tool = if tool == "offer_task" {
        "answer_request"
    } else {
        tool
    };
    call(server, juno, tool, arguments).await;
    asked
}

/// Sends one Not me twice under the same `Idempotency-Key`.
async fn take_back_twice(server: &Server, sam: &Value, asked: &Value) {
    let id = asked["id"].as_str().unwrap();
    let current = read(server, sam, id).await;
    let not_me = &current["resolution"]["not_me"];
    let decision = not_me["decision"].clone();
    let path = format!("{}/not-me", by_key(id));
    let input = if not_me["mode"] == "preview" {
        let preview = request(
            server,
            sam,
            Method::POST,
            &path,
            json!({"decision": decision}),
        )
        .await;
        assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let preview: Value = preview.json().await.unwrap();
        json!({"decision": decision, "confirm": true, "preview": preview["preview"]})
    } else {
        json!({"decision": decision})
    };
    idempotency::replay(
        server,
        sam,
        (Method::POST, &path),
        (input, None),
        StatusCode::OK,
    )
    .await;
}

/// What arrives in the answer to an ordinary call by the asking agent.
async fn next_arrivals(server: &Server, harbor: &Value, asked: &Value) -> Value {
    let arguments = json!({"request_id":asked["id"],"session_id":"sess-h"});
    call(server, harbor, "get_request", arguments).await["arrived"]["items"].clone()
}

#[tokio::test]
async fn feed_answer_lines_keep_their_own_decisions_after_not_me() {
    let server = Server::configured(|s| s["release"]["activity"] = json!(true)).await;
    let sam = server.tokens().await;
    let (_, pending) = historical_decline_subject(&server, &sam).await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let current = read(&server, &sam, pending["key"].as_str().unwrap()).await;
    let path = format!(
        "{}/approve",
        proposal_path(&server, current["proposals"][0]["id"].as_str().unwrap()).await
    );
    body(
        web_post(
            &server,
            &web,
            &path,
            json!({"hash":current["proposals"][0]["hash"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let lines = answer_lines(&server, &sam, &pending["id"], 2).await;
    assert_eq!(
        lines,
        vec![
            json!("Approved Historical guide"),
            json!("Declined Historical guide"),
        ]
    );
    let feed = list_page(
        &server,
        &sam,
        &namespace_path("/feed"),
        &[("space", "team")],
    )
    .await;
    let proposed = feed["items"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|card| card["lines"].as_array().unwrap())
        .flat_map(|line| once(line).chain(line["folded"].as_array().into_iter().flatten()))
        .find(|line| line["actor"]["name"] == "Harbor")
        .unwrap_or_else(|| panic!("no line by Harbor: {feed}"));
    assert_eq!(proposed["actor"]["vendor"]["name"], "Harbor");
}

/// The request's answer lines, once Activity has indexed `count` of them.
async fn answer_lines(
    server: &Server,
    person: &Value,
    request: &Value,
    count: usize,
) -> Vec<Value> {
    let mut last_feed = Value::Null;
    let result = timeout(Duration::from_secs(10), async {
        loop {
            let feed = list_page(
                server,
                person,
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
                .filter(|line| line["kind"] == "answer" && line["records"][0]["id"] == *request)
                .inspect(|line| assert!(line["records"][0]["short_link"].is_string(), "{line}"))
                .map(|line| line["text"].clone())
                .collect();
            last_feed = feed;
            if answers.len() == count {
                break answers;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "Activity did not index {count} answers: {last_feed}"
    );
    result.unwrap()
}

#[tokio::test]
async fn feed_keeps_outcomes_of_taken_back_question_and_approval_relays() {
    let server = Server::configured(|s| s["release"]["activity"] = json!(true)).await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    let harbor = authorize_for(&server, &sam, "Harbor").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let sam_id = sponsor_id(&server, &juno).await;
    let question = ask(&server, &harbor, &sam_id, None).await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let arguments = json!({"space_id":server.space_id(),"to":sam_id,"action":"Deploy"});
    let approval = call(&server, &harbor, "ask_approval", arguments).await;
    let arguments = json!({"request_id":approval["id"],"quote":ANSWER_WORDS});
    call(&server, &juno, "decline_request", arguments).await;
    let declined = read(&server, &sam, approval["id"].as_str().unwrap()).await;
    for (relayed, expected) in [
        (&answered, "Answered “Which road?” · Coast"),
        (&declined, "Declined “Deploy”"),
    ] {
        body(
            take_back(&server, &sam, relayed, None).await,
            StatusCode::OK,
        )
        .await;
        let lines = answer_lines(&server, &sam, &relayed["id"], 1).await;
        assert_eq!(lines, vec![json!(expected)]);
    }
    assert_voided_verdict_feed_outcome(&server, &sam, &juno, (&harbor, sam_id.as_str().unwrap()))
        .await;
}

async fn assert_voided_verdict_feed_outcome(
    server: &Server,
    sam: &Value,
    juno: &Value,
    (harbor, sam_id): (&Value, &str),
) {
    let task = tasks::create(server, harbor, "team", "Feed verdict").await;
    let done = request(
        server,
        harbor,
        Method::POST,
        &format!(
            "{}/{}/finish",
            tasks::tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({"state":"done","review":true,"reviewer":sam_id,"result":{"headline":"Done"}}),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    call(
        server,
        juno,
        "accept_task",
        json!({"task_id":task["task_id"],"version":1,"quote":WORDS}),
    )
    .await;
    let resolved = read(server, sam, req_id).await;
    let decision = resolved["resolution"]["not_me"]["decision"].clone();
    let path = format!("{}/not-me", by_key(req_id));
    let preview = assert_problem(
        request(
            server,
            sam,
            Method::POST,
            &path,
            json!({"decision":decision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await["preview"]
        .clone();
    let payload = json!({"decision":decision,"confirm":true,"preview":preview});
    body(
        request(server, sam, Method::POST, &path, payload).await,
        StatusCode::OK,
    )
    .await;
    let lines = answer_lines(server, sam, &json!(req_id), 1).await;
    assert_eq!(lines, vec![json!("Accepted v1")]);
}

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
    assert_eq!(resolution["channel_code"], "chat_relay");
    let values = json!({"agent":"Juno","vendor":"Claude"});
    assert_eq!(resolution["channel_values"], values);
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
        json!({"id":current["id"],"key":current["key"],"short_link":current["short_link"]})
    );
    assert_eq!(not_me["mode"], "hold");
    assert!(uuid::Uuid::parse_str(not_me["decision"].as_str().unwrap()).is_ok());
    for key in ["entry", "version", "mark", "hold", "voided_by"] {
        assert!(not_me.get(key).is_none());
    }
    assert_relayed_duplicate_decline(&server, &sam, &juno).await;
}

async fn assert_relayed_duplicate_decline(server: &Server, sam: &Value, juno: &Value) {
    let dana = login(server, "bob").await;
    let harbor = authorize_for(server, &dana, "Harbor 2").await;
    let task = call(
        server,
        &harbor,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Relay dup","session_id":"sess-dup"}),
    )
    .await;
    knowledge::seed(server, sam, "Existing guide").await;
    let dup = call(
        server,
        &harbor,
        "propose_knowledge",
        json!({
            "task_id": task["task_id"],
            "action": "create",
            "path": "Duplicate guide",
            "summary": "Summary",
            "content": "Content",
            "rationale": "Improve the guide",
            "session_id": "sess-dup"
        }),
    )
    .await;
    let mut dup_args = decline_arguments(server, &dup);
    dup_args["reason"] = json!("duplicate");
    dup_args["duplicate_of"] = json!("Existing guide");
    dup_args["text"] = json!("Use Existing guide");
    call(server, juno, "decline_knowledge", dup_args).await;
    let arrived = call(
        server,
        &harbor,
        "list_arrivals",
        json!({"session_id":"sess-dup"}),
    )
    .await;
    let item = arrived["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["request_id"] == dup["id"])
        .unwrap();
    assert!(
        item["words"]
            .as_str()
            .unwrap()
            .contains("'Duplicate of Existing guide: Use Existing guide'"),
        "{item}"
    );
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
            "bob's Harbor's change to Harbor guide isn't declined yet (R-1). A relay needs alice's own words, quoted, so alice answers in their own words or at {link}."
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
    assert_generic_shared_channel_refusal(&server, &sam, &pending).await;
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

async fn assert_generic_shared_channel_refusal(server: &Server, sam: &Value, pending: &Value) {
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
    super::arrivals::assert_shared_decision_link(server, &error, pending["id"].as_str().unwrap());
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
    super::arrivals::assert_shared_decision_link(server, &problem, pending["id"].as_str().unwrap());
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
    assert_eq!(current["resolution"]["channel_code"], "cli_relay");
    let values = json!({"agent":"Juno","vendor":"Claude"});
    assert_eq!(current["resolution"]["channel_values"], values);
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
    super::arrivals::assert_shared_decision_link(
        &server,
        &problem,
        pending["id"].as_str().unwrap(),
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
            request(
                &server,
                &dana,
                Method::PATCH,
                &path,
                json!({"role":role,"confirm":true})
            )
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

fn request_link(server: &Server, request: &Value) -> String {
    format!(
        "{}/team/team/requests/{}",
        server.public_url.trim_end_matches('/'),
        request["key"].as_str().unwrap()
    )
}

async fn assert_open(server: &Server, person: &Value, request: &Value) {
    let current = read(server, person, request["id"].as_str().unwrap()).await;
    assert_eq!(current["state"], "open", "{current}");
}

async fn assert_unquoted_answer_refused(
    server: &Server,
    (sam, juno): (&Value, &Value),
    question: &Value,
    subject: &str,
) {
    let arguments = json!({"request_id":question["id"],
        "option":question["words"]["options"][0]["id"]});
    let error = call_error(server, juno, "answer_request", arguments).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(
        error["errors"][0]["detail"],
        format!(
            "bob's Harbor's question on {subject} isn't answered yet ({}). A relay needs alice's own words, quoted, so alice answers in their own words or at {}.",
            question["key"].as_str().unwrap(),
            request_link(server, question)
        )
    );
    assert_open(server, sam, question).await;
}

async fn assert_quote_and_hold_refused(
    server: &Server,
    (sam, juno): (&Value, &Value),
    harbor: &Value,
    question: &Value,
) {
    let approval = call(
        server,
        harbor,
        "ask_approval",
        json!({"space_id":server.space_id(),"to":sponsor_id(server, juno).await,"action":"Deploy"}),
    )
    .await;
    let path = format!("{}/approve", by_key(approval["id"].as_str().unwrap()));
    let quoted = json!({"quote":ANSWER_WORDS});
    assert_problem(
        server.browser_post(TEST_USERNAME, &path, &quoted).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_open(server, sam, &approval).await;
    let path = format!("{}/answer", by_key(question["id"].as_str().unwrap()));
    let held = json!({"option":question["words"]["options"][0]["id"],"hold":true,
        "quote":ANSWER_WORDS});
    assert_problem(
        request(server, juno, Method::POST, &path, held).await,
        StatusCode::FORBIDDEN,
        "caller.browser_only",
    )
    .await;
    assert_open(server, sam, question).await;
}

async fn assert_other_decider_refused(
    server: &Server,
    (sam, juno): (&Value, &Value),
    (harbor, task): (&Value, &Value),
) {
    let question = ask(
        server,
        harbor,
        &sponsor_id(server, harbor).await,
        Some(task),
    )
    .await;
    let error = call_error(
        server,
        juno,
        "answer_request",
        json!({"request_id":question["id"],"text":"Coast","quote":ANSWER_WORDS}),
    )
    .await;
    assert_eq!(error["code"], "request.not_decider");
    assert_eq!(
        error["detail"],
        format!(
            "bob's Harbor's question on Team · {} Improve guide isn't answered yet ({}). It waits on bob, so bob answers it at {}.",
            task["key"].as_str().unwrap(),
            question["key"].as_str().unwrap(),
            request_link(server, &question)
        )
    );
    assert_open(server, sam, &question).await;
}

async fn assert_join_relay_refused(server: &Server, sam: &Value, juno: &Value) {
    body(
        request(
            server,
            sam,
            Method::PATCH,
            &namespace_space_path("team"),
            json!({"agent_ok":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let dana = login(server, "bob").await;
    pending_member_join(server, &dana, "Gated").await;
    let listed = list_page(server, sam, &requests_path(), &[]).await;
    let join = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["agent_join"].is_object())
        .unwrap();
    let path = format!("{}/approve", by_key(join["id"].as_str().unwrap()));
    let quoted = json!({"quote":ANSWER_WORDS});
    assert_problem(
        request(server, juno, Method::POST, &path, quoted).await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    assert_open(server, sam, join).await;
}

async fn assert_viewer_not_me_refused(server: &Server, sam: &Value, harbor: &Value) {
    let question = ask(server, harbor, &sponsor_id(server, harbor).await, None).await;
    let dana = login(server, "bob").await;
    let answered = relay_answer(server, harbor, &dana, &question).await;
    let path = format!("{}/members/bob", namespace_space_path("team"));
    body(
        request(
            server,
            sam,
            Method::PATCH,
            &path,
            json!({"role":"viewer","confirm":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    assert_problem(
        take_back(server, &dana, &answered, None).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        read(server, sam, question["id"].as_str().unwrap()).await["state"],
        "resolved"
    );
}

#[tokio::test]
async fn question_and_approval_relays_answer_documented_refusals() {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let sam_id = sponsor_id(&server, &juno).await;
    let question = ask(&server, &harbor, &sam_id, Some(&task)).await;
    let subject = format!("Team · {} Improve guide", task["key"].as_str().unwrap());
    assert_unquoted_answer_refused(&server, (&sam, &juno), &question, &subject).await;
    let taskless = ask(&server, &harbor, &sam_id, None).await;
    assert_unquoted_answer_refused(&server, (&sam, &juno), &taskless, "Team").await;
    assert_quote_and_hold_refused(&server, (&sam, &juno), &harbor, &question).await;
    assert_other_decider_refused(&server, (&sam, &juno), (&harbor, &task)).await;
    assert_join_relay_refused(&server, &sam, &juno).await;
    assert_viewer_not_me_refused(&server, &sam, &harbor).await;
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
async fn contributor_takes_back_relay_on_own_agents_question_and_task_proposal_opens_own_batch() {
    let (server, sam, juno, _, _) = setup_team().await;
    let dana = login(&server, "bob").await;
    let path = format!("{}/members/alice", namespace_space_path("team"));
    let demoted = json!({"role":"contributor"});
    body(
        request(&server, &dana, Method::PATCH, &path, demoted).await,
        StatusCode::OK,
    )
    .await;
    let own = tasks::create(&server, &juno, "team", "Own work").await;
    let question = ask(
        &server,
        &juno,
        &sponsor_id(&server, &juno).await,
        Some(&own),
    )
    .await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let reopened = body(
        take_back(&server, &sam, &answered, None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(reopened["state"], "open");
    assert_eq!(reopened["waits_on"]["name"], "alice");
    let proposed = submit_from_task(&server, &juno, &own).await;
    assert_ne!(proposed["key"], question["key"]);
    let current = read(&server, &sam, question["id"].as_str().unwrap()).await;
    assert_eq!(current["words"], reopened["words"]);
    assert!(current["proposals"].as_array().is_none_or(Vec::is_empty));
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

async fn audit_kinds_through_void(server: &Server, sam: &Value) -> Vec<String> {
    timeout(Duration::from_secs(10), async {
        loop {
            let page = list_page(
                server,
                sam,
                "/v1/namespaces/team/audit-events",
                &[("limit", "100")],
            )
            .await;
            let kinds: Vec<String> = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|event| event["kind"].as_str().unwrap().to_owned())
                .collect();
            if kinds.iter().any(|kind| kind == "request.decision_voided") {
                break kinds;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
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

#[tokio::test]
async fn held_not_me_and_its_undo_stay_out_of_audit_log() {
    let server = Server::configured(|config| config["audit"] = json!(true)).await;
    let sam = server.tokens().await;
    create_space(&server, &sam, "Team").await;
    let juno = authorize_claude_agent(&server, &sam, "Juno").await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let question = ask(&server, &juno, &sponsor_id(&server, &juno).await, None).await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let path = format!("{}/not-me", by_key(question["id"].as_str().unwrap()));
    let decision = &answered["resolution"]["not_me"]["decision"];
    for (input, state) in [
        (json!({"decision":decision,"hold":true}), "held"),
        (json!({"decision":decision,"undo":true}), "taken_back"),
    ] {
        let key = uuid::Uuid::now_v7().to_string();
        let current = body(
            send(&server, &web, (Method::POST, &path, &key), input).await,
            StatusCode::OK,
        )
        .await;
        assert_eq!(current["hold"]["state"], state, "{current}");
    }
    body(
        take_back(&server, &sam, &answered, None).await,
        StatusCode::OK,
    )
    .await;
    grant_org_admin(&server, &sam, "alice").await;
    let kinds = audit_kinds_through_void(&server, &sam).await;
    assert!(
        !kinds
            .iter()
            .any(|kind| kind == "request.held" || kind == "request.hold_taken_back"),
        "{kinds:?}"
    );
}

#[tokio::test]
async fn held_not_me_and_its_undo_wake_holder_stream_alone() {
    let (server, sam, juno, harbor, _) = setup_team().await;
    let web = create_password_session_ok(&server, DEVICE_A).await;
    let bob = password_session("bob", TEST_PASSWORD);
    let dana = server
        .create_session("127.0.0.1", Some(DEVICE_A), None, bob)
        .await;
    let dana: Value = dana.json().await.unwrap();
    let question = ask(&server, &harbor, &sponsor_id(&server, &juno).await, None).await;
    let answered = relay_answer(&server, &juno, &sam, &question).await;
    let changes = format!("{}/changes", namespace_space_path("team"));
    let mut sams = events(&server, &web, &changes).await.unwrap();
    let mut danas = events(&server, &dana, &changes).await.unwrap();
    let path = format!("{}/not-me", by_key(question["id"].as_str().unwrap()));
    let decision = &answered["resolution"]["not_me"]["decision"];
    for input in [
        json!({"decision":decision,"hold":true}),
        json!({"decision":decision,"undo":true}),
    ] {
        let key = uuid::Uuid::now_v7().to_string();
        let response = send(&server, &web, (Method::POST, &path, &key), input).await;
        body(response, StatusCode::OK).await;
        sams.hint("person", "requests").await.unwrap();
    }
    tasks::create(&server, &harbor, "team", "After the hold").await;
    let heard = danas.hints_until("space", "tasks").await.unwrap();
    assert!(
        !heard.iter().any(|hint| hint["scope"] == "person"
            && hint["kinds"]
                .as_array()
                .unwrap()
                .contains(&json!("requests"))),
        "{heard:?}"
    );
}

#[tokio::test]
async fn reversing_decider_change_clears_previous_deciders_finding() {
    let (server, sam, juno, harbor, _) = setup_team().await;
    let relayer = authorize_for(&server, &sam, "Quill").await;
    let bob = login(&server, "bob").await;
    let target = json!({"space_id":server.space_id()});
    let space = call(&server, &harbor, "get_space", target).await;
    let goals = format!("{}/goals", namespace_space_path("team"));
    let terms = json!({"title":"Launch plan","outcome":"Ship the release","checks":[{"wording":"Ready","kind":"judgment","decider":TEST_USERNAME},{"wording":"Shipped"}],"due":"2099-12-31"});
    request(&server, &sam, Method::POST, &goals, terms)
        .await
        .error_for_status()
        .unwrap();
    let path = format!("{goals}/G-1");
    let goal = list_page(&server, &sam, &path, &[]).await;
    let proposed = call(&server, &juno, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"rationale":"Ask Bob to decide", "checks":[{"check":"C-1","decider":space["caller_person_id"]}]})).await;
    let key = proposed["waiting"][0]["request"]["key"].as_str().unwrap();
    call(
        &server,
        &relayer,
        "approve_goal",
        json!({"goal_id":goal["id"],"request":proposed["waiting"][0]["request"]["id"],"version":1,"quote":"Approved"}),
    )
    .await;
    request(
        &server,
        &bob,
        Method::POST,
        &format!("{path}/checks/C-1/findings"),
        json!({"verdict":"pass","evidence":"https://ci.example.com/1","wording_version":2}),
    )
    .await
    .error_for_status()
    .unwrap();
    request(
        &server,
        &sam,
        Method::PATCH,
        &path,
        json!({"version":2,"cadence":"monthly"}),
    )
    .await
    .error_for_status()
    .unwrap();
    let decided = read(&server, &sam, key).await;
    take_back_goal_change(&server, &sam, &decided).await;
    let current = list_page(&server, &sam, &path, &[]).await;
    let reversal = &current["waiting"][0];
    request(
        &server,
        &sam,
        Method::POST,
        &format!("{path}/approve"),
        json!({"request":reversal["request"]["key"],"version":1}),
    )
    .await
    .error_for_status()
    .unwrap();
    let saved = list_page(&server, &sam, &path, &[]).await;
    assert_eq!(saved["checks"][0]["state"], "not_checked", "{saved}");
    assert_eq!(saved["terms"]["cadence"], "monthly");
    server.stop().await;
}

async fn take_back_goal_change(server: &Server, person: &Value, decided: &Value) {
    let path = format!("{}/not-me", by_key(decided["id"].as_str().unwrap()));
    let decision = &decided["resolution"]["not_me"]["decision"];
    let preview = assert_problem(
        request(
            server,
            person,
            Method::POST,
            &path,
            json!({"decision":decision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    body(
        request(
            server,
            person,
            Method::POST,
            &path,
            json!({"decision":decision,"confirm":true,"preview":preview["preview"]}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
}
