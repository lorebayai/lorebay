use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::join_agent_in_space;
use crate::helpers::{
    NEWEST_VERSION, Server, assert_problem, authorize_for, call_error, call_version, initialize,
    invoke, login, request, task_key, without_marks,
};
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

#[tokio::test]
async fn call_change_and_finish_task_return_task_title_and_set_status() {
    let (server, person, agent) = tasks::setup().await;
    for version in [NEWEST_VERSION, "2025-03-26", "2025-06-18", "2025-11-25"] {
        if version != NEWEST_VERSION {
            initialize(&server, &agent, version).await;
        }
        let task = call_version(
            &server,
            &agent,
            "start_task",
            json!({"space_id":server.space_id(), "title":version}),
            version,
        )
        .await;
        update_and_refuse_reopen(&server, &person, &agent, &task, version).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn call_change_task_fails_when_arguments_are_invalid() {
    let (server, person, agent) = tasks::setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Original").await;
    let original = tasks::read(&server, &person, &task_key(1)).await;
    let malformed = (StatusCode::BAD_REQUEST, "validation.malformed");
    let failed = (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed");
    let empty = call_error(
        &server,
        &agent,
        "change_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(
        empty["errors"][0]["detail"],
        "Provide a title, result or goal_id."
    );
    for (changes, (status, code)) in [
        (json!({"unknown":"private-sentinel"}), malformed),
        (json!({"space":SPACE, "title":"Forbidden"}), malformed),
        (json!({"title":""}), failed),
        (json!({"title":"   "}), failed),
        (json!({"title":"x".repeat(201)}), failed),
        (json!({"title":null}), malformed),
        (json!({"title":false}), malformed),
        (json!({"result":{"next":"x".repeat(20_001)}}), failed),
        (json!({"result":{}}), failed),
        (json!({"result":null}), malformed),
        (json!({"result":false}), malformed),
    ] {
        let mut arguments = changes.clone();
        arguments["task_id"] = task["task_id"].clone();
        let error = call_error(&server, &agent, "change_task", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
        let response = request(&server, &agent, Method::PATCH, &path, changes).await;
        let problem = assert_problem(response, status, code).await;
        let matched = if status == StatusCode::UNPROCESSABLE_ENTITY {
            problem["errors"] == error["errors"]
        } else {
            !error["errors"].as_array().unwrap().is_empty()
        };
        assert!(matched, "{error}");
        assert!(!error.to_string().contains("private-sentinel"));
    }
    for tool in ["change_task", "finish_task"] {
        let refused = call_error(
            &server,
            &agent,
            tool,
            json!({"task_id":task["task_id"], "state":"planned"}),
        )
        .await;
        assert_eq!(refused["errors"][0]["field"], "state");
    }
    assert_eq!(tasks::read(&server, &person, &task_key(1)).await, original);
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one access boundary scenario before and after explicit agent admission"
)]
async fn call_finish_task_fails_when_task_is_outside_writable_party() {
    let first = task_key(1);
    let second = task_key(2);
    let (server, person, owner_agent) = tasks::setup().await;
    let alice_task = tasks::create(&server, &owner_agent, SPACE, "Alice task").await;
    let alice_original = tasks::read(&server, &person, &first).await;
    let bob = login(&server, "bob").await;
    let bob_agent = authorize_for(&server, &bob, "Bob agent").await;
    let unknown = call_error(
        &server,
        &bob_agent,
        "finish_task",
        json!({"task_id":"unknown", "state":"done", "result":{"headline":"Done"}}),
    )
    .await;
    assert_eq!(unknown["code"], "not_found.generic");
    let alice_close =
        json!({"task_id":alice_task["task_id"], "state":"done", "result":{"headline":"Done"}});
    assert_eq!(
        call_error(&server, &bob_agent, "finish_task", alice_close.clone()).await,
        unknown
    );
    tasks::space_member(&server, &person, Method::POST, "contributor").await;
    join_agent_in_space(&server, &bob, &bob_agent, server.space_id(), "Bob agent").await;
    assert_eq!(
        call_error(&server, &bob_agent, "finish_task", alice_close.clone()).await["code"],
        "task.not_holder"
    );
    let bob_task = tasks::create(&server, &bob_agent, SPACE, "Bob task").await;
    let bob_original = tasks::read(&server, &person, &second).await;
    let bob_close =
        json!({"task_id":bob_task["task_id"], "state":"done", "result":{"headline":"Done"}});
    assert_eq!(
        call_error(&server, &owner_agent, "finish_task", bob_close.clone()).await["code"],
        "task.not_holder"
    );
    tasks::space_member(&server, &person, Method::PATCH, "admin").await;
    assert_eq!(
        call_error(&server, &bob_agent, "finish_task", alice_close).await["code"],
        "task.not_holder"
    );
    tasks::space_member(&server, &person, Method::PATCH, "viewer").await;
    assert_eq!(
        call_error(&server, &bob_agent, "finish_task", bob_close.clone()).await["code"],
        "access.role_not_allowed"
    );
    tasks::space_member(&server, &person, Method::DELETE, "").await;
    assert_eq!(
        call_error(&server, &bob_agent, "finish_task", bob_close).await["code"],
        "space.sponsor_removed"
    );
    assert_eq!(tasks::read(&server, &person, &first).await, alice_original);
    let stopped = tasks::read(&server, &person, &second).await;
    assert_eq!(stopped["task_id"], bob_original["task_id"]);
    assert_eq!(stopped["state"], "canceled");
    assert_eq!(stopped["state_reason"], "bob became a Viewer of Team");
    assert!(stopped["holder_id"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn task_tools_tell_agent_to_replace_task_key_with_id() {
    let (server, _, agent) = tasks::setup().await;
    for (tool, input) in [
        ("get_task", json!({"task_id":"T-1"})),
        ("finish_task", json!({"task_id":"T-1", "state":"done"})),
        ("accept_task", json!({"task_id":"T-1", "version":1})),
    ] {
        let refusal = call_error(&server, &agent, tool, input).await;
        assert_eq!(refusal["errors"][0]["field"], "task_id");
        assert_eq!(
            refusal["errors"][0]["detail"],
            "Pass the task's task_id from list_tasks."
        );
    }
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "scenario updates title/result to done and checks post-finish guards"
)]
async fn update_and_refuse_reopen(
    server: &Server,
    person: &Value,
    agent: &Value,
    task: &Value,
    version: &str,
) {
    let renamed = call_version(
        server,
        agent,
        "change_task",
        json!({"task_id":task["task_id"], "title":"Revised title"}),
        version,
    )
    .await;
    assert_eq!(renamed["task_title"], "Revised title");
    assert_eq!(renamed["state"], "working");
    let updated = call_version(
        server,
        agent,
        "finish_task",
        json!({
            "task_id":task["task_id"], "state":"done",
            "result":{"headline":"First result", "next":"First result"}
        }),
        version,
    )
    .await;
    assert_eq!(updated["task_title"], "Revised title");
    assert_eq!(updated["state"], "done");
    assert_eq!(
        updated["result"],
        json!({
            "headline":"First result",
            "deliverables":[],
            "decisions":[],
            "verified":[],
            "open":[],
            "next":"First result",
            "confidence":null,
            "empty_sections":["deliverables","decisions","verified","open","confidence"]
        })
    );
    assert_eq!(updated["result_version"], 1);
    assert_eq!(updated["agent_name"], "Research agent");
    assert!(serde_json::from_value::<ApiTime>(updated["started_at"].clone()).is_ok());
    assert!(serde_json::from_value::<ApiTime>(updated["ended_at"].clone()).is_ok());
    assert!(updated["ended_at"].as_str().unwrap() >= updated["started_at"].as_str().unwrap());
    assert_readback(server, person, &updated).await;
    let error = call_error(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"], "headline":"Refused"}),
    )
    .await;
    assert_eq!(error["code"], "task.state_invalid");
    assert_eq!(
        error["detail"],
        "Operation is not allowed while the task is done; create a new task"
    );
    let response = invoke(
        server,
        agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"failed","reason":"Reopen attempt"}),
        version,
    )
    .await;
    assert_eq!(response["isError"], true, "{response}");
    let refused = &response["structuredContent"];
    assert_eq!(refused["code"], "task.state_invalid");
    assert!(
        refused["detail"]
            .as_str()
            .unwrap()
            .contains("create a new task")
    );
    assert_readback(server, person, &updated).await;
    refuse_result_after_done(server, person, agent, &updated, version).await;
}

async fn refuse_result_after_done(
    server: &Server,
    person: &Value,
    agent: &Value,
    updated: &Value,
    version: &str,
) {
    let response = invoke(
        server,
        agent,
        "change_task",
        json!({"task_id":updated["task_id"], "result":{"headline":"Replacement result"}}),
        version,
    )
    .await;
    assert_eq!(response["isError"], true, "{response}");
    assert_eq!(response["structuredContent"]["code"], "task.state_invalid");
    assert_readback(server, person, updated).await;
}

async fn assert_readback(server: &Server, person: &Value, updated: &Value) {
    assert_eq!(updated["task_title"], updated["title"]);
    let mut expected = updated.clone();
    let object = expected.as_object_mut().unwrap();
    object.remove("task_title");
    object.remove("say");
    assert_eq!(object.remove("outcome"), Some(json!("done")));
    assert_eq!(
        without_marks(tasks::without_reader_hints(
            tasks::read(server, person, updated["key"].as_str().unwrap()).await
        )),
        expected
    );
}
