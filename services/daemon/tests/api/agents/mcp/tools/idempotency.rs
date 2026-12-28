use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    NEWEST_VERSION, REDIRECT_URI, Server, authorize_for, call, call_error, create_space,
    exchange_client_with, invoke, join_agent_in_space, two_people, upload_ok,
};
use crate::idempotency::strip_notices;
use crate::requests::person_requests::helpers as person_requests;
use crate::tasks::helpers as tasks;

const KEY: &str = "0f3b1c52-7a44-4d19-9d3e-2f6a0c1b8e01";

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario replays each write tool once"
)]
async fn write_tools_answer_first_outcome_when_call_is_resent() {
    let (server, person, agent) = tasks::setup().await;
    tasks::space_member(&server, &person, reqwest::Method::POST, "admin").await;
    let parent_args =
        json!({"space_id":server.space_id(), "title":"password=secret12", "idempotency_key":KEY});
    let mut missing_space = parent_args.clone();
    missing_space["space_id"] = json!(Uuid::now_v7());
    assert_eq!(
        call_error(&server, &agent, "start_task", missing_space).await["code"],
        "not_found.generic",
        "a refused write leaves its key free"
    );
    let parent = resend(&server, &agent, "start_task", parent_args).await;
    let plan_args = json!({"space_id":server.space_id(), "title":"Child password=secret12", "parent":parent["task_id"]});
    let task = resend(&server, &agent, "create_task", plan_args).await;
    assert_eq!(task["state"], "planned");
    let task_arguments = json!({"task_id":task["task_id"]});
    let claimed = resend(&server, &agent, "claim_task", task_arguments.clone()).await;
    call(&server, &agent, "claim_task", task_arguments).await;
    let checkpoint = resend(
        &server,
        &agent,
        "add_checkpoint",
        json!({
            "task_id": task["task_id"],
            "headline": format!("sk-{}", "1234567890abcdefghijkl"),
            "body": format!("Bearer {}", "abcdefghijklmnop"),
            "steps": {"done": 1, "of": 3},
            "result": {"headline": "Step 1 done"}
        }),
    )
    .await;
    assert_eq!(checkpoint["outcome"], "done");
    assert_eq!(checkpoint["checkpoint"]["chapter"], 2);
    assert_eq!(
        checkpoint["checkpoint"]["result"]["result"]["headline"],
        "Step 1 done"
    );
    assert!(!checkpoint["lacks"].as_array().unwrap().is_empty());
    let history = call(
        &server,
        &agent,
        "get_task_history",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        history["items"][0]["result"],
        checkpoint["checkpoint"]["result"]
    );
    let read = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"],"include_outline":true}),
    )
    .await;
    let mut outline_checkpoint = checkpoint["checkpoint"].clone();
    outline_checkpoint.as_object_mut().unwrap().remove("result");
    assert_eq!(read["outline"]["items"], json!([outline_checkpoint]));
    let updated = resend(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"], "result":{"headline":"Half done"}}),
    )
    .await;
    assert_eq!(updated["result_version"], 0);
    assert_link_file_replay(&server, &agent, &task).await;
    let mut request = person_requests::creation("Guide");
    request["task_id"] = task["task_id"].clone();
    request["rationale"] = json!("Improve the guide");
    let request = resend(&server, &agent, "propose_knowledge", request).await;
    let revised = resend(
        &server,
        &agent,
        "revise_request",
        json!({"request_id":request["id"],"proposal_id":request["proposals"][0]["id"], "summary":"Shorter"}),
    )
    .await;
    assert_eq!(revised["proposals"][0]["revision"], 2);
    assert_withdraw_replay(&server, &agent, &request).await;
    assert_relay_replays(&server, &person, &agent).await;
    let finished = resend(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"], "state":"done", "review":true, "result":{"headline":"Done cleanly"}}),
    )
    .await;
    assert_eq!(finished["result_version"], 1);
    assert_eq!(finished["review"], "unreviewed");
    let target = call(
        &server,
        &agent,
        "start_task",
        json!({"space_id":server.space_id(), "title":"Cancel replay"}),
    )
    .await;
    let canceled = resend(
        &server,
        &agent,
        "cancel_task",
        json!({"task_id":target["task_id"], "reason":{"code":"not_needed", "words":"Superseded"}}),
    )
    .await;
    assert_eq!(canceled["state"], "canceled");
    for answer in [&parent, &task, &claimed, &updated, &finished, &canceled] {
        tasks::assert_task_space(&server, &person, answer).await;
    }
    let requests = call(
        &server,
        &agent,
        "list_requests",
        json!({"space_id":server.space_id()}),
    )
    .await;
    let requests = requests["items"].as_array().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests
            .iter()
            .filter(|item| item["kind"] == "result")
            .count(),
        1
    );
    let tasks_page = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(tasks_page["items"].as_array().unwrap().len(), 3);
    let outline = tasks::outline(&server, &person, task["key"].as_str().unwrap()).await;
    assert_eq!(outline.as_array().unwrap().len(), 1);
    assert_request_relay_replays(&server, &person, &agent).await;
    server.stop().await;
}

