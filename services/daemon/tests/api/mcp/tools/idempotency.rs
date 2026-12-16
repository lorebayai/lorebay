use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{NEWEST_VERSION, invoke, join_authorized_agent, named_agent_id};
use crate::helpers::{
    Server, authorize_for, authorize_for_client, call, call_error, login, upload_ok,
};
use crate::person_requests::helpers as person_requests;
use crate::tasks::helpers as tasks;

const KEY: &str = "0f3b1c52-7a44-4d19-9d3e-2f6a0c1b8e01";

#[tokio::test]
async fn write_tools_answer_first_outcome_when_call_is_resent() {
    let (server, person, agent) = tasks::setup().await;
    let parent = tasks::create(&server, &agent, tasks::SPACE, "Planning work").await;
    let arguments = json!({"space_id":server.space_id(), "title":"password=secret12", "parent":parent["task_id"], "idempotency_key":KEY});
    let mut missing_space = arguments.clone();
    missing_space["space_id"] = json!(Uuid::now_v7());
    assert_eq!(
        call_error(&server, &agent, "create_task", missing_space).await["code"],
        "not_found.generic",
        "a refused write leaves its key free"
    );
    let task = resend(&server, &agent, "create_task", arguments).await;
    let task_arguments = json!({"task_id":task["task_id"]});
    resend(&server, &agent, "claim_task", task_arguments.clone()).await;
    call(&server, &agent, "claim_task", task_arguments).await;
    let checkpoint = resend(
        &server,
        &agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"], "headline":format!("sk-{}", "1234567890abcdefghijkl"),"body":format!("Bearer {}", "abcdefghijklmnop"),"steps":{"done":1,"of":3}}),
    )
    .await;
    assert_eq!(checkpoint["outcome"], "done");
    assert_eq!(checkpoint["checkpoint"]["chapter"], 2);
    let read = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":task["task_id"],"include_outline":true}),
    )
    .await;
    assert_eq!(read["outline"]["items"], json!([checkpoint["checkpoint"]]));
    let updated = resend(
        &server,
        &agent,
        "update_task",
        json!({"task_id":task["task_id"], "result":"Half done"}),
    )
    .await;
    assert_eq!(updated["result_version"], 1);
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
    for (tool, count) in [("list_tasks", 2), ("list_requests", 1)] {
        let page = call(&server, &agent, tool, json!({"space_id":server.space_id()})).await;
        assert_eq!(page["items"].as_array().unwrap().len(), count);
    }
    assert_withdraw_replay(&server, &agent, &request).await;
    let outline = tasks::outline(&server, &person, task["key"].as_str().unwrap()).await;
    assert_eq!(outline.as_array().unwrap().len(), 1);
    server.stop().await;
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

#[tokio::test]
async fn write_tools_write_nothing_when_key_is_refused() {
    let (server, _, agent) = tasks::setup().await;
    let arguments = json!({"space_id":server.space_id(), "title":"First", "idempotency_key":KEY});
    let task = call(&server, &agent, "create_task", arguments.clone()).await;
    let mut default_spelled_out = arguments.clone();
    default_spelled_out["planned"] = json!(false);
    assert_eq!(
        call_error(&server, &agent, "create_task", default_spelled_out).await["code"],
        "validation.failed",
        "the removed selector is rejected"
    );
    let mut other_title = arguments.clone();
    other_title["title"] = json!("Second");
    for (tool, arguments) in [
        ("create_task", other_title),
        (
            "claim_task",
            json!({"task_id":task["task_id"], "idempotency_key":KEY}),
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
        let error = call_error(&server, &agent, "create_task", malformed).await;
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
async fn write_tools_answer_repeat_only_to_agent_that_may_still_write() {
    let (server, person, _) = tasks::setup().await;
    let bob = login(&server, "bob").await;
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    let client = server.register_client("Bob agent").await;
    let agent = authorize_for_client(&server, &client, &bob).await;
    let arguments = json!({"space_id":server.space_id(), "title":"First", "idempotency_key":KEY});
    let task = call(&server, &agent.tokens, "create_task", arguments.clone()).await;
    let agent_id = named_agent_id(&server, &agent.tokens).await;
    let disconnected = server
        .json(
            Method::POST,
            &format!("/api/v1/namespaces/team/agents/{agent_id}/disconnect"),
            json!({"confirm":true}),
            bob["access_token"].as_str(),
        )
        .await;
    assert_eq!(disconnected.status(), StatusCode::OK);
    let code = server
        .approve_code_for(&client, bob["access_token"].as_str().unwrap(), None)
        .await;
    let response = server.exchange_code(&client, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    let renewed = response.json::<Value>().await.unwrap();
    join_authorized_agent(&server, &bob, &renewed).await;
    assert_eq!(
        call(&server, &renewed, "create_task", arguments.clone()).await,
        task,
        "a renewed sign-in is the same agent"
    );
    let other = authorize_for(&server, &bob, "Bob's other agent").await;
    let second = call(&server, &other, "create_task", arguments.clone()).await;
    assert_ne!(
        second["task_id"], task["task_id"],
        "another agent's key is its own"
    );
    let asking_task = tasks::create(&server, &renewed, tasks::SPACE, "Viewer request").await;
    let mut proposal = person_requests::creation("Viewer withdrawal");
    proposal["task_id"] = asking_task["task_id"].clone();
    proposal["rationale"] = json!("Review the guide");
    let request = call(&server, &renewed, "propose_knowledge", proposal).await;
    tasks::space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_withdraw_replay(&server, &renewed, &request).await;
    assert_eq!(
        call_error(&server, &renewed, "create_task", arguments).await["code"],
        "access.role_not_allowed"
    );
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
    assert_eq!(reported["id"], store["id"]);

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
            "update_task",
            json!({"task_id":arguments["parent"],"state":"done"}),
        )
        .await;
        let mut fresh = arguments.clone();
        fresh["idempotency_key"] = json!(Uuid::now_v7());
        assert_eq!(
            call_error(server, agent, tool, fresh).await["code"],
            "task.state_invalid"
        );
        assert_eq!(first["task_title"], "password=[secret removed by Lorebay]");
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
    first.as_object_mut().unwrap().remove("was_outdated");
    let repeated = call(server, agent, tool, arguments).await;
    assert!(repeated.get("removed").is_none());
    let removed = first.as_object_mut().unwrap().remove("removed");
    assert_eq!(repeated, first, "{tool} answers its first write");
    if let Some(removed) = removed {
        first["removed"] = removed;
    }
    first
}