async fn assert_relay_replays(server: &Server, person: &Value, agent: &Value) {
    let pending =
        person_requests::submit(server, person, person_requests::creation("Relay replay")).await;
    let declined = resend(
        server,
        agent,
        "decline_knowledge",
        json!({
            "space_id":server.space_id(), "proposal_id":pending["proposals"][0]["id"],
            "hash":pending["proposals"][0]["hash"], "quote":"Decline this change."
        }),
    )
    .await;
    assert_eq!(declined["state"], "resolved");
    let declined = person_requests::read(server, person, pending["id"].as_str().unwrap()).await;
    let reopened = resend(server, agent, "not_me_request", json!({"request_id":pending["id"],
        "decision":declined["resolution"]["not_me"]["decision"], "quote":"That was not my decision."
    })).await;
    assert_eq!(reopened["state"], "open");
    let fresh = person_requests::submit(
        server,
        person,
        person_requests::creation("Relay replay approved"),
    )
    .await;
    let approved = resend(server, agent, "approve_knowledge", json!({"space_id":server.space_id(),
        "proposal_id":fresh["proposals"][0]["id"], "hash":fresh["proposals"][0]["hash"], "quote":"Approve this change."})).await;
    assert_eq!(approved["state"], "resolved");
    let taken_back = resend(server, agent, "not_me_knowledge", json!({"space_id":server.space_id(),
        "entry_id":approved["target"]["id"], "version":1, "confirm":true, "quote":"That was not my approval."})).await;
    assert_eq!(taken_back["entry"]["version"], 2);
    assert_eq!(taken_back["entry"]["kind"], "deletion");
}

async fn assert_request_relay_replays(server: &Server, person: &Value, agent: &Value) {
    // Another agent asks, so no decision lands in the relaying agent's own arrivals.
    let asker = authorize_for(server, person, "Asking agent").await;
    let spaces = call(server, agent, "list_spaces", json!({})).await;
    let to = &spaces["items"][0]["caller_person_id"];
    for tool in ["answer_request", "decline_request"] {
        let (ask, input) = match tool {
            "answer_request" => ("ask_question", json!({"question":"Which road?"})),
            _ => ("ask_approval", json!({"action":"Deploy"})),
        };
        let mut arguments = input;
        arguments["space_id"] = json!(server.space_id());
        arguments["to"] = to.clone();
        let asked = call(server, &asker, ask, arguments).await;
        let mut arguments = json!({"request_id":asked["id"], "quote":"Do that."});
        if tool == "answer_request" {
            arguments["text"] = json!("Coast");
        }
        let decided = resend(server, agent, tool, arguments).await;
        assert_eq!(decided["state"], "resolved", "{tool}");
        let read = person_requests::read(server, person, asked["id"].as_str().unwrap()).await;
        assert!(read["resolution"]["relay"].is_object(), "{tool}: {read}");
    }
}

async fn assert_withdraw_replay(server: &Server, agent: &Value, request: &Value) {
    let withdrawn = resend(
        server,
        agent,
        "withdraw_request",
        json!({"request_id":request["id"]}),
    )
    .await;
    assert_eq!(withdrawn["outcome"], "done");
    assert_eq!(withdrawn["status"], "withdrawn");
}

async fn assert_link_file_replay(server: &Server, agent: &Value, task: &Value) {
    let linked = resend(
        server,
        agent,
        "link_file",
        json!({"task_id":task["task_id"], "address":"https://example.com/idempotent"}),
    )
    .await;
    assert_eq!(linked["outcome"], "done");
    let task_with_link = call(
        server,
        agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(task_with_link["files"].as_array().unwrap().len(), 1);
    assert_eq!(task_with_link["files"][0]["id"], linked["id"]);
}

#[tokio::test]
async fn write_tools_write_nothing_when_key_is_refused() {
    let (server, _, agent) = tasks::setup().await;
    let arguments = json!({"space_id":server.space_id(), "title":"First", "idempotency_key":KEY});
    let task = call(&server, &agent, "start_task", arguments.clone()).await;
    let mut other_title = arguments.clone();
    other_title["title"] = json!("Second");
    for (tool, arguments) in [
        ("start_task", other_title),
        (
            "create_task",
            json!({"space_id":server.space_id(), "title":"Child", "parent":task["task_id"], "idempotency_key":KEY}),
        ),
        (
            "claim_task",
            json!({"task_id":task["task_id"], "idempotency_key":KEY}),
        ),
        (
            "link_file",
            json!({"task_id":task["task_id"], "address":"https://example.com/reused", "idempotency_key":KEY}),
        ),
    ] {
        assert_eq!(
            call_error(&server, &agent, tool, arguments).await["code"],
            "idempotency.key_reused"
        );
    }
    for key in [json!("first-write"), json!(""), json!(7), Value::Null] {
        let mut malformed = arguments.clone();
        malformed["idempotency_key"] = key;
        let error = call_error(&server, &agent, "start_task", malformed).await;
        assert_eq!(error["code"], "validation.failed");
        assert_eq!(error["errors"][0]["field"], "idempotency_key");
    }
    let page = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    server.stop().await;
}

#[tokio::test]
async fn upload_file_keeps_one_file_when_call_is_resent() {
    let (server, _, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, tasks::SPACE, "Repeat upload").await;
    let store = resend(
        &server,
        &agent,
        "upload_file",
        json!({
            "task_id":task["task_id"], "name":"report.txt", "description":"The report",
            "size":8, "idempotency_key":KEY
        }),
    )
    .await;
    upload_ok(&server, &agent, &store, "The file").await;

    assert_eq!(
        call_error(
            &server,
            &agent,
            "upload_file",
            json!({"store_id":store["id"], "sent":8, "idempotency_key":KEY}),
        )
        .await["code"],
        "idempotency.key_reused"
    );
    let reported = resend(
        &server,
        &agent,
        "upload_file",
        json!({"store_id":store["id"], "sent":8}),
    )
    .await;
    assert_eq!(reported["id"], store["file_id"]);

    let inline = resend(
        &server,
        &agent,
        "upload_file",
        json!({
            "task_id":task["task_id"], "name":"inline.txt", "description":"The inline file",
            "size":8, "content":"The file", "encoding":"utf-8"
        }),
    )
    .await;
    let fetched = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let files = fetched["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "one reported and one inline file");
    assert!(files.iter().any(|file| file["id"] == inline["id"]));
    server.stop().await;
}

async fn resend(server: &Server, agent: &Value, tool: &str, mut arguments: Value) -> Value {
    if arguments.get("idempotency_key").is_none() {
        arguments["idempotency_key"] = json!(Uuid::now_v7());
    }
    let output = invoke(server, agent, tool, arguments.clone(), NEWEST_VERSION).await;
    assert_eq!(output["isError"], false);
    for secret in ["secret12", "1234567890abcdefghijkl", "abcdefghijklmnop"] {
        assert!(!output.to_string().contains(secret));
    }
    let mut first = output["structuredContent"].clone();
    if tool == "create_task" {
        let mut changed_parent = arguments.clone();
        changed_parent["parent"] = json!("00000000000000000000000000");
        assert_eq!(
            call_error(server, agent, tool, changed_parent).await["code"],
            "idempotency.key_reused"
        );
        call(
            server,
            agent,
            "finish_task",
            json!({"task_id":arguments["parent"],"state":"done","result":{"headline":"Done"}}),
        )
        .await;
        let mut fresh = arguments.clone();
        fresh["idempotency_key"] = json!(Uuid::now_v7());
        assert_eq!(
            call_error(server, agent, tool, fresh).await["code"],
            "task.state_invalid"
        );
        assert_eq!(
            first["task_title"],
            "Child password=[secret removed by Lorebay]"
        );
        assert_eq!(
            first["removed"],
            json!(["1 secret removed from T-2's title; rotate it."])
        );
    } else if tool == "add_checkpoint" {
        assert_eq!(
            first["removed"],
            json!(["2 secrets removed from T-2's checkpoint; rotate them."])
        );
        assert_eq!(
            first["checkpoint"]["headline"],
            "[secret removed by Lorebay]"
        );
    }
    strip_notices(&mut first, &["was_outdated", "say", "address", "arrived"]);
    let repeated = call(server, agent, tool, arguments).await;
    assert!(repeated.get("removed").is_none());
    assert!(repeated.get("say").is_none());
    let removed = first.as_object_mut().unwrap().remove("removed");
    assert_eq!(repeated, first, "{tool} answers its first write");
    if let Some(removed) = removed {
        first["removed"] = removed;
    }
    first
}

#[tokio::test]
async fn claim_task_rejects_reused_key_from_different_session_or_reconnect() {
    let server = two_people().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = server.authorize_agent("Harbor").await;
    let parent = call(
        &server,
        &agent.tokens,
        "start_task",
        json!({"space_id": server.space_id(), "title": "Parent"}),
    )
    .await;
    let task = call(
        &server,
        &agent.tokens,
        "create_task",
        json!({"space_id": server.space_id(), "title": "Claimable", "parent": parent["task_id"]}),
    )
    .await;
    let first = json!({"task_id": task["task_id"], "session_id": "sess-1", "idempotency_key": KEY});
    assert_eq!(
        call(&server, &agent.tokens, "claim_task", first.clone()).await["state"],
        "working"
    );
    assert_eq!(
        call(&server, &agent.tokens, "claim_task", first.clone()).await["state"],
        "working"
    );
    let different_session =
        json!({"task_id": task["task_id"], "session_id": "sess-2", "idempotency_key": KEY});
    assert_eq!(
        call_error(&server, &agent.tokens, "claim_task", different_session).await["code"],
        "idempotency.key_reused"
    );
    let reconnected = exchange_client_with(
        &server,
        &agent.client_id,
        &person,
        REDIRECT_URI,
        Some(false),
    )
    .await;
    join_agent_in_space(&server, &person, &reconnected, "team", "Harbor").await;
    assert_eq!(
        call_error(&server, &reconnected, "claim_task", first).await["code"],
        "idempotency.key_reused"
    );
    server.stop().await;
}
